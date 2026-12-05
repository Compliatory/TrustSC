//! Check implementations (ADR-016 §2). Every function here is pure: it reads pixels out of a
//! [`FramePixels`] and compiled/expected data, and returns a [`CheckResult`] with concrete
//! expected/measured payloads. No function in this module allocates GPU state or touches
//! anything outside its arguments.

use trustsc_ui::{CompiledNode, CompiledNodeKind, CvCheckKind, GoldenReferenceEntry, Rect, resolve_color_token};

use crate::{
    CheckKind, CheckOutcome, CheckPayload, CheckResult, FrameExpectations, FramePixels,
    MIN_TEXT_CONTRAST_X100, color_hash, contrast_ratio_x100,
};

/// Per-channel background-differencing threshold used by [`GoldenBounds`](CheckKind::GoldenBounds)
/// and [`InkContainment`](CheckKind::InkContainment) to decide whether a pixel is "ink" (part of
/// the node's own rendered content) rather than background: any channel differing from the
/// expected background by more than this many UNORM steps counts as ink. Chosen generously above
/// antialiasing noise (which stays within a few steps of the background near a glyph edge) while
/// staying far below any real content color, which differs from the surrounding background by
/// tens to hundreds of steps in this theme table.
const INK_DELTA: u8 = 8;

/// Search-region margin (pixels) added around a golden reference's declared bounds before
/// looking for ink: wide enough to catch a real rendering overflow, tight enough to stay cheap.
const GOLDEN_SEARCH_MARGIN: i32 = 8;

/// Margin (pixels) added around a node's bounds when checking for ink that escaped its box —
/// the same figure as [`GOLDEN_SEARCH_MARGIN`] for the same reason (ADR-014 bounds are already
/// statically disjoint, so this just needs to be wider than any plausible overflow).
const CONTAINMENT_MARGIN: i32 = 8;

/// Per-channel UNORM tolerance for [`ChromeColor`](CheckKind::ChromeColor): rounding a theme
/// float to a byte can land the expected value off by one step from what an implementation
/// legitimately rounds to, per ADR-016 §2.
const CHROME_TOLERANCE: u8 = 1;

/// Panel interior inset (pixels): panels are solid underlays with no label, so 1px away from the
/// declared edge is already clear of any border-antialiasing artifact.
const PANEL_INSET: i32 = 1;

/// Button/CriticalButton face inset (pixels) from every edge before sampling — keeps the
/// sampled band off the outer edge's antialiasing.
const BUTTON_EDGE_INSET: i32 = 4;

/// Height (pixels) of each sampled edge band on a button face. Two bands are sampled — one just
/// inside the top edge, one just inside the bottom edge — because the label is centered
/// vertically (ADR-015 layout) and never reaches these bands for any realistic button size.
const BUTTON_BAND_HEIGHT: i32 = 6;

/// Text-input field inset (pixels): identical reasoning to [`BUTTON_EDGE_INSET`].
const TEXT_INPUT_EDGE_INSET: i32 = 4;

/// Text-input sampled band height (pixels): identical reasoning to [`BUTTON_BAND_HEIGHT`]. Field
/// content is left-aligned text plus a caret, both vertically centered, so top/bottom bands stay
/// clear of them too.
const TEXT_INPUT_BAND_HEIGHT: i32 = 6;

fn is_ink(pixel: [u8; 4], background: [u8; 4]) -> bool {
    pixel
        .iter()
        .zip(background.iter())
        .any(|(&sample, &back)| sample.abs_diff(back) > INK_DELTA)
}

fn channelwise_max_delta(measured: [u8; 4], expected: [u8; 4]) -> u8 {
    measured
        .iter()
        .zip(expected.iter())
        .map(|(&sample, &target)| sample.abs_diff(target))
        .max()
        .unwrap_or(0)
}

fn point_in_rect(x: i32, y: i32, rect: Rect) -> bool {
    x >= rect.x
        && y >= rect.y
        && x < rect.x + rect.width as i32
        && y < rect.y + rect.height as i32
}

fn rect_contains(outer: Rect, inner: Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.x + inner.width as i32 <= outer.x + outer.width as i32
        && inner.y + inner.height as i32 <= outer.y + outer.height as i32
}

