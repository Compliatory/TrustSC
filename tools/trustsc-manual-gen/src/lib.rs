//! `trustsc-manual-gen` (ADR-016 §7, stage 2): turns an application's `--manual-capture` output
//! plus an authored `manual.toml` into a localized, illustrated user manual —
//! `<out-dir>/<locale>/{manual.md, images/*.png}`. Host tooling only.
//!
//! Positions and on-screen wording come from `capture-index.json`, i.e. from what the device
//! renders. The prose in `manual.toml` is host documentation, deliberately outside the approved
//! string boundary.

mod image;
mod png;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::image::{Region, parse_ppm};

/// The `manual.toml` recipe.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manual {
    /// Integer box-filter factor applied to captures before they are embedded.
    #[serde(default = "default_image_scale_divisor")]
    image_scale_divisor: u32,
    locales: BTreeMap<String, LocaleText>,
    #[serde(rename = "section")]
    sections: Vec<Section>,
}

fn default_image_scale_divisor() -> u32 {
    1
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LocaleText {
    title: String,
    intro: String,
    /// Introduces the list of a status indicator's states.
    states_heading: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Section {
    id: String,
    /// `base`, or `<scenario-id>/<capture-label>`.
    capture: String,
    /// Node ids, in callout-number order.
    #[serde(default)]
    callouts: Vec<String>,
    text: BTreeMap<String, SectionText>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SectionText {
    heading: String,
    body: String,
    /// Node id -> what the numbered element is for.
    #[serde(default)]
    callouts: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct CaptureIndex {
    schema_version: u32,
    index_kind: String,
    locale: String,
    surface_width: u32,
    surface_height: u32,
    nodes: Vec<Node>,
    captures: Vec<Capture>,
}

#[derive(Debug, Deserialize)]
struct Node {
    id: String,
    bounds: Bounds,
    label: Option<String>,
    state_labels: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Bounds {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

#[derive(Debug, Deserialize)]
struct Capture {
    file: String,
    scenario_id: Option<String>,
    label: Option<String>,
}

impl Capture {
    fn reference(&self) -> String {
        match (&self.scenario_id, &self.label) {
            (Some(scenario), Some(label)) => format!("{scenario}/{label}"),
            _ => "base".to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Summary {
    pub locales: usize,
    pub sections: usize,
    pub images: usize,
}

/// Generates the manual for every locale `manual_path` declares. `capture_dir` holds one
/// `<locale>/capture-index.json` per captured locale. Everything is rendered in memory before the
/// first write, so a failing run leaves `out_dir` untouched.
pub fn generate(manual_path: &Path, capture_dir: &Path, out_dir: &Path) -> Result<Summary, String> {
    let manual: Manual = toml::from_str(&read_text(manual_path)?)
        .map_err(|error| format!("{}: {error}", manual_path.display()))?;
    validate_manual(&manual)?;
    check_captured_locales(&manual, capture_dir)?;

    let mut outputs: Vec<(String, String, Vec<(String, Vec<u8>)>)> = Vec::new();
    for (locale, text) in &manual.locales {
        let locale_dir = capture_dir.join(locale);
        let index = load_index(&locale_dir.join("capture-index.json"), locale)?;
        let (markdown, images) = render_locale(&manual, locale, text, &index, &locale_dir)?;
        outputs.push((locale.clone(), markdown, images));
    }

    let mut image_count = 0;
    for (locale, markdown, images) in &outputs {
        let locale_out = out_dir.join(locale);
        let image_dir = locale_out.join("images");
        fs::create_dir_all(&image_dir).map_err(|error| io_error(&image_dir, error))?;
        remove_stale_images(&image_dir)?;
        for (name, bytes) in images {
            let path = image_dir.join(name);
            fs::write(&path, bytes).map_err(|error| io_error(&path, error))?;
            image_count += 1;
        }
        let path = locale_out.join("manual.md");
        fs::write(&path, markdown).map_err(|error| io_error(&path, error))?;
    }

    Ok(Summary {
        locales: outputs.len(),
        sections: manual.sections.len(),
        images: image_count,
    })
}

fn io_error(path: &Path, error: std::io::Error) -> String {
    format!("{}: {error}", path.display())
}

fn read_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| io_error(path, error))
}

fn validate_manual(manual: &Manual) -> Result<(), String> {
    if manual.locales.is_empty() || manual.sections.is_empty() {
        return Err("a manual needs at least one locale and one section".to_string());
    }
    for locale in manual.locales.keys() {
        if !is_plain_name(locale) {
            return Err(format!("locale '{locale}' is not usable as a directory name"));
        }
    }
    let mut ids = BTreeSet::new();
    for section in &manual.sections {
        if !is_plain_name(&section.id) || !ids.insert(section.id.as_str()) {
            return Err(format!(
                "section id '{}' must be unique and use only letters, digits, '-' or '_'",
                section.id
            ));
        }
        let callouts: BTreeSet<&str> = section.callouts.iter().map(String::as_str).collect();
        if callouts.len() != section.callouts.len() {
            return Err(format!("section {} repeats a callout", section.id));
        }
        for locale in section.text.keys() {
            if !manual.locales.contains_key(locale) {
                return Err(format!(
                    "section {} has text for undeclared locale {locale}",
                    section.id
                ));
            }
        }
        for locale in manual.locales.keys() {
            let text = section
                .text
                .get(locale)
                .ok_or_else(|| format!("section {} has no {locale} text", section.id))?;
            let described: BTreeSet<&str> = text.callouts.keys().map(String::as_str).collect();
            if described != callouts {
                return Err(format!(
                    "section {} ({locale}) must describe exactly the callouts it declares",
                    section.id
                ));
            }
        }
    }
    Ok(())
}

fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A locale the application captured but the manual does not cover is an error: adding a locale
/// to the text package must not silently ship without a manual (ADR-016 consequences).
fn check_captured_locales(manual: &Manual, capture_dir: &Path) -> Result<(), String> {
    let entries = fs::read_dir(capture_dir).map_err(|error| io_error(capture_dir, error))?;
    for entry in entries {
        let entry = entry.map_err(|error| io_error(capture_dir, error))?;
        if !entry.path().join("capture-index.json").is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if !manual.locales.contains_key(&name) {
            return Err(format!(
                "captures exist for locale {name} but the manual does not declare it"
            ));
        }
    }
    Ok(())
}

fn load_index(path: &Path, locale: &str) -> Result<CaptureIndex, String> {
    let index: CaptureIndex = serde_json::from_str(&read_text(path)?)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if index.schema_version != 1 || index.index_kind != "trustsc-manual-capture" {
        return Err(format!(
            "{}: not a version 1 manual capture index",
            path.display()
        ));
    }
    if index.locale != locale {
        return Err(format!(
            "{}: index is for locale {}, expected {locale}",
            path.display(),
            index.locale
        ));
    }
    Ok(index)
}

type Rendered = (String, Vec<(String, Vec<u8>)>);

fn render_locale(
    manual: &Manual,
    locale: &str,
    text: &LocaleText,
    index: &CaptureIndex,
    locale_dir: &Path,
) -> Result<Rendered, String> {
    let mut markdown = format!(
        "<!-- Generated by trustsc-manual-gen. Do not edit. -->\n\n# {}\n\n{}\n",
        text.title.trim(),
        text.intro.trim()
    );
    let mut images = Vec::with_capacity(manual.sections.len());
    let divisor = manual.image_scale_divisor;

    for section in &manual.sections {
        let section_text = &section.text[locale];
        let capture = index
            .captures
            .iter()
            .find(|capture| capture.reference() == section.capture)
            .ok_or_else(|| {
                format!(
                    "section {} names capture '{}', which locale {locale} does not have",
                    section.id, section.capture
                )
            })?;
        let file = Path::new(&capture.file);
        if file.file_name() != Some(file.as_os_str()) {
            return Err(format!("capture file '{}' is not a bare name", capture.file));
        }
        let path = locale_dir.join(file);
        let frame = parse_ppm(&fs::read(&path).map_err(|error| io_error(&path, error))?)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if (frame.width, frame.height) != (index.surface_width, index.surface_height) {
            return Err(format!(
                "{}: capture size differs from the indexed surface",
                path.display()
            ));
        }
        let mut picture = frame.downscale(divisor)?;

        let mut legend = String::new();
        let mut markers = Vec::with_capacity(section.callouts.len());
        for (position, node_id) in section.callouts.iter().enumerate() {
            let node = index
                .nodes
                .iter()
                .find(|node| &node.id == node_id)
                .ok_or_else(|| {
                    format!(
                        "section {} calls out unknown node '{node_id}'",
                        section.id
                    )
                })?;
            let scale = i64::from(divisor);
            markers.push(Region {
                x: i64::from(node.bounds.x) / scale,
                y: i64::from(node.bounds.y) / scale,
                width: i64::from(node.bounds.width) / scale,
                height: i64::from(node.bounds.height) / scale,
            });

            let number = position + 1;
            legend.push_str(&format!("{number}. "));
            if let Some(label) = &node.label {
                legend.push_str(&format!("**{}** — ", escape_markdown(label)));
            }
            legend.push_str(section_text.callouts[node_id].trim());
            if !node.state_labels.is_empty() {
                let states: Vec<String> = node
                    .state_labels
                    .iter()
                    .map(|label| format!("**{}**", escape_markdown(label)))
                    .collect();
                legend.push_str(&format!(
                    " {} {}.",
                    text.states_heading.trim(),
                    states.join(", ")
                ));
            }
            legend.push('\n');
        }

        // Outlines first so that no outline ever crosses a number.
        for region in &markers {
            picture.outline(*region);
        }
        for (position, region) in markers.iter().enumerate() {
            picture.marker(*region, position + 1);
        }

        let image_name = format!("{}.png", section.id);
        markdown.push_str(&format!(
            "\n## {}\n\n{}\n\n![{}](images/{image_name})\n",
            section_text.heading.trim(),
            section_text.body.trim(),
            escape_markdown(section_text.heading.trim()),
        ));
        if !legend.is_empty() {
            markdown.push('\n');
            markdown.push_str(&legend);
        }
        images.push((
            image_name,
            png::encode_rgb(picture.width, picture.height, &picture.rgb)?,
        ));
    }

    Ok((markdown, images))
}

fn escape_markdown(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        if matches!(character, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// Removes only the PNGs a previous run could have written, so a renamed section leaves no orphan.
fn remove_stale_images(image_dir: &Path) -> Result<(), String> {
    for entry in fs::read_dir(image_dir).map_err(|error| io_error(image_dir, error))? {
        let path = entry.map_err(|error| io_error(image_dir, error))?.path();
        if path.extension().is_some_and(|extension| extension == "png") {
            fs::remove_file(&path).map_err(|error| io_error(&path, error))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
