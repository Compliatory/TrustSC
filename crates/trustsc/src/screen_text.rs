//! Joins a compiled MedUI screen (`CompiledScreenPackage`) with an approved `TextPackage` to
//! produce per-node glyph draw commands, so applications and presentation adapters never need to
//! hand-roll the "resolve node text key -> compiled run -> glyph origin -> draw commands" glue
//! that `examples/hello_world` originally wrote inline.

//!
//! Two forms of the same join: [`ScreenTextLayout`] owns its results on the heap and validates the
//! package itself; [`BoundedScreenTextLayout`] holds them in caller-sized fixed buffers and performs
//! no heap allocation when it succeeds (ADR-003, "Allocation contract by phase").

use arrayvec::ArrayVec;

use crate::{
    CompiledNode, CompiledNodeKind, CompiledScreenPackage, GlyphDrawCommand, TrustScResult,
    TextPackage, TextRuntime, ValidationError, button_label_color_token,
};

/// Upper bound on glyph commands rendered for a single text run. This is one-time startup work
/// in an allocating crate (unlike the bounded, no-alloc `TextRuntime` consumers on-device), so
/// exceeding it is a configuration error, not a runtime budget violation.
pub const MAX_GLYPH_COMMANDS_PER_RUN: usize = 256;

/// The resolved glyph draw commands for a single screen node's text.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenTextRun {
    pub node_id: &'static str,
    /// The token the run is drawn in; `None` is the overlay text color. For a `Label` it is the
    /// declared `color:`. A button's declared color is the face its caption sits on, so the caption
    /// takes that face's approved pair ([`button_label_color_token`](crate::button_label_color_token)).
    pub color_token: Option<&'static str>,
    pub run_id: String,
    pub origin_x: i32,
    pub origin_y: i32,
    pub commands: Vec<GlyphDrawCommand>,
}

/// Every text run resolved from a compiled screen's nodes, alongside the text package they were
/// resolved against (so callers can access atlases, fonts, etc. without loading it twice).
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenTextLayout {
    pub package: TextPackage,
    pub runs: Vec<ScreenTextRun>,
}

impl ScreenTextLayout {
    /// Resolves every text-bearing node in `screen` (i.e. every node whose `kind.text_key()` is
    /// `Some`) against `package` for `locale`, computing each run's origin as
    /// `node.bounds.{x,y} - run_bounds.min_{x,y}` so the rendered glyphs land inside the node's
    /// allocated bounds regardless of the run's internal bearing.
    pub fn from_screen(
        screen: &'static CompiledScreenPackage,
        package: TextPackage,
        locale: &str,
    ) -> TrustScResult<Self> {
        screen.validate_approvals()?;
        if screen.draws_text() {
            package.require_approval(screen.approved_text_packages, locale)?;
        }
        let mut runs = Vec::new();
        let runtime = TextRuntime::<MAX_GLYPH_COMMANDS_PER_RUN>::new(&package)?;

        for node in screen.nodes {
            let Some(run) = resolve_node_run(&runtime, &package, node, locale)? else {
                continue;
            };
            runs.push(ScreenTextRun {
                node_id: run.node_id,
                color_token: run.color_token,
                run_id: run.run_id.to_string(),
                origin_x: run.origin_x,
                origin_y: run.origin_y,
                commands: run.commands.into_iter().collect(),
            });
        }

        drop(runtime);
        Ok(Self { package, runs })
    }

    /// The resolved run for a given node id, if that node carries text.
    pub fn find_run(&self, node_id: &str) -> Option<&ScreenTextRun> {
        self.runs.iter().find(|run| run.node_id == node_id)
    }

    /// The approved string value for `text_key` in `locale`, independent of any screen node.
    pub fn resolve_label(&self, text_key: &str, locale: &str) -> TrustScResult<&str> {
        self.package
            .find_approved_string(text_key, locale)
            .map(|approved_string| approved_string.value.as_str())
            .ok_or_else(|| {
                ValidationError::new(format!(
                    "approved text package does not contain approved string {text_key} for locale {locale}"
                ))
            })
    }
}

/// One node's resolved text in fixed storage: at most `MAX_COMMANDS` glyph commands, and a run id
/// borrowed from the text package instead of cloned.
#[derive(Clone, Debug, PartialEq)]
pub struct BoundedScreenTextRun<'package, const MAX_COMMANDS: usize> {
    pub node_id: &'static str,
    /// As [`ScreenTextRun::color_token`].
    pub color_token: Option<&'static str>,
    pub run_id: &'package str,
    pub origin_x: i32,
    pub origin_y: i32,
    pub commands: ArrayVec<GlyphDrawCommand, MAX_COMMANDS>,
}