/// Expands `rect` by `margin` on every side and clamps the result to `0..frame_width` /
/// `0..frame_height`, so a search region always stays inside the frame that was actually
/// captured.
fn expand_and_clamp(rect: Rect, margin: i32, frame_width: u32, frame_height: u32) -> Rect {
    let x0 = (rect.x - margin).max(0);
    let y0 = (rect.y - margin).max(0);
    let x1 = (rect.x + rect.width as i32 + margin)
        .min(frame_width as i32)
        .max(x0);
    let y1 = (rect.y + rect.height as i32 + margin)
        .min(frame_height as i32)
        .max(y0);
    Rect {
        x: x0,
        y: y0,
        width: (x1 - x0) as u32,
        height: (y1 - y0) as u32,
    }
}

/// Shrinks `rect` by `amount` on every side; `None` if nothing sensible remains.
fn inset(rect: Rect, amount: i32) -> Option<Rect> {
    let width = rect.width as i32 - 2 * amount;
    let height = rect.height as i32 - 2 * amount;
    if width <= 0 || height <= 0 {
        return None;
    }
    Some(Rect {
        x: rect.x + amount,
        y: rect.y + amount,
        width: width as u32,
        height: height as u32,
    })
}

/// Two horizontal bands just inside the top and bottom edges of `bounds`, both clear of a
/// vertically centered label/caret. `None` if `bounds` is too small to fit the insets and bands
/// without the two bands overlapping.
fn edge_bands(bounds: Rect, edge_inset: i32, band_height: i32) -> Option<[Rect; 2]> {
    let x = bounds.x + edge_inset;
    let width = bounds.width as i32 - 2 * edge_inset;
    if width <= 0 {
        return None;
    }
    let min_height_needed = 2 * edge_inset + 2 * band_height;
    if (bounds.height as i32) < min_height_needed {
        return None;
    }
    let top = Rect {
        x,
        y: bounds.y + edge_inset,
        width: width as u32,
        height: band_height as u32,
    };
    let bottom = Rect {
        x,
        y: bounds.y + bounds.height as i32 - edge_inset - band_height,
        width: width as u32,
        height: band_height as u32,
    };
    Some([top, bottom])
}

fn theme_byte(component: f32) -> u8 {
    let scaled = component * 255.0;
    let rounded = (scaled + 0.5).floor();
    if rounded <= 0.0 {
        0
    } else if rounded >= 255.0 {
        255
    } else {
        rounded as u8
    }
}

pub(crate) fn theme_bytes(rgba: [f32; 4]) -> [u8; 4] {
    [
        theme_byte(rgba[0]),
        theme_byte(rgba[1]),
        theme_byte(rgba[2]),
        theme_byte(rgba[3]),
    ]
}

/// The background a pixel at `(x, y)` should be compared against when deciding whether it is
/// "ink". Two layers, checked nearest-first:
/// 1. A non-Panel chrome-bearing node (`Button`/`CriticalButton`/`TextInput`) whose bounds
///    contain the point: its own resolved face color, since that node's label glyphs render on
///    top of its own solid fill, not on whatever sits behind it.
/// 2. A [`Panel`](CompiledNodeKind::Panel) whose bounds contain the point: its resolved fill —
///    panels are full-bleed decorative underlays that other nodes render on top of (ADR-014,
///    exempt from the overlap rule). Panels are compiled in draw order, and a `Row`'s
///    `background` panel can nest inside an enclosing panel (both exempt from the overlap rule,
///    so their bounds can legitimately overlap); the *last* matching panel in `all_nodes` is the
///    topmost one actually visible at this pixel, so the search runs back-to-front.
/// Falls back to `fallback` (the frame's clear color) if neither layer applies. Without this, any
/// node drawn over a themed panel or a solid control face — e.g. a topbar label sitting on a
/// panel, or a button's own caption sitting on its face color — has its ink test run against the
/// wrong reference and fails even though it rendered correctly.
fn local_background_at(x: i32, y: i32, all_nodes: &[CompiledNode], fallback: [u8; 4]) -> [u8; 4] {
    for other in all_nodes {
        if matches!(other.kind, CompiledNodeKind::Panel(_)) {
            continue;
        }
        if point_in_rect(x, y, other.bounds) {
            if let Some(rgba) = face_color(other) {
                return rgba;
            }
        }
    }
    for other in all_nodes.iter().rev() {
        if let CompiledNodeKind::Panel(spec) = other.kind {
            if point_in_rect(x, y, other.bounds) {
                if let Some(rgba) = resolve_color_token(spec.color_token) {
                    return theme_bytes(rgba);
                }
            }
        }
    }
    fallback
}

