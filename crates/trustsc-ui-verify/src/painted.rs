//! The three ground-based checks: `ExtentEquality`, `TintComposition` and `RegionPainted`. Their
//! identities, exact arithmetic and the node kinds they apply to are recorded in ADR-026.
//!
//! A pixel is *painted* when it differs, in any channel, from the ground the caller supplies for the
//! node. The ground is never read from the frame and never the tint.

use trustsc_ui::{
    CompiledNode, CompiledNodeKind, CompiledScreenPackage, CvCheckKind, GoldenReferenceEntry, Rect,
    resolve_color_token,
};

use crate::arithmetic::could_be_blend;
use crate::checks::theme_bytes;
use crate::{CheckKind, CheckOutcome, CheckPayload, CheckResult, FramePixels, PixelSample};

/// Why a ground-based check failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Finding {
    /// The frame does not hold the whole rectangle.
    RegionOutsideFrame,
    /// No pixel of the rectangle differs from the ground.
    NothingPainted,
    /// The painted extent is not the rectangle.
    BoundsDiffer,
    /// The golden reference names no colour token that resolves.
    NoTintToCompare,
    /// A painted pixel is no blend of the ground and the tint.
    ForeignColour,
    /// No painted pixel is exactly the tint.
    TintAbsent,
}

impl Finding {
    pub fn as_str(&self) -> &'static str {
        match self {
            Finding::RegionOutsideFrame => "region_outside_frame",
            Finding::NothingPainted => "nothing_painted",
            Finding::BoundsDiffer => "bounds_differ",
            Finding::NoTintToCompare => "no_tint_to_compare",
            Finding::ForeignColour => "foreign_colour",
            Finding::TintAbsent => "tint_absent",
        }
    }
}

/// The one colour lying under a node, as the compiled screen states it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Ground {
    /// Nothing is under the node.
    Clear,
    /// The panel under the whole node, with its colour token.
    Panel { id: &'static str, color_token: &'static str },
}

/// The ground of `node`, or `None` when it has no uniform one (ADR-029 §8): every earlier node
/// overlapping it must be a `Panel`, the last of them holding the whole rectangle, and no later
/// node may overlap it, since the pixels measured would then be the cover's. A node that is not in
/// `nodes` is taken to come after all of them.
///
/// A check that assumes a uniform ground proves nothing about a node without one.
pub fn uniform_ground(nodes: &[CompiledNode], node: &CompiledNode) -> Option<Ground> {
    let edges = |rect: Rect| {
        let (x, y) = (i64::from(rect.x), i64::from(rect.y));
        (x, y, x + i64::from(rect.width), y + i64::from(rect.height))
    };
    let (x0, y0, x1, y1) = edges(node.bounds);
    let overlaps = |other: &CompiledNode| {
        let (ox0, oy0, ox1, oy1) = edges(other.bounds);
        x0 < ox1 && ox0 < x1 && y0 < oy1 && oy0 < y1
    };
    let at = nodes.iter().position(|other| other.id == node.id).unwrap_or(nodes.len());
    if nodes.iter().skip(at + 1).any(overlaps) {
        return None;
    }
    let mut last = None;
    for other in nodes[..at].iter().filter(|other| overlaps(other)) {
        let CompiledNodeKind::Panel(spec) = other.kind else {
            return None;
        };
        last = Some((other, spec.color_token));
    }
    let Some((panel, color_token)) = last else {
        return Some(Ground::Clear);
    };
    let (px0, py0, px1, py1) = edges(panel.bounds);
    (x0 >= px0 && y0 >= py0 && x1 <= px1 && y1 <= py1)
        .then_some(Ground::Panel { id: panel.id, color_token })
}

/// Whether any ground-based check can apply to `node`, so that its ground has to be resolved.
/// `driven_captures` says whether the run has captures in which scenarios drive content.
pub fn needs_ground(screen: &CompiledScreenPackage, node: &CompiledNode, driven_captures: bool) -> bool {
    let asks = |check: CvCheckKind| {
        screen
            .golden_references
            .iter()
            .any(|entry| entry.node_id == node.id && entry.cv_checks.contains(&check))
    };
    uniform_ground(screen.nodes, node).is_some()
        && ((driven_captures && scene_driven(&node.kind))
            || (asks(CvCheckKind::Bounds) && extent_equality_applies(&node.kind))
            || (asks(CvCheckKind::ColorHash) && tint_composites(&node.kind).is_some()))
}

