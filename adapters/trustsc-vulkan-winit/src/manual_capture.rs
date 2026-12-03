//! ADR-016 §7 stage 1, the `--manual-capture=<dir>` run mode: per locale, render the base screen
//! and every scenario capture offscreen at the authored extent, and write the PPMs plus a
//! `capture-index.json` carrying node bounds and per-locale resolved approved strings. The host
//! tool `trustsc-manual-gen` turns that directory into the user manual; nothing here knows about
//! manual prose.

use std::{fs, path::Path};

use trustsc::input::FrameEvents;
use trustsc::realtime::{FrameInputs, ScreenBindings};
use trustsc::screen_text::ScreenTextLayout;
use trustsc::verify_scenario::{ScenarioScript, run_scenario};
use trustsc::{CompiledNodeKind, CompiledScreenPackage};
use trustsc_ui_verify::{CaptureEntry, CaptureIndex, CaptureNode, emit_capture_index_json};

use crate::offscreen::OffscreenRenderer;
use crate::renderer::{BoxError, InteractionSnapshot};
use crate::verify::{
    LocaleSelection, VERIFY_BASE_CLOCK, encode_ppm, normalize_backend_id, resolve_locales,
    sanitize_path_component, scenario_wall_clock, select_scenarios,
};
use crate::App;

pub(crate) fn run_manual_capture(
    app: App,
    dir: &Path,
    locales: &LocaleSelection,
    scenario_filter: Option<&str>,
) -> Result<(), BoxError> {
    let App {
        framework,
        screen,
        locale: default_locale,
        scenarios,
        scenario_logic,
        ..
    } = app;

    let scenarios_to_run: Vec<&ScenarioScript> = select_scenarios(scenarios, scenario_filter)?;
    if scenario_logic.is_none() && !scenarios_to_run.is_empty() {
        return Err("scenarios are registered without application logic to replay them".into());
    }

    let standard_package = trustsc::default_standard_text_package()?;
    let display_packages = trustsc::default_display_text_packages()?;
    let image_packages = trustsc::default_image_packages()?;
    let resolved_locales = resolve_locales(locales, &default_locale, &standard_package)?;

    let software_item = framework.device().software_item.clone();
    let config = framework.ui_runtime().config().clone();
    let app_name = framework.identity().name.clone();

    // The generator consumes whatever indexes it finds, so nothing from an earlier run may
    // survive: not for a locale this run skips, nor for one it fails on.
    discard_previous_captures(&dir.join(&software_item))?;

    for locale in &resolved_locales {
        let layout = ScreenTextLayout::from_screen(screen, standard_package.clone(), locale)?;
        let nodes = capture_nodes(screen, &layout, locale)?;
        let bindings = ScreenBindings::from_screen(
            screen,
            standard_package.clone(),
            display_packages.clone(),
            &image_packages,
            locale,
        )?;
        let frame_inputs_template = FrameInputs::from_bindings(&bindings)?;
        let mut renderer =
            OffscreenRenderer::new(&app_name, layout, bindings, config.width, config.height)?;
        let backend_id = normalize_backend_id(renderer.device_name());

        let locale_dir = dir.join(&software_item).join(locale);
        fs::create_dir_all(&locale_dir)?;

        renderer.draw_frame(
            &frame_inputs_template,
            VERIFY_BASE_CLOCK,
            InteractionSnapshot::default(),
        )?;
        let base = renderer.read_pixels()?;
        fs::write(
            locale_dir.join("base.ppm"),
            encode_ppm(base.width, base.height, &base.rgba),
        )?;
        let mut captures = vec![CaptureEntry {
            file: "base.ppm".to_string(),
            scenario_id: None,
            label: None,
        }];

        if let Some(factory) = &scenario_logic {
            for scenario in scenarios_to_run.iter().copied() {
                let (mut input_closure, mut realtime_closure) = factory();
                let mut events = FrameEvents::new();
                let mut scenario_inputs = frame_inputs_template.clone();
                let clock = scenario_wall_clock(scenario);
                let mut capture_error: Option<BoxError> = None;

                let trace = run_scenario(
                    scenario,
                    &mut events,
                    &mut scenario_inputs,
                    &mut *input_closure,
                    &mut *realtime_closure,
                    |label, frame_inputs| {
                        if capture_error.is_some() {
                            return;
                        }
                        let outcome = (|| -> Result<(), BoxError> {
                            let file = format!(
                                "step-{}-{}.ppm",
                                sanitize_path_component(scenario.id),
                                sanitize_path_component(label)
                            );
                            if captures.iter().any(|capture| capture.file == file) {
                                return Err(format!(
                                    "two captures map to the same file {file}: rename a capture label"
                                )
                                .into());
                            }
                            renderer.draw_frame(
                                frame_inputs,
                                clock,
                                InteractionSnapshot::default(),
                            )?;
                            let frame = renderer.read_pixels()?;
                            fs::write(
                                locale_dir.join(&file),
                                encode_ppm(frame.width, frame.height, &frame.rgba),
                            )?;
                            captures.push(CaptureEntry {
                                file,
                                scenario_id: Some(scenario.id.to_string()),
                                label: Some(label.to_string()),
                            });
                            Ok(())
                        })();
                        if let Err(error) = outcome {
                            capture_error = Some(error);
                        }
                    },
                );

                if let Some(error) = capture_error {
                    return Err(error);
                }
                // A manual must never illustrate behavior the application did not exhibit.
                if !trace.passed {
                    return Err(format!(
                        "scenario {} failed during manual capture (locale {locale}); run \
                         --verify-ui for the step-by-step trace",
                        scenario.id
                    )
                    .into());
                }
            }
        }

        let index = CaptureIndex {
            software_item: software_item.clone(),
            screen_id: screen.screen_id.to_string(),
            locale: locale.clone(),
            surface_width: base.width,
            surface_height: base.height,
            backend_id,
            nodes,
            captures,
        };
        fs::write(
            locale_dir.join("capture-index.json"),
            emit_capture_index_json(&index),
        )?;
        println!(
            "manual-capture screen={} locale={locale} captures={} dir={}",
            screen.screen_id,
            index.captures.len(),
            locale_dir.display()
        );
    }

    Ok(())
}