/// The solid color a control paints behind its own text, whatever its size: unlike
/// [`chrome_sampling`], this needs no room for glyph-free bands.
fn face_color(node: &CompiledNode) -> Option<[u8; 4]> {
    match node.kind {
        CompiledNodeKind::Button(spec) => resolve_color_token(spec.color_token).map(theme_bytes),
        CompiledNodeKind::CriticalButton(spec) => {
            resolve_color_token(spec.color_token).map(theme_bytes)
        }
        CompiledNodeKind::TextInput(_) => resolve_color_token("Theme.Colors.Neutral")
            .map(|[r, g, b, a]| theme_bytes([r * 0.35, g * 0.35, b * 0.35, a])),
        _ => None,
    }
}

/// Resolves the glyph-free chrome sampling regions for one node, per ADR-016 §2: derived from
/// the compiled node kind, never guessed. Returns `None` for kinds with no solid, glyph-free
/// samplable region (`Label`, `Clock`, `NumericDisplay`, `Image`, `VulkanViewport`, `SignalTrace`
/// — the latter two render live streamed content, not an approved static color, so ADR-016/018
/// only ever check their ink stays within bounds, never a specific expected color) and for
/// `StatusIndicator`, whose active-state color token depends on runtime source state that this
/// pure, compiled-data-only engine does not carry — a future wave can extend
/// [`FrameExpectations`] with a resolved active-state token to bring it into scope.
fn chrome_sampling(node: &CompiledNode) -> Option<(String, [u8; 4], Vec<Rect>)> {
    match node.kind {
        CompiledNodeKind::Panel(spec) => {
            let rgba = resolve_color_token(spec.color_token)?;
            let region = inset(node.bounds, PANEL_INSET)?;
            Some((spec.color_token.to_string(), theme_bytes(rgba), vec![region]))
        }
        CompiledNodeKind::Button(spec) => {
            let rgba = resolve_color_token(spec.color_token)?;
            let bands = edge_bands(node.bounds, BUTTON_EDGE_INSET, BUTTON_BAND_HEIGHT)?;
            Some((spec.color_token.to_string(), theme_bytes(rgba), bands.to_vec()))
        }
        CompiledNodeKind::CriticalButton(spec) => {
            let rgba = resolve_color_token(spec.color_token)?;
            let bands = edge_bands(node.bounds, BUTTON_EDGE_INSET, BUTTON_BAND_HEIGHT)?;
            Some((spec.color_token.to_string(), theme_bytes(rgba), bands.to_vec()))
        }
        CompiledNodeKind::TextInput(_) => {
            // The adapter tints an unfocused field from Theme.Colors.Neutral scaled by 0.35
            // (adapters/trustsc-vulkan-winit/src/renderer.rs `create_interactive_rect_resources`),
            // not from the node's own `color_token` (that token tints the caret instead).
            let neutral = resolve_color_token("Theme.Colors.Neutral")?;
            let scaled = [neutral[0] * 0.35, neutral[1] * 0.35, neutral[2] * 0.35, neutral[3]];
            let bands = edge_bands(node.bounds, TEXT_INPUT_EDGE_INSET, TEXT_INPUT_BAND_HEIGHT)?;
            Some((
                "Theme.Colors.Neutral*0.35".to_string(),
                theme_bytes(scaled),
                bands.to_vec(),
            ))
        }
        CompiledNodeKind::StatusIndicator(_)
        | CompiledNodeKind::Label(_)
        | CompiledNodeKind::Clock(_)
        | CompiledNodeKind::NumericDisplay(_)
        | CompiledNodeKind::Image(_)
        | CompiledNodeKind::VulkanViewport(_)
        | CompiledNodeKind::SignalTrace(_) => None,
    }
}