/// The screen↔text join in fixed storage: at most `MAX_NODES` text-bearing nodes of at most
/// `MAX_COMMANDS` glyph commands each. Building one successfully performs no heap allocation;
/// exceeding either capacity is a configuration error, never a truncation. The error paths still
/// allocate their message.
///
/// The value is stored inline and its size grows with `MAX_NODES * MAX_COMMANDS` whether or not the
/// capacity is used, so size both from the compiled screen and check the target's stack budget.
///
/// This bounds the *join* only: [`TextPackage`] is a heap-backed structure. A target with no
/// allocator at all uses `trustsc-text-static` instead (ADR-024).
#[derive(Clone, Debug, PartialEq)]
pub struct BoundedScreenTextLayout<'package, const MAX_NODES: usize, const MAX_COMMANDS: usize> {
    runs: ArrayVec<BoundedScreenTextRun<'package, MAX_COMMANDS>, MAX_NODES>,
}

impl<'package, const MAX_NODES: usize, const MAX_COMMANDS: usize>
    BoundedScreenTextLayout<'package, MAX_NODES, MAX_COMMANDS>
{
    /// Resolves `screen` against `package` for `locale` exactly as
    /// [`ScreenTextLayout::from_screen`] does.
    ///
    /// `package` must **already have been validated** (for instance by an earlier
    /// [`TextRuntime::new`], or offline against the same bytes): full validation allocates, so it
    /// is not repeated here. Dangling references still fail with a typed error.
    pub fn from_validated_package(
        screen: &'static CompiledScreenPackage,
        package: &'package TextPackage,
        locale: &str,
    ) -> TrustScResult<Self> {
        screen.validate_approvals()?;
        if screen.draws_text() {
            package.require_approval(screen.approved_text_packages, locale)?;
        }
        let runtime = TextRuntime::<MAX_COMMANDS>::from_validated_package(package);
        let mut runs = ArrayVec::new();

        for node in screen.nodes {
            let Some(run) = resolve_node_run(&runtime, package, node, locale)? else {
                continue;
            };
            runs.try_push(run).map_err(|_| {
                ValidationError::new(format!(
                    "screen has more than {MAX_NODES} text-bearing nodes (first overflow: {})",
                    node.id
                ))
            })?;
        }

        Ok(Self { runs })
    }

    /// Every resolved run, in screen node order.
    pub fn runs(&self) -> &[BoundedScreenTextRun<'package, MAX_COMMANDS>] {
        &self.runs
    }

    /// The resolved run for a given node id, if that node carries text.
    pub fn find_run(&self, node_id: &str) -> Option<&BoundedScreenTextRun<'package, MAX_COMMANDS>> {
        self.runs.iter().find(|run| run.node_id == node_id)
    }
}

/// The join for one node, shared by both layout forms so they cannot drift apart. `None` for a
/// node that carries no static text. Allocates only to describe an error.
fn resolve_node_run<'package, const MAX_COMMANDS: usize>(
    runtime: &TextRuntime<'_, MAX_COMMANDS>,
    package: &'package TextPackage,
    node: &CompiledNode,
    locale: &str,
) -> TrustScResult<Option<BoundedScreenTextRun<'package, MAX_COMMANDS>>> {
    let Some(text_key) = node.kind.text_key() else {
        return Ok(None);
    };

    let run = package.find_run_for_string(text_key, locale).ok_or_else(|| {
        ValidationError::new(format!(
            "approved text package does not contain a compiled run for {text_key} in \
             locale {locale} (node {})",
            node.id
        ))
    })?;
    let run_id = run.id.as_str();
    let run_bounds = package.measure_run_bounds(run)?;
    // A Button's or CriticalButton's label centers inside its face (ADR-015); every other static
    // text kind keeps its top-left anchoring. The compile-time budget guarantees the run fits, so
    // the centering offsets never push it outside the node's bounds.
    let (origin_x, origin_y) = trustsc_text_static::layout::place_in(
        (
            node.bounds.x,
            node.bounds.y,
            node.bounds.width,
            node.bounds.height,
        ),
        run_bounds,
        matches!(node.kind, CompiledNodeKind::Button(_) | CompiledNodeKind::CriticalButton(_)),
    )
    .map_err(|error| {
        ValidationError::new(format!(
            "screen text origin for node {} run {run_id}: {error}",
            node.id
        ))
    })?;

    let color_token = match node.kind {
        CompiledNodeKind::Label(specification) => Some(specification.color_token),
        CompiledNodeKind::Button(specification) => {
            button_label_color_token(specification.color_token)
        }
        CompiledNodeKind::CriticalButton(specification) => {
            button_label_color_token(specification.color_token)
        }
        _ => None,
    };

    Ok(Some(BoundedScreenTextRun {
        node_id: node.id,
        color_token,
        run_id,
        origin_x,
        origin_y,
        commands: runtime.render_run(run_id, origin_x, origin_y)?,
    }))
}