/// For every locale directory a previous capture run indexed, removes the index and exactly the
/// captures that index lists; anything else in the directory is not ours to delete. The index goes
/// first, so an interrupted cleanup never leaves one pointing at missing frames.
fn discard_previous_captures(item_dir: &Path) -> Result<(), BoxError> {
    let entries = match fs::read_dir(item_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("{}: {error}", item_dir.display()).into()),
    };
    for entry in entries {
        let locale_dir = entry?.path();
        let index = locale_dir.join("capture-index.json");
        if !index.is_file() {
            continue;
        }
        let contents = fs::read_to_string(&index)?;
        let files = indexed_capture_files(&contents);
        fs::remove_file(&index)?;
        for file in files {
            match fs::remove_file(locale_dir.join(file)) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(error.into());
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// The capture file names an index written by [`emit_capture_index_json`] lists. That emitter puts
/// each on its own `"file": "<name>"` line; only bare `.ppm` names are accepted, so an edited
/// index cannot point the cleanup outside its directory.
fn indexed_capture_files(index: &str) -> Vec<&str> {
    index
        .lines()
        .filter_map(|line| line.trim().strip_prefix("\"file\": \""))
        .filter_map(|rest| rest.split_once('"').map(|(name, _)| name))
        .filter(|name| name.ends_with(".ppm") && !name.contains(['/', '\\']))
        .collect()
}

/// The node table, with every approved string resolved from the same package and locale the
/// renderer draws from.
fn capture_nodes(
    screen: &CompiledScreenPackage,
    layout: &ScreenTextLayout,
    locale: &str,
) -> Result<Vec<CaptureNode>, BoxError> {
    screen
        .nodes
        .iter()
        .map(|node| {
            let label = match node.kind.text_key() {
                Some(key) => Some(layout.resolve_label(key, locale)?.to_string()),
                None => None,
            };
            let state_labels = match node.kind {
                CompiledNodeKind::StatusIndicator(spec) => spec
                    .state_text_keys
                    .iter()
                    .map(|key| layout.resolve_label(key, locale).map(str::to_string))
                    .collect::<Result<Vec<_>, _>>()?,
                _ => Vec::new(),
            };
            Ok(CaptureNode {
                id: node.id.to_string(),
                bounds: node.bounds,
                label,
                state_labels,
                requirement_id: node.kind.requirement_id().map(str::to_string),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discards_only_what_an_earlier_capture_run_wrote() {
        let root = std::env::temp_dir().join(format!(
            "trustsc-manual-capture-discard-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let indexed = root.join("fr-FR");
        let unrelated = root.join("notes");
        fs::create_dir_all(&indexed).unwrap();
        fs::create_dir_all(&unrelated).unwrap();
        let index = emit_capture_index_json(&CaptureIndex {
            software_item: "item".to_string(),
            screen_id: "Screen".to_string(),
            locale: "fr-FR".to_string(),
            surface_width: 1,
            surface_height: 1,
            backend_id: "lavapipe".to_string(),
            nodes: Vec::new(),
            captures: ["base.ppm", "../escape.ppm"]
                .map(|file| CaptureEntry {
                    file: file.to_string(),
                    scenario_id: None,
                    label: None,
                })
                .to_vec(),
        });
        fs::write(indexed.join("capture-index.json"), index).unwrap();
        for path in [
            indexed.join("base.ppm"),
            indexed.join("mine.ppm"),
            root.join("escape.ppm"),
            unrelated.join("picture.ppm"),
        ] {
            fs::write(path, b"x").unwrap();
        }

        discard_previous_captures(&root).unwrap();
        discard_previous_captures(&root.join("absent")).unwrap();

        assert!(!indexed.join("capture-index.json").exists());
        assert!(!indexed.join("base.ppm").exists());
        assert!(indexed.join("mine.ppm").exists());
        assert!(root.join("escape.ppm").exists());
        assert!(unrelated.join("picture.ppm").exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