/// Whether `ExtentEquality` applies: the kinds whose static content fills their rectangle.
pub(crate) fn extent_equality_applies(kind: &CompiledNodeKind) -> bool {
    match kind {
        CompiledNodeKind::Button(_) | CompiledNodeKind::CriticalButton(_) | CompiledNodeKind::Image(_) => true,
        CompiledNodeKind::Label(_)
        | CompiledNodeKind::Panel(_)
        | CompiledNodeKind::Clock(_)
        | CompiledNodeKind::NumericDisplay(_)
        | CompiledNodeKind::StatusIndicator(_)
        | CompiledNodeKind::TextInput(_)
        | CompiledNodeKind::SignalTrace(_)
        | CompiledNodeKind::VulkanViewport(_) => false,
    }
}

/// The number of composites `TintComposition` allows for, or `None` where it does not apply.
pub(crate) fn tint_composites(kind: &CompiledNodeKind) -> Option<u8> {
    match kind {
        // Glyphs blended once over a solid ground.
        CompiledNodeKind::Label(_) => Some(1),
        CompiledNodeKind::Button(_)
        | CompiledNodeKind::CriticalButton(_)
        | CompiledNodeKind::Image(_)
        | CompiledNodeKind::Panel(_)
        | CompiledNodeKind::Clock(_)
        | CompiledNodeKind::NumericDisplay(_)
        | CompiledNodeKind::StatusIndicator(_)
        | CompiledNodeKind::TextInput(_)
        | CompiledNodeKind::SignalTrace(_)
        | CompiledNodeKind::VulkanViewport(_) => None,
    }
}

/// Whether a scenario drives the content of a node of this kind in its captures: the kinds that
/// draw a data binding (or the scenario clock). A scenario does not say which sources the
/// application's replayed logic feeds, so every such node counts. In a scenario capture these nodes
/// get `RegionPainted` instead of the exact tint and digest checks.
pub fn scene_driven(kind: &CompiledNodeKind) -> bool {
    matches!(
        kind,
        CompiledNodeKind::SignalTrace(_)
            | CompiledNodeKind::VulkanViewport(_)
            | CompiledNodeKind::NumericDisplay(_)
            | CompiledNodeKind::Clock(_)
            | CompiledNodeKind::TextInput(_)
            | CompiledNodeKind::StatusIndicator(_)
    )
}

/// Every pixel of `rect` in row-major order, or `None` unless the frame holds all of them. The
/// pixels are read as they are consumed, so a large rectangle costs no memory.
fn region<'a>(frame: &'a FramePixels, rect: Rect) -> Option<impl Iterator<Item = PixelSample> + 'a> {
    let right = i64::from(rect.x) + i64::from(rect.width);
    let bottom = i64::from(rect.y) + i64::from(rect.height);
    if rect.x < 0 || rect.y < 0 || right > i64::from(frame.width) || bottom > i64::from(frame.height) {
        return None;
    }
    let (right, bottom) = (right as i32, bottom as i32);
    // The last pixel is the furthest into the buffer: holding it means holding all of them.
    if rect.width > 0 && rect.height > 0 {
        frame.pixel(right - 1, bottom - 1)?;
    }
    Some((rect.y..bottom).flat_map(move |y| {
        (rect.x..right).filter_map(move |x| frame.pixel(x, y).map(|rgba| PixelSample { x, y, rgba }))
    }))
}