pub(crate) fn chrome_color_check(
    node: &CompiledNode,
    all_nodes: &[CompiledNode],
    frame: &FramePixels,
    requirement_id: Option<String>,
) -> Option<CheckResult> {
    let (expected_token, expected_rgba, bands) = chrome_sampling(node)?;

    let mut sample_count: u32 = 0;
    let mut max_channel_delta: u8 = 0;
    let mut measured_rgba = expected_rgba;
    // What follows a panel in node order is painted over it, a nested background included.
    let later_panels: Vec<Rect> = match node.kind {
        CompiledNodeKind::Panel(_) => all_nodes
            .iter()
            .skip_while(|other| other.id != node.id)
            .skip(1)
            .filter(|other| matches!(other.kind, CompiledNodeKind::Panel(_)))
            .map(|other| other.bounds)
            .collect(),
        _ => Vec::new(),
    };

    for band in &bands {
        for y in band.y..(band.y + band.height as i32) {
            for x in band.x..(band.x + band.width as i32) {
                if all_nodes.iter().any(|other| {
                    other.id != node.id
                        && !matches!(other.kind, CompiledNodeKind::Panel(_))
                        && point_in_rect(x, y, other.bounds)
                }) || later_panels.iter().any(|&later| point_in_rect(x, y, later))
                {
                    // Covered by a later panel, or by another (non-Panel) node's own content, not this node's chrome
                    // fill. Panels are full-bleed underlays other nodes sit on top of by design
                    // (ADR-014), so an earlier Panel is never itself a covering sibling.
                    continue;
                }
                let Some(pixel) = frame.pixel(x, y) else {
                    continue;
                };
                sample_count += 1;
                let delta = channelwise_max_delta(pixel, expected_rgba);
                if delta > max_channel_delta {
                    max_channel_delta = delta;
                    measured_rgba = pixel;
                }
            }
        }
    }

    // Zero samples (e.g. a truncated frame buffer, or bands that fall entirely outside it)
    // must never read as a pass: max_channel_delta would still be at its initial 0 with no
    // pixel ever actually measured against the theme token.
    let outcome = if sample_count == 0 {
        CheckOutcome::Fail
    } else if max_channel_delta <= CHROME_TOLERANCE {
        CheckOutcome::Pass
    } else {
        CheckOutcome::Fail
    };

    Some(CheckResult {
        check_id: format!("{}::chrome_color", node.id),
        node_id: node.id.to_string(),
        kind: CheckKind::ChromeColor,
        requirement_id,
        outcome,
        payload: CheckPayload::ChromeColor {
            expected_token,
            expected_rgba,
            measured_rgba,
            max_channel_delta,
            sample_count,
        },
    })
}

/// The ink found within [`GOLDEN_SEARCH_MARGIN`] of the golden rectangle lies inside it
/// (`trustsc.local/ink-in-bounds` version 2, ADR-026). Outside the golden rectangle, pixels inside
/// the bounds of another node that is not a [`Panel`](CompiledNodeKind::Panel) are that node's own
/// content and are skipped, as in [`ink_containment_check`]: a spill into such a node is not seen.
pub(crate) fn golden_bounds_check(
    entry: &GoldenReferenceEntry,
    all_nodes: &[CompiledNode],
    frame: &FramePixels,
    expectations: &FrameExpectations,
    requirement_id: Option<String>,
) -> CheckResult {
    let fallback_background = expectations.background_rgba();
    let search_region = expand_and_clamp(entry.bounds, GOLDEN_SEARCH_MARGIN, frame.width, frame.height);

    let mut min_x = None;
    let mut min_y = None;
    let mut max_x = None;
    let mut max_y = None;

    for y in search_region.y..(search_region.y + search_region.height as i32) {
        for x in search_region.x..(search_region.x + search_region.width as i32) {
            if !point_in_rect(x, y, entry.bounds)
                && inside_other_content(x, y, entry.node_id, all_nodes)
            {
                continue;
            }
            let Some(pixel) = frame.pixel(x, y) else {
                continue;
            };
            let background = local_background_at(x, y, all_nodes, fallback_background);
            if !is_ink(pixel, background) {
                continue;
            }
            min_x = Some(min_x.map_or(x, |current: i32| current.min(x)));
            min_y = Some(min_y.map_or(y, |current: i32| current.min(y)));
            max_x = Some(max_x.map_or(x, |current: i32| current.max(x)));
            max_y = Some(max_y.map_or(y, |current: i32| current.max(y)));
        }
    }

    let measured_ink_bounds = match (min_x, min_y, max_x, max_y) {
        (Some(x0), Some(y0), Some(x1), Some(y1)) => Some(Rect {
            x: x0,
            y: y0,
            width: (x1 - x0 + 1) as u32,
            height: (y1 - y0 + 1) as u32,
        }),
        _ => None,
    };

    // No ink found is vacuously contained: an empty set is a subset of any rect. This can
    // legitimately happen for a golden reference whose fill color equals the background.
    let contained = match measured_ink_bounds {
        None => true,
        Some(ink_bounds) => rect_contains(entry.bounds, ink_bounds),
    };

    CheckResult {
        check_id: format!("{}::golden_bounds", entry.node_id),
        node_id: entry.node_id.to_string(),
        kind: CheckKind::GoldenBounds,
        requirement_id,
        outcome: if contained { CheckOutcome::Pass } else { CheckOutcome::Fail },
        payload: CheckPayload::GoldenBounds {
            expected_bounds: entry.bounds,
            measured_ink_bounds,
            contained,
        },
    }
}