#[cfg(test)]
mod tests {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/test-support/approved.rs"));
    use super::*;
    use crate::{
        CompiledNode, CompiledNodeKind, CriticalButtonSpec, DEFAULT_STANDARD_HELLO_WORLD_STRING_ID,
        DEFAULT_STANDARD_HELLO_WORLD_TEXT, LayoutKind, LayoutSpec, Rect, SystemEvent,
        default_standard_text_package,
    };

    const SCREEN: CompiledScreenPackage = CompiledScreenPackage {
        screen_id: "ScreenTextTest",
        layout: LayoutSpec {
            kind: LayoutKind::Vertical,
            spacing: 8,
            padding: 16,
        },
        nodes: &[CompiledNode {
            id: "greeting-label",
            bounds: Rect {
                x: 24,
                y: 40,
                width: 400,
                height: 80,
            },
            kind: CompiledNodeKind::CriticalButton(CriticalButtonSpec {
                requirement_id: "REQ-TEST-001",
                text_key: DEFAULT_STANDARD_HELLO_WORLD_STRING_ID,
                color_token: "Theme.Colors.PrimaryAction",
                on_press: SystemEvent::NoOp,
            }),
        }],
        golden_references: &[],
        approved_text_packages: &[],
        approved_font_packages: &[],
        approved_image_packages: &[],
    };

    #[test]
    fn resolves_a_run_and_commands_for_every_text_bearing_node() {
        let package = default_standard_text_package().expect("standard package should load");
        let layout =
            ScreenTextLayout::from_screen(approved(&SCREEN), package, "en-US").expect("layout should build");

        let run = layout
            .find_run("greeting-label")
            .expect("greeting-label should have a resolved run");

        let compiled_run = layout
            .package
            .find_run(&run.run_id)
            .expect("resolved run id should exist in the package");
        let expected_command_count = compiled_run
            .glyphs
            .iter()
            .filter(|glyph| {
                layout
                    .package
                    .find_glyph(glyph.atlas_index, glyph.glyph_id)
                    .is_some_and(|atlas_glyph| atlas_glyph.width > 0 && atlas_glyph.height > 0)
            })
            .count();

        assert_eq!(run.commands.len(), expected_command_count);
        assert!(!run.commands.is_empty());
    }

    #[test]
    fn critical_button_origin_centers_the_run_inside_its_bounds() {
        let package = default_standard_text_package().expect("standard package should load");
        let package_for_bounds = default_standard_text_package().expect("second load");
        let layout = ScreenTextLayout::from_screen(approved(&SCREEN), package, "en-US")
            .expect("layout should build");

        let run = layout.find_run("greeting-label").expect("run should exist");
        let compiled_run = package_for_bounds
            .find_run(&run.run_id)
            .expect("run should exist in a freshly loaded package");
        let run_bounds = package_for_bounds
            .measure_run_bounds(compiled_run)
            .expect("run bounds should be measurable");

        let node = SCREEN.find_node("greeting-label").expect("node should exist");
        let expected_x = node.bounds.x - run_bounds.min_x
            + (node.bounds.width.saturating_sub(run_bounds.width()) / 2) as i32;
        let expected_y = node.bounds.y - run_bounds.min_y
            + (node.bounds.height.saturating_sub(run_bounds.height()) / 2) as i32;
        assert_eq!(run.origin_x, expected_x);
        assert_eq!(run.origin_y, expected_y);
    }

    #[test]
    fn a_button_caption_takes_the_label_of_its_face() {
        for &(token, _) in crate::THEME_COLORS {
            for critical in [false, true] {
                let kind = if critical {
                    CompiledNodeKind::CriticalButton(CriticalButtonSpec {
                        requirement_id: "REQ-TEST-001",
                        text_key: DEFAULT_STANDARD_HELLO_WORLD_STRING_ID,
                        color_token: token,
                        on_press: SystemEvent::NoOp,
                    })
                } else {
                    CompiledNodeKind::Button(crate::ButtonSpec {
                        text_key: DEFAULT_STANDARD_HELLO_WORLD_STRING_ID,
                        color_token: token,
                        source: "A",
                        requirement_id: None,
                    })
                };
                let screen: &'static CompiledScreenPackage =
                    Box::leak(Box::new(CompiledScreenPackage {
                        nodes: Box::leak(Box::new([CompiledNode {
                            id: "button",
                            bounds: Rect { x: 0, y: 0, width: 400, height: 80 },
                            kind,
                        }])),
                        ..SCREEN
                    }));
                let package = default_standard_text_package().expect("standard package");
                let layout = ScreenTextLayout::from_screen(approved(screen), package, "en-US")
                    .expect("layout should build");
                assert_eq!(layout.runs[0].color_token, crate::button_label_color_token(token));
            }
        }
    }