fn extent(samples: impl Iterator<Item = PixelSample>, ground: [u8; 4]) -> Option<Rect> {
    let mut edges: Option<(i32, i32, i32, i32)> = None;
    for sample in samples.filter(|sample| sample.rgba != ground) {
        let (x0, y0, x1, y1) = edges.unwrap_or((sample.x, sample.y, sample.x, sample.y));
        edges = Some((x0.min(sample.x), y0.min(sample.y), x1.max(sample.x), y1.max(sample.y)));
    }
    edges.map(|(x0, y0, x1, y1)| Rect {
        x: x0,
        y: y0,
        width: (x1 - x0 + 1) as u32,
        height: (y1 - y0 + 1) as u32,
    })
}

fn result(
    node_id: &str,
    kind: CheckKind,
    requirement_id: Option<String>,
    finding: Option<Finding>,
    payload: CheckPayload,
) -> CheckResult {
    CheckResult {
        check_id: format!("{node_id}::{}", kind.as_str()),
        node_id: node_id.to_string(),
        kind,
        requirement_id,
        outcome: if finding.is_none() { CheckOutcome::Pass } else { CheckOutcome::Fail },
        payload,
    }
}

pub(crate) fn extent_equality_check(
    entry: &GoldenReferenceEntry,
    frame: &FramePixels,
    ground: [u8; 4],
    requirement_id: Option<String>,
) -> CheckResult {
    let samples = region(frame, entry.bounds);
    let inside = samples.is_some();
    let measured = samples.and_then(|samples| extent(samples, ground));
    let finding = match (inside, measured) {
        (false, _) => Some(Finding::RegionOutsideFrame),
        (_, None) => Some(Finding::NothingPainted),
        (_, Some(found)) if found != entry.bounds => Some(Finding::BoundsDiffer),
        _ => None,
    };
    result(
        entry.node_id,
        CheckKind::ExtentEquality,
        requirement_id,
        finding,
        CheckPayload::ExtentEquality {
            ground_rgba: ground,
            expected_bounds: entry.bounds,
            measured_ink_bounds: measured,
            finding,
        },
    )
}

pub(crate) fn tint_composition_check(
    entry: &GoldenReferenceEntry,
    frame: &FramePixels,
    ground: [u8; 4],
    composites: u8,
    requirement_id: Option<String>,
) -> CheckResult {
    let tint = entry.color_token.and_then(resolve_color_token).map(theme_bytes);
    let mut foreign = None;
    let finding = match (tint, region(frame, entry.bounds)) {
        (None, _) => Some(Finding::NoTintToCompare),
        (_, None) => Some(Finding::RegionOutsideFrame),
        (Some(tint), Some(samples)) => {
            let mut painted = samples.filter(|sample| sample.rgba != ground).peekable();
            if painted.peek().is_none() {
                Some(Finding::NothingPainted)
            } else {
                let mut carries_tint = false;
                for sample in painted {
                    if !could_be_blend(sample.rgba, ground, tint, composites) {
                        foreign = Some(sample);
                        break;
                    }
                    carries_tint |= sample.rgba == tint;
                }
                if foreign.is_some() {
                    Some(Finding::ForeignColour)
                } else if carries_tint {
                    None
                } else {
                    Some(Finding::TintAbsent)
                }
            }
        }
    };
    result(
        entry.node_id,
        CheckKind::TintComposition,
        requirement_id,
        finding,
        CheckPayload::TintComposition {
            ground_rgba: ground,
            tint_rgba: tint,
            composites,
            foreign_pixel: foreign,
            finding,
        },
    )
}

pub(crate) fn region_painted_check(
    node: &CompiledNode,
    frame: &FramePixels,
    ground: [u8; 4],
    requirement_id: Option<String>,
) -> CheckResult {
    let samples = region(frame, node.bounds);
    let inside = samples.is_some();
    let first = samples.and_then(|mut samples| samples.find(|sample| sample.rgba != ground));
    let finding = match (inside, first) {
        (false, _) => Some(Finding::RegionOutsideFrame),
        (_, None) => Some(Finding::NothingPainted),
        _ => None,
    };
    result(
        node.id,
        CheckKind::RegionPainted,
        requirement_id,
        finding,
        CheckPayload::RegionPainted {
            ground_rgba: ground,
            bounds: node.bounds,
            first_painted: first,
            finding,
        },
    )
}

#[cfg(test)]
mod tests;