/// The node holds as many ink pixels as its baked run paints
/// (`trustsc.local/glyph-area-coverage` version 3, ADR-026): at least the pixels the run covers
/// visibly, at least one, and at most the pixels it covers at all. The node's size does not enter
/// the band. Only the number is compared, never where the pixels are or what shape they form.
pub(crate) fn text_presence_check(
    node: &CompiledNode,
    all_nodes: &[CompiledNode],
    (visible, painted): (u32, u32),
    frame: &FramePixels,
    expectations: &FrameExpectations,
    requirement_id: Option<String>,
) -> CheckResult {
    let fallback_background = expectations.background_rgba();
    let bounds = node.bounds;

    let mut ink_pixels: u64 = 0;
    for y in bounds.y..(bounds.y + bounds.height as i32) {
        for x in bounds.x..(bounds.x + bounds.width as i32) {
            if let Some(pixel) = frame.pixel(x, y) {
                let background = local_background_at(x, y, all_nodes, fallback_background);
                if is_ink(pixel, background) {
                    ink_pixels += 1;
                }
            }
        }
    }

    // Compared as pixel counts; the payload reports the same three figures per area, rounded down.
    let area = u64::from(bounds.width) * u64::from(bounds.height);
    let ppm = |pixels: u64| match area {
        0 => 0,
        _ => (pixels.saturating_mul(1_000_000) / area).min(u64::from(u32::MAX)) as u32,
    };
    let min_ink = u64::from(visible.max(1));
    let max_ink = u64::from(painted);
    let outcome = if (min_ink..=max_ink).contains(&ink_pixels) {
        CheckOutcome::Pass
    } else {
        CheckOutcome::Fail
    };
    let (coverage_ppm, expected_min_ppm, expected_max_ppm) =
        (ppm(ink_pixels), ppm(min_ink), ppm(max_ink));

    CheckResult {
        check_id: format!("{}::text_presence", node.id),
        node_id: node.id.to_string(),
        kind: CheckKind::TextPresence,
        requirement_id,
        outcome,
        payload: CheckPayload::TextPresence {
            coverage_ppm,
            expected_min_ppm,
            expected_max_ppm,
        },
    }
}

/// Fewer drawn pixels than this are not legible text: about one stroke of a 16 px glyph.
const MIN_CONTRASTING_PIXELS: usize = 8;

/// For each group, the color covering the most of its pixels; ties go to the greatest byte value,
/// so the answer does not depend on iteration order.
fn most_frequent_colors(
    pixels: &[(Option<usize>, [u8; 4])],
) -> std::collections::BTreeMap<Option<usize>, [u8; 4]> {
    let mut counts = std::collections::BTreeMap::new();
    for entry in pixels {
        *counts.entry(*entry).or_insert(0u64) += 1;
    }
    let mut best = std::collections::BTreeMap::new();
    for ((group, color), count) in counts {
        let current = best.entry(group).or_insert((count, color));
        if count >= current.0 {
            *current = (count, color);
        }
    }
    best.into_iter().map(|(group, (_, color))| (group, color)).collect()
}