    #[test]
    fn label_origin_stays_top_left_anchored() {
        const LABEL_SCREEN: CompiledScreenPackage = CompiledScreenPackage {
            screen_id: "ScreenTextLabelTest",
            layout: LayoutSpec { kind: LayoutKind::Vertical, spacing: 8, padding: 16 },
            nodes: &[CompiledNode {
                id: "greeting-label",
                bounds: Rect { x: 24, y: 40, width: 400, height: 80 },
                kind: CompiledNodeKind::Label(crate::LabelSpec {
                    text_key: DEFAULT_STANDARD_HELLO_WORLD_STRING_ID,
                    color_token: "Theme.Colors.Title",
                }),
            }],
            golden_references: &[],
            approved_text_packages: &[],
            approved_font_packages: &[],
            approved_image_packages: &[],
        };

        let package = default_standard_text_package().expect("standard package should load");
        let package_for_bounds = default_standard_text_package().expect("second load");
        let layout = ScreenTextLayout::from_screen(approved(&LABEL_SCREEN), package, "en-US")
            .expect("layout should build");

        let run = layout.find_run("greeting-label").expect("run should exist");
        let compiled_run = package_for_bounds
            .find_run(&run.run_id)
            .expect("run should exist in a freshly loaded package");
        let run_bounds = package_for_bounds
            .measure_run_bounds(compiled_run)
            .expect("run bounds should be measurable");

        let node = LABEL_SCREEN.find_node("greeting-label").expect("node should exist");
        assert_eq!(run.origin_x, node.bounds.x - run_bounds.min_x);
        assert_eq!(run.origin_y, node.bounds.y - run_bounds.min_y);
    }

    #[test]
    fn resolve_label_returns_approved_string_value() {
        let package = default_standard_text_package().expect("standard package should load");
        let layout = ScreenTextLayout::from_screen(approved(&SCREEN), package, "en-US")
            .expect("layout should build");

        let label = layout
            .resolve_label(DEFAULT_STANDARD_HELLO_WORLD_STRING_ID, "en-US")
            .expect("label should resolve");

        assert_eq!(label, DEFAULT_STANDARD_HELLO_WORLD_TEXT);
    }

    #[test]
    fn bounded_layout_matches_the_allocating_layout() {
        let package = default_standard_text_package().expect("standard package should load");
        let reference = ScreenTextLayout::from_screen(approved(&SCREEN), package.clone(), "en-US")
            .expect("layout should build");
        let bounded = BoundedScreenTextLayout::<4, MAX_GLYPH_COMMANDS_PER_RUN>::from_validated_package(
            approved(&SCREEN), &package, "en-US",
        )
        .expect("bounded layout should build");

        assert_eq!(bounded.runs().len(), reference.runs.len());
        for run in &reference.runs {
            let other = bounded.find_run(run.node_id).expect("same nodes");
            assert_eq!(other.run_id, run.run_id);
            assert_eq!((other.origin_x, other.origin_y), (run.origin_x, run.origin_y));
            assert_eq!(other.commands.as_slice(), run.commands.as_slice());
        }
    }

    #[test]
    fn bounded_layout_refuses_to_truncate() {
        let package = default_standard_text_package().expect("standard package should load");

        let nodes = BoundedScreenTextLayout::<0, MAX_GLYPH_COMMANDS_PER_RUN>::from_validated_package(
            approved(&SCREEN), &package, "en-US",
        )
        .expect_err("no room for the node");
        assert!(nodes.to_string().contains("more than 0 text-bearing nodes"));

        let commands = BoundedScreenTextLayout::<4, 1>::from_validated_package(
            approved(&SCREEN), &package, "en-US",
        )
        .expect_err("no room for the glyphs");
        assert!(commands.to_string().contains("capacity exceeded"));
    }

    #[test]
    fn errors_when_locale_has_no_compiled_run() {
        let package = default_standard_text_package().expect("standard package should load");
        let error = ScreenTextLayout::from_screen(approved(&SCREEN), package, "de-DE")
            .expect_err("de-DE has no compiled run in the standard package");

        assert!(error.to_string().contains("de-DE"));
    }
}