/// The contrast a text node's glyphs reach against their local background must meet
/// [`MIN_TEXT_CONTRAST_X100`]. Antialiased edge pixels fall short of the glyph color and glyph cores
/// reach it, so the measure is the ratio reached by the best tenth of the drawn pixels, and by no
/// fewer than [`MIN_CONTRASTING_PIXELS`]: it reports what was actually drawn, whatever the screen
/// declared, and stray bright pixels cannot vouch for faint text. It is a heuristic over pixels, not
/// glyph recognition: strays amounting to a tenth of what is drawn would still pass.
///
/// `None` for nodes that draw no text, and for a `TextInput` showing nothing. Any other text node
/// with no pixel standing out fails.
///
/// Backgrounds are measured, never derived from tokens: a pressed button, a focused field or a
/// wrongly filled panel is judged as displayed. Compiled geometry only says which pixels share a
/// background (those over the same topmost panel); the most frequent color of each such group is it.
/// A `TextInput` is empty only if every pixel equals its background, apart from the regions the
/// caller excludes ([`FrameExpectations::with_excluded_region`], for a caret): those are not text
/// and must not vouch for it, whatever their color.
pub(crate) fn text_contrast_check(
    node: &CompiledNode,
    all_nodes: &[CompiledNode],
    frame: &FramePixels,
    expectations: &FrameExpectations,
    requirement_id: Option<String>,
) -> Option<CheckResult> {
    let may_be_empty = match node.kind {
        CompiledNodeKind::TextInput(_) => true,
        CompiledNodeKind::Label(_)
        | CompiledNodeKind::Button(_)
        | CompiledNodeKind::CriticalButton(_)
        | CompiledNodeKind::Clock(_)
        | CompiledNodeKind::NumericDisplay(_)
        | CompiledNodeKind::StatusIndicator(_) => false,
        CompiledNodeKind::Panel(_)
        | CompiledNodeKind::Image(_)
        | CompiledNodeKind::VulkanViewport(_)
        | CompiledNodeKind::SignalTrace(_) => return None,
    };

    let bounds = node.bounds;
    let fallback = expectations.background_rgba();
    let excluded = expectations.excluded_region(node.id);
    // The topmost panel under a pixel: pixels sharing it share a background.
    let underlay = |x: i32, y: i32| {
        all_nodes.iter().rposition(|other| {
            matches!(other.kind, CompiledNodeKind::Panel(_)) && point_in_rect(x, y, other.bounds)
        })
    };
    let mut pixels = Vec::new();
    for y in bounds.y..(bounds.y + bounds.height as i32) {
        for x in bounds.x..(bounds.x + bounds.width as i32) {
            if excluded.is_some_and(|region| point_in_rect(x, y, region)) {
                continue;
            }
            if let Some(pixel) = frame.pixel(x, y) {
                pixels.push((underlay(x, y), pixel));
            }
        }
    }
    if pixels.is_empty() {
        // Entirely outside the frame: nothing was drawn where this text belongs.
        return Some(text_contrast_result(node, requirement_id, 100, fallback, fallback));
    }
    let backgrounds = most_frequent_colors(&pixels);

    // (ratio, pixel, background) of every drawn pixel, however faint: ranking only those past the
    // ink threshold would leave a few bright strays as the whole sample of otherwise faint text.
    let mut ink: Vec<(u32, [u8; 4], [u8; 4])> = Vec::new();
    for (group, pixel) in pixels {
        let background = backgrounds[&group];
        if pixel != background {
            ink.push((contrast_ratio_x100(pixel, background), pixel, background));
        }
    }
    if may_be_empty && ink.is_empty() {
        return None;
    }

    ink.sort_unstable_by(|left, right| right.cmp(left));
    let rank = (ink.len() / 10).max(MIN_CONTRASTING_PIXELS);
    let (ratio_x100, foreground_rgba, background_rgba) = ink
        .get(rank - 1)
        .copied()
        .unwrap_or((100, fallback, fallback));

    Some(text_contrast_result(
        node,
        requirement_id,
        ratio_x100,
        foreground_rgba,
        background_rgba,
    ))
}

fn text_contrast_result(
    node: &CompiledNode,
    requirement_id: Option<String>,
    ratio_x100: u32,
    foreground_rgba: [u8; 4],
    background_rgba: [u8; 4],
) -> CheckResult {
    CheckResult {
        check_id: format!("{}::text_contrast", node.id),
        node_id: node.id.to_string(),
        kind: CheckKind::TextContrast,
        requirement_id,
        outcome: if ratio_x100 >= MIN_TEXT_CONTRAST_X100 {
            CheckOutcome::Pass
        } else {
            CheckOutcome::Fail
        },
        payload: CheckPayload::TextContrast {
            background_rgba,
            foreground_rgba,
            ratio_x100,
            minimum_x100: MIN_TEXT_CONTRAST_X100,
        },
    }
}

/// Whether a node other than `node_id`, and not a [`Panel`](CompiledNodeKind::Panel), holds the
/// point.
fn inside_other_content(x: i32, y: i32, node_id: &str, all_nodes: &[CompiledNode]) -> bool {
    all_nodes.iter().any(|other| {
        other.id != node_id
            && !matches!(other.kind, CompiledNodeKind::Panel(_))
            && point_in_rect(x, y, other.bounds)
    })
}

/// Zero ink pixels outside `node`'s own bounds within [`CONTAINMENT_MARGIN`]
/// (`trustsc.local/ink-containment` version 2, ADR-026). Pixels inside the bounds of another node
/// that is not a [`Panel`](CompiledNodeKind::Panel) are that node's own content and are skipped.
/// Every other pixel, one on a panel included, is compared with the fill of the last panel holding
/// it, else the clear colour, so that content spilling onto a surrounding panel is counted.
pub(crate) fn ink_containment_check(
    node: &CompiledNode,
    all_nodes: &[CompiledNode],
    frame: &FramePixels,
    expectations: &FrameExpectations,
    requirement_id: Option<String>,
) -> CheckResult {
    let clear = expectations.background_rgba();
    let region = expand_and_clamp(node.bounds, CONTAINMENT_MARGIN, frame.width, frame.height);

    let mut outside_ink_pixels: u32 = 0;
    for y in region.y..(region.y + region.height as i32) {
        for x in region.x..(region.x + region.width as i32) {
            if point_in_rect(x, y, node.bounds) {
                continue;
            }
            let Some(pixel) = frame.pixel(x, y) else {
                continue;
            };
            if !inside_other_content(x, y, node.id, all_nodes) && is_ink(pixel, local_background_at(x, y, all_nodes, clear)) {
                outside_ink_pixels += 1;
            }
        }
    }

    CheckResult {
        check_id: format!("{}::ink_containment", node.id),
        node_id: node.id.to_string(),
        kind: CheckKind::InkContainment,
        requirement_id,
        outcome: if outside_ink_pixels == 0 {
            CheckOutcome::Pass
        } else {
            CheckOutcome::Fail
        },
        payload: CheckPayload::InkContainment { outside_ink_pixels },
    }
}

pub(crate) fn color_hash_check(
    entry: &GoldenReferenceEntry,
    frame: FramePixels,
    expectations: &FrameExpectations,
    requirement_id: Option<String>,
) -> CheckResult {
    let measured_hex = color_hash(frame, entry.bounds);
    let expected_hex = expectations.color_hash_baseline(entry.node_id).map(str::to_string);

    let outcome = match &expected_hex {
        None => CheckOutcome::NoBaseline,
        Some(expected) if *expected == measured_hex => CheckOutcome::Pass,
        Some(_) => CheckOutcome::Fail,
    };

    CheckResult {
        check_id: format!("{}::color_hash", entry.node_id),
        node_id: entry.node_id.to_string(),
        kind: CheckKind::ColorHash,
        requirement_id,
        outcome,
        payload: CheckPayload::ColorHash {
            expected_hex,
            measured_hex,
        },
    }
}

pub(crate) fn declares_cv_check(entry: &GoldenReferenceEntry, kind: CvCheckKind) -> bool {
    entry.cv_checks.contains(&kind)
}
