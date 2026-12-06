//! The operator input path (ADR-015, ADR-027): platform [`InputEvent`]s enter a bounded
//! [`InputQueue`]; once per update [`InputResolver`] turns them into [`WidgetEvent`]s through
//! [`resolve_press`], [`PressLatch`] and the single focus slot.
//!
//! Outbound, [`FrameEvents`] is the bounded event plane, the mirror image of
//! [`crate::realtime::FrameInputs`]. Where `FrameInputs` carries application data one way *into*
//! the frame, [`FrameEvents`] carries operator interaction one way *out* of it — by data, not by
//! callback. The resolver fills the queue from hit-tested platform events; the application drains
//! it exactly once per frame and applies what it drained to its own state (for text entry,
//! typically through [`TextInputModel`]), then echoes the result back through
//! `FrameInputs::set_text`. The renderer stores nothing.
//!
//! Everything is sized at construction: the queue never reallocates, and on overflow the newest
//! event is dropped and counted — a visible, auditable fact, never a silent one.

use trustsc_core::{TrustScResult, ValidationError};
use trustsc_text_schema::TextPackage;
use trustsc_ui::{CompiledNode, CompiledNodeKind, CompiledScreenPackage, Rect, SystemEvent};

/// Default [`FrameEvents`] capacity: comfortably above what one frame of human interaction can
/// produce, small enough that the queue stays cache-resident.
pub const DEFAULT_FRAME_EVENT_CAPACITY: usize = 64;

/// The largest term, each way, of a physical-to-authored ratio (ADR-027 §3).
pub const MAX_COORDINATE_SCALE: u32 = 4096;

/// Why a physical coordinate has no authored position. Both are refusals: nothing is clamped,
/// wrapped or approximated.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CoordinateError {
    /// A ratio term outside `1..=MAX_COORDINATE_SCALE`, an empty extent, or a ratio that differs
    /// between the axes.
    MalformedScale,
    /// The authored coordinate does not fit in `i32`.
    CoordinateOutOfRange,
}

impl core::fmt::Display for CoordinateError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::MalformedScale => "malformed coordinate scale",
            Self::CoordinateOutOfRange => "coordinate out of range",
        })
    }
}

impl std::error::Error for CoordinateError {}

fn check_scale(term: u32) -> Result<i64, CoordinateError> {
    if (1..=MAX_COORDINATE_SCALE).contains(&term) {
        Ok(i64::from(term))
    } else {
        Err(CoordinateError::MalformedScale)
    }
}

/// `floor((physical - origin) * numerator / denominator)`, rounding toward negative infinity.
/// `denominator` is positive.
fn normalize_axis(
    physical: i64,
    origin: i32,
    numerator: i64,
    denominator: i64,
) -> Result<i32, CoordinateError> {
    // An intermediate that leaves `i64` is far beyond `i32` after division by at most 4096.
    let scaled = physical
        .checked_sub(i64::from(origin))
        .and_then(|offset| offset.checked_mul(numerator))
        .ok_or(CoordinateError::CoordinateOutOfRange)?;
    let quotient = scaled / denominator;
    // Integer division truncates toward zero: step down once for an inexact negative value.
    let floored = if scaled % denominator != 0 && scaled < 0 {
        quotient - 1
    } else {
        quotient
    };
    i32::try_from(floored).map_err(|_| CoordinateError::CoordinateOutOfRange)
}

/// Maps a physical pixel to authored coordinates, once (ADR-027 §3).
///
/// `numerator / denominator` is authored pixels per physical pixel; `origin` is the physical
/// pixel of the authored origin and is subtracted **before** scaling.
pub fn normalize_surface_point(
    phys_x: i64,
    phys_y: i64,
    numerator: u32,
    denominator: u32,
    origin_x: i32,
    origin_y: i32,
) -> Result<(i32, i32), CoordinateError> {
    let numerator = check_scale(numerator)?;
    let denominator = check_scale(denominator)?;
    Ok((
        normalize_axis(phys_x, origin_x, numerator, denominator)?,
        normalize_axis(phys_y, origin_y, numerator, denominator)?,
    ))
}

/// The physical-to-authored transform for one surface geometry: one ratio for both axes. An
/// adapter rebuilds it whenever the framebuffer size or scale factor changes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SurfaceMapping {
    numerator: u32,
    denominator: u32,
    origin_x: i32,
    origin_y: i32,
}

impl SurfaceMapping {
    /// The mapping for an authored surface drawn over the whole framebuffer. The ratio
    /// `authored / framebuffer` of the width is reduced by its greatest common divisor, and the
    /// height must carry the identical ratio.
    pub fn create(framebuffer: (u32, u32), authored: (u32, u32)) -> Result<Self, CoordinateError> {
        if framebuffer.0 == 0 || framebuffer.1 == 0 || authored.0 == 0 || authored.1 == 0 {
            return Err(CoordinateError::MalformedScale);
        }
        let (mut a, mut b) = (authored.0, framebuffer.0);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let numerator = authored.0 / a;
        let denominator = framebuffer.0 / a;
        check_scale(numerator)?;
        check_scale(denominator)?;
        if u64::from(authored.1) * u64::from(denominator)
            != u64::from(framebuffer.1) * u64::from(numerator)
        {
            return Err(CoordinateError::MalformedScale);
        }
        Ok(Self {
            numerator,
            denominator,
            origin_x: 0,
            origin_y: 0,
        })
    }

    /// The same ratio with the authored origin at the given physical pixel.
    pub fn with_origin(self, origin_x: i32, origin_y: i32) -> Self {
        Self {
            origin_x,
            origin_y,
            ..self
        }
    }

    /// Maps one physical pixel; see [`normalize_surface_point`].
    pub fn normalize(&self, phys_x: i64, phys_y: i64) -> Result<(i32, i32), CoordinateError> {
        normalize_surface_point(
            phys_x,
            phys_y,
            self.numerator,
            self.denominator,
            self.origin_x,
            self.origin_y,
        )
    }
}

/// One critical activation, handed to the application to execute (ADR-027 §8).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ActionTrace<'a> {
    pub node_id: &'a str,
    /// The control's requirement; never empty, since an untraced critical control is refused.
    pub requirement: &'a str,
    pub event: SystemEvent,
    /// Position among the critical activations of this run: starts at 1, increases by one and
    /// stops at `u64::MAX`.
    pub sequence: u64,
}

/// What the application's input closure asks of the loop that runs it (ADR-027 §8).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[must_use]
pub enum AppDirective {
    Continue,
    /// Finish the current update, then stop the loop. This stops the presentation loop only; what
    /// a halt means for the device is the integrator's.
    RequestStop,
}

/// The node ids of the screen's `CriticalButton`s declaring `TriggerHalt`. A host that cannot
/// deliver their activations to the application must refuse the screen.
pub fn trigger_halt_nodes(screen: &CompiledScreenPackage) -> impl Iterator<Item = &str> {
    screen.nodes.iter().filter_map(|node| match node.kind {
        CompiledNodeKind::CriticalButton(spec) if spec.on_press == SystemEvent::TriggerHalt => {
            Some(node.id)
        }
        _ => None,
    })
}

/// One operator interaction, delivered to the application by `source` key (the same keying
/// discipline as `FrameInputs`). `CaretMoved` carries the *target* caret position; consumers
/// clamp it to their buffer length, so `Home`/`End` need no dedicated variants (position `0` /
/// `u16::MAX`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WidgetEvent {
    /// A `Button` was pressed and released inside its bounds.
    ButtonPressed { source: &'static str },
    /// A `CriticalButton` was pressed and released (ADR-027 §8). `NoOp` and `TriggerHalt` both
    /// arrive here; the toolkit executes neither.
    CriticalAction(ActionTrace<'static>),
    /// A printable character was typed into the focused `TextInput`.
    CharTyped {
        source: &'static str,
        character: char,
    },
    /// Backspace in the focused `TextInput`: remove the character before the caret.
    Backspace { source: &'static str },
    /// Delete in the focused `TextInput`: remove the character at the caret.
    Delete { source: &'static str },
    /// The caret of the focused `TextInput` should move to `position` (clamped by the consumer).
    CaretMoved { source: &'static str, position: u16 },
    /// Entry in the focused `TextInput` was committed (Enter).
    TextCommitted { source: &'static str },
    /// Focus moved to `source`, or cleared (`None`).
    FocusChanged { source: Option<&'static str> },
}

/// A pointer transition or motion (ADR-027 §1).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PointerKind {
    Down,
    Up,
    Move,
    /// The gesture is void: the cursor left the surface or its position cannot be known.
    Cancel,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyKind {
    Down,
    Up,
}

/// The closed set of keys the toolkit gives a meaning to.
///
/// `Commit` (Enter) is also the one activation key of buttons. Only its [`KeyKind::Up`] has an
/// effect among releases, so an adapter queues both transitions of it, marking each auto-repeat
/// and each transition made with a modifier held (see [`InputEvent::Key`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyCode {
    CaretLeft,
    CaretRight,
    CaretHome,
    CaretEnd,
    DeleteBack,
    DeleteForward,
    FocusNext,
    FocusPrev,
    Commit,
    Cancel,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FocusKind {
    Enter,
    Leave,
}

/// One platform event, as an adapter queues it. Coordinates are authored pixels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputEvent {
    /// `x` and `y` carry no meaning for [`PointerKind::Cancel`].
    Pointer { kind: PointerKind, x: i32, y: i32 },
    /// `repeat` marks a `Down` the platform generated because the key is held; `modified` that
    /// Shift, Control, Alt or Super was held at this transition. Both matter to `Commit` only
    /// (MEDUI-PROFILE-KEYBOARD K02/K03): navigation and deletion repeat by design.
    Key {
        kind: KeyKind,
        code: KeyCode,
        repeat: bool,
        modified: bool,
    },
    /// One Unicode scalar the platform has already composed.
    Text(char),
    /// Focus of one node, or of the whole surface when `node` is `None`.
    Focus {
        kind: FocusKind,
        node: Option<&'static str>,
    },
}

/// The bounded platform event queue (ADR-027 §2), allocated once. A push into a full queue drops
/// the newest event, counts it (saturating) and marks the batch as overflowed. A pointer `Move`
/// following a queued `Move` replaces it. A dropped surface focus `Leave` is still remembered and
/// applied after the accepted events: a field must not stay focused behind the operator's back.
#[derive(Debug)]
pub struct InputQueue {
    events: Vec<InputEvent>,
    capacity: usize,
    dropped: u32,
    overflowed: bool,
    surface_left: bool,
}

/// By hand: a derived clone would drop the reserved capacity and allocate on a later push.
impl Clone for InputQueue {
    fn clone(&self) -> Self {
        let mut events = Vec::with_capacity(self.capacity);
        events.extend_from_slice(&self.events);
        Self { events, ..*self }
    }
}

impl InputQueue {
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_FRAME_EVENT_CAPACITY)
    }

    /// A capacity of zero is raised to one, as for [`FrameEvents`].
    pub fn with_capacity(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            events: Vec::with_capacity(capacity),
            capacity,
            dropped: 0,
            overflowed: false,
            surface_left: false,
        }
    }

    /// A queue that has already counted `dropped` drops, to test the counter's saturation.
    #[cfg(feature = "test-support")]
    pub fn with_dropped_events(capacity: usize, dropped: u32) -> Self {
        Self {
            dropped,
            ..Self::with_capacity(capacity)
        }
    }

    /// Queues `event`; `false` means it was dropped.
    pub fn push(&mut self, event: InputEvent) -> bool {
        let is_move = |event: &InputEvent| {
            matches!(
                event,
                InputEvent::Pointer {
                    kind: PointerKind::Move,
                    ..
                }
            )
        };
        if is_move(&event) {
            if let Some(last) = self.events.last_mut() {
                if is_move(last) {
                    *last = event;
                    return true;
                }
            }
        }
        if self.events.len() == self.capacity {
            self.dropped = self.dropped.saturating_add(1);
            self.overflowed = true;
            self.surface_left |= matches!(
                event,
                InputEvent::Focus {
                    kind: FocusKind::Leave,
                    node: None
                }
            );
            return false;
        }
        self.events.push(event);
        true
    }

    /// The batch not yet resolved, in arrival order.
    pub fn events(&self) -> &[InputEvent] {
        &self.events
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Whether the batch not yet resolved has lost an event.
    pub fn overflowed(&self) -> bool {
        self.overflowed
    }

    /// Total events dropped since construction (saturating).
    pub fn dropped_events(&self) -> u32 {
        self.dropped
    }
}

impl Default for InputQueue {
    fn default() -> Self {
        Self::new()
    }
}

/// Half-open containment in authored pixels, computed with 64-bit sums (ADR-027 §4).
pub fn rect_contains_point(bounds: &Rect, (x, y): (i32, i32)) -> bool {
    let (x, y) = (i64::from(x), i64::from(y));
    let (left, top) = (i64::from(bounds.x), i64::from(bounds.y));
    x >= left
        && y >= top
        && x < left + i64::from(bounds.width)
        && y < top + i64::from(bounds.height)
}

/// The control a point resolves to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PressTarget<'a> {
    Button {
        node_id: &'a str,
        source: &'a str,
        requirement: Option<&'a str>,
    },
    Critical {
        node_id: &'a str,
        requirement: &'a str,
        event: SystemEvent,
    },
    TextInput {
        node_id: &'a str,
    },
}

/// Why a control that covers the point is refused. A refusal is not "no target": the caller arms
/// nothing and reports it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PressError {
    /// An event outside the closed [`SystemEvent`] set. Every value of today's enum is inside it,
    /// so this is not produced.
    UnimplementedEvent,
    /// A `CriticalButton` with an empty requirement.
    UntracedCriticalControl,
}

impl core::fmt::Display for PressError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::UnimplementedEvent => "critical control with an unimplemented event",
            Self::UntracedCriticalControl => "critical control without a requirement",
        })
    }
}

impl std::error::Error for PressError {}

/// Resolves an authored point to a control (ADR-027 §4).
///
/// Nodes are searched from the last declared to the first, and the first one covering the point
/// wins whatever its kind: a label, image, panel, trace or viewport blocks the press.
///
/// Node order is **not** by itself the pass order: the Vulkan renderer draws by pass (panels,
/// viewports, images, traces, control faces, text). Where nodes overlap, paint follows node order
/// through [`crate::paint_layers`], which repeats the passes per layer, so that the node hit is the
/// one painted on top (ADR-029 §7). The MedUI compiler lists only the backgrounds of top-level rows
/// ahead of every other node and refuses the overlaps ADR-029 §7 does not allow. A renderer of a
/// hand-built screen has to apply the same layers.
pub fn resolve_press<'a>(
    screen: &'a CompiledScreenPackage,
    x: i32,
    y: i32,
) -> Result<Option<PressTarget<'a>>, PressError> {
    let Some(node) = screen
        .nodes
        .iter()
        .rev()
        .find(|node| rect_contains_point(&node.bounds, (x, y)))
    else {
        return Ok(None);
    };
    Ok(match node.kind {
        CompiledNodeKind::Button(spec) => Some(PressTarget::Button {
            node_id: node.id,
            source: spec.source,
            requirement: spec.requirement_id,
        }),
        CompiledNodeKind::CriticalButton(spec) => {
            if spec.requirement_id.is_empty() {
                return Err(PressError::UntracedCriticalControl);
            }
            match spec.on_press {
                SystemEvent::NoOp | SystemEvent::TriggerHalt => Some(PressTarget::Critical {
                    node_id: node.id,
                    requirement: spec.requirement_id,
                    event: spec.on_press,
                }),
            }
        }
        CompiledNodeKind::TextInput(_) => Some(PressTarget::TextInput { node_id: node.id }),
        _ => None,
    })
}

/// The one-slot press state machine (ADR-027 §5). Node ids are unique in a compiled screen.
#[derive(Clone, Copy, Debug, Default)]
pub struct PressLatch<'a> {
    armed: Option<&'a str>,
}

impl<'a> PressLatch<'a> {
    pub fn new() -> Self {
        Self { armed: None }
    }

    /// Arms `node_id`, replacing any earlier arm. An empty id arms nothing.
    pub fn arm(&mut self, node_id: &'a str) {
        self.armed = (!node_id.is_empty()).then_some(node_id);
    }

    pub fn cancel(&mut self) {
        self.armed = None;
    }

    pub fn armed(&self) -> Option<&'a str> {
        self.armed
    }

    /// A release on `node_id` (empty for no control). `true` only when that id is armed. The
    /// latch is disarmed either way.
    #[must_use]
    pub fn release(&mut self, node_id: &str) -> bool {
        self.armed.take() == Some(node_id)
    }
}

/// What the resolver needs to know about the application's text fields.
pub trait TextFields {
    /// Character count of the content last echoed for `source`.
    fn content_len(&self, source: &str) -> u16;
    /// Whether the text input `node_id` can take `character`, length aside: both of its
    /// [`FieldBounds`] admit it.
    fn accepts(&self, node_id: &str, character: char) -> bool;
}

/// One result of resolving a batch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Resolution {
    Widget(WidgetEvent),
    /// A press or release fell on a refused control: report it and keep running.
    Refused { x: i32, y: i32, error: PressError },
}

#[derive(Clone, Copy, Debug)]
struct FocusedInput {
    node_id: &'static str,
    source: &'static str,
    max_length: u16,
}

fn text_inputs(
    screen: &'static CompiledScreenPackage,
) -> impl DoubleEndedIterator<Item = FocusedInput> {
    screen.nodes.iter().filter_map(|node| match node.kind {
        CompiledNodeKind::TextInput(spec) => Some(FocusedInput {
            node_id: node.id,
            source: spec.source,
            max_length: spec.max_length,
        }),
        _ => None,
    })
}

/// One entry of the focus order.
#[derive(Clone, Copy, Debug)]
struct Control {
    node_id: &'static str,
    /// A point at which a pointer press resolves to this control.
    point: (i32, i32),
}

/// The first point of `nodes[index]`, by row then column, that no later node covers: where a
/// pointer press resolves to it (ADR-027 §4). `None` when the pointer cannot reach it at all.
fn reachable_point(nodes: &[CompiledNode], index: usize) -> Option<(i32, i32)> {
    let bounds = &nodes[index].bounds;
    let later = &nodes[index + 1..];
    // The uncovered part, if any, has a top-left corner on the node's own left or top edge or on
    // the right or bottom edge of a later node.
    let columns = || {
        std::iter::once(i64::from(bounds.x)).chain(
            later
                .iter()
                .map(|node| i64::from(node.bounds.x) + i64::from(node.bounds.width)),
        )
    };
    let rows = std::iter::once(i64::from(bounds.y)).chain(
        later
            .iter()
            .map(|node| i64::from(node.bounds.y) + i64::from(node.bounds.height)),
    );
    for y in rows {
        for x in columns() {
            let (Ok(x), Ok(y)) = (i32::try_from(x), i32::try_from(y)) else {
                continue;
            };
            if rect_contains_point(bounds, (x, y))
                && !later
                    .iter()
                    .any(|node| rect_contains_point(&node.bounds, (x, y)))
            {
                return Some((x, y));
            }
        }
    }
    None
}

/// The focus order of `screen`: every `Button`, `CriticalButton` and `TextInput` the pointer can
/// reach, in compiled node order.
fn focus_order_of(screen: &'static CompiledScreenPackage) -> Vec<Control> {
    screen
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| {
            matches!(
                node.kind,
                CompiledNodeKind::Button(_)
                    | CompiledNodeKind::CriticalButton(_)
                    | CompiledNodeKind::TextInput(_)
            )
        })
        .filter_map(|(index, node)| {
            reachable_point(screen.nodes, index).map(|point| Control {
                node_id: node.id,
                point,
            })
        })
        .collect()
}

/// The activation a release at `(x, y)` would deliver, with the id of the control there.
fn activation_at(
    screen: &'static CompiledScreenPackage,
    (x, y): (i32, i32),
    critical_sequence: u64,
    emit: &mut impl FnMut(Resolution),
) -> (&'static str, Option<WidgetEvent>) {
    match resolve_press(screen, x, y) {
        Ok(Some(PressTarget::Button {
            node_id, source, ..
        })) => (node_id, Some(WidgetEvent::ButtonPressed { source })),
        Ok(Some(PressTarget::Critical {
            node_id,
            requirement,
            event,
        })) => (
            node_id,
            Some(WidgetEvent::CriticalAction(ActionTrace {
                node_id,
                requirement,
                event,
                // Counted only if the release activates.
                sequence: critical_sequence.saturating_add(1),
            })),
        ),
        Ok(_) => ("", None),
        Err(error) => {
            emit(Resolution::Refused { x, y, error });
            ("", None)
        }
    }
}

/// Interaction state of one screen: pointer position, pending presses, the single focus slot and
/// the caret. Presentation state; the application's `TextInputModel` stays authoritative.
///
/// Focus is on one text input, one button or nothing, and nothing at construction. `FocusNext`
/// and `FocusPrev` walk every button, critical button and text input the pointer can reach, in
/// compiled node order, wrapping. With a button focused, `Commit` going down arms it and `Commit`
/// going up activates it, through the same [`resolve_press`] as a pointer. A repeated or modified
/// `Commit` going down does nothing, and a modified one going up withdraws the arm. On a text
/// input, `Commit` going down is one commit. Any pointer release clears a key arm and any pointer
/// press drops a button's focus. Nothing here requires a key to exist.
#[derive(Debug)]
pub struct InputResolver {
    pointer: Option<(i32, i32)>,
    latch: PressLatch<'static>,
    focused: Option<FocusedInput>,
    /// The focused button; `None` whenever `focused` is a text input.
    focused_button: Option<Control>,
    /// The press armed by `Commit`, apart from the pointer's: neither releases the other.
    key_latch: PressLatch<'static>,
    /// Computed once at construction; the screen does not change.
    order: Vec<Control>,
    caret: u16,
    /// Predicted length of the focused content, so that no `CharTyped` is emitted into a full
    /// field.
    text_length: u16,
    /// Predicted length of each source edited in the batch being resolved, whose echo is
    /// therefore stale if focus comes back to it.
    pending: Vec<(&'static str, u16)>,
    /// Critical activations emitted since construction (saturating).
    critical_sequence: u64,
}

/// By hand: a derived clone would drop the reserved capacity and allocate on a later edit.
impl Clone for InputResolver {
    fn clone(&self) -> Self {
        let mut pending = Vec::with_capacity(self.pending.capacity());
        pending.extend_from_slice(&self.pending);
        Self {
            pointer: self.pointer,
            latch: self.latch,
            focused: self.focused,
            focused_button: self.focused_button,
            key_latch: self.key_latch,
            order: self.order.clone(),
            caret: self.caret,
            text_length: self.text_length,
            pending,
            critical_sequence: self.critical_sequence,
        }
    }
}

impl InputResolver {
    /// A resolver for `screen`, the one later given to [`resolve`](Self::resolve): its storage is
    /// reserved for that screen's text inputs, whatever the queue capacity, and its focus order is
    /// computed here.
    pub fn new(screen: &'static CompiledScreenPackage) -> Self {
        Self {
            pointer: None,
            latch: PressLatch::new(),
            focused: None,
            focused_button: None,
            key_latch: PressLatch::new(),
            order: focus_order_of(screen),
            caret: 0,
            text_length: 0,
            // At most one entry per source, and every source is a text input of the screen.
            pending: Vec::with_capacity(text_inputs(screen).count()),
            critical_sequence: 0,
        }
    }

    /// Consumes the whole queued batch in order. One platform event yields at most two widget
    /// events, plus one if a surface focus `Leave` was dropped. An overflowed batch emits no activation and ends unarmed; its focus changes and
    /// edits still apply.
    pub fn resolve(
        &mut self,
        queue: &mut InputQueue,
        screen: &'static CompiledScreenPackage,
        fields: &impl TextFields,
        mut emit: impl FnMut(Resolution),
    ) {
        let suppressed = std::mem::take(&mut queue.overflowed);
        if suppressed {
            self.latch.cancel();
            self.key_latch.cancel();
        }
        for event in queue.events.drain(..) {
            match event {
                InputEvent::Pointer { kind, x, y } => {
                    self.pointer_event(kind, (x, y), suppressed, screen, fields, &mut emit)
                }
                InputEvent::Key {
                    kind: KeyKind::Down,
                    code,
                    repeat,
                    modified,
                } => self.key_down(code, repeat, modified, suppressed, screen, fields, &mut emit),
                InputEvent::Key {
                    kind: KeyKind::Up,
                    code,
                    modified,
                    ..
                } => {
                    if code == KeyCode::Commit {
                        self.commit_up(modified, suppressed, screen, &mut emit);
                    }
                }
                InputEvent::Text(character) => self.typed(character, fields, &mut emit),
                InputEvent::Focus { kind, node } => match (kind, node) {
                    (FocusKind::Leave, None) => self.leave_surface(&mut emit),
                    (FocusKind::Leave, Some(id)) => {
                        if self.latch.armed() == Some(id) {
                            self.latch.cancel();
                        }
                        if self.key_latch.armed() == Some(id) {
                            self.key_latch.cancel();
                        }
                        if self.focused_node() == Some(id) {
                            self.blur(&mut emit);
                        }
                    }
                    (FocusKind::Enter, Some(id)) => {
                        if let Some(input) = text_inputs(screen).find(|input| input.node_id == id) {
                            self.focus(input, fields, &mut emit);
                        }
                    }
                    (FocusKind::Enter, None) => {}
                },
            }
        }
        // Everything accepted came before the dropped `Leave`.
        if std::mem::take(&mut queue.surface_left) {
            self.leave_surface(&mut emit);
        }
        if suppressed {
            self.latch.cancel();
            self.key_latch.cancel();
        }
        // The application applies the batch next, and its echo is authoritative again.
        self.pending.clear();
    }

    fn leave_surface(&mut self, emit: &mut impl FnMut(Resolution)) {
        self.pointer = None;
        self.latch.cancel();
        self.blur(emit);
    }

    /// Records the predicted length of the focused source after an edit.
    fn predict(&mut self, source: &'static str) {
        match self.pending.iter_mut().find(|entry| entry.0 == source) {
            Some(entry) => entry.1 = self.text_length,
            None => self.pending.push((source, self.text_length)),
        }
    }

    /// Re-reads the echoed content after the application has applied a batch: it is
    /// authoritative, and the caret is clamped to it.
    pub fn resync(&mut self, fields: &impl TextFields) {
        if let Some(input) = self.focused {
            self.text_length = fields.content_len(input.source);
            self.caret = self.caret.min(self.text_length);
        }
    }

    /// The node id of the focused control: a text input or a button.
    pub fn focused_node(&self) -> Option<&'static str> {
        self.focused
            .map(|input| input.node_id)
            .or(self.focused_button.map(|button| button.node_id))
    }

    /// The node ids `FocusNext` walks, in order.
    pub fn focus_order(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.order.iter().map(|control| control.node_id)
    }

    pub fn caret(&self) -> u16 {
        self.caret
    }

    /// The control to draw pressed: armed by `Commit`, or armed by the pointer and still the
    /// target under it.
    pub fn pressed_node(&self, screen: &'static CompiledScreenPackage) -> Option<&'static str> {
        if let Some(armed) = self.key_latch.armed() {
            return Some(armed);
        }
        let armed = self.latch.armed()?;
        let (x, y) = self.pointer?;
        match resolve_press(screen, x, y) {
            Ok(Some(
                PressTarget::Button { node_id, .. } | PressTarget::Critical { node_id, .. },
            )) if node_id == armed => Some(armed),
            _ => None,
        }
    }

    fn pointer_event(
        &mut self,
        kind: PointerKind,
        (x, y): (i32, i32),
        suppressed: bool,
        screen: &'static CompiledScreenPackage,
        fields: &impl TextFields,
        emit: &mut impl FnMut(Resolution),
    ) {
        match kind {
            PointerKind::Move => self.pointer = Some((x, y)),
            PointerKind::Cancel => {
                self.pointer = None;
                self.latch.cancel();
                self.key_latch.cancel();
            }
            PointerKind::Down => {
                self.pointer = Some((x, y));
                self.latch.cancel();
                match resolve_press(screen, x, y) {
                    Ok(Some(
                        PressTarget::Button { node_id, .. }
                        | PressTarget::Critical { node_id, .. },
                    )) => {
                        self.latch.arm(node_id);
                        self.blur(emit);
                    }
                    Ok(Some(PressTarget::TextInput { node_id })) => {
                        if let Some(input) =
                            text_inputs(screen).find(|input| input.node_id == node_id)
                        {
                            self.focus(input, fields, emit);
                        }
                    }
                    Ok(None) => self.blur(emit),
                    Err(error) => {
                        self.blur(emit);
                        emit(Resolution::Refused { x, y, error });
                    }
                }
            }
            PointerKind::Up => {
                self.pointer = Some((x, y));
                let (node_id, activation) =
                    activation_at(screen, (x, y), self.critical_sequence, emit);
                // Any release clears a key arm; none activates it (K02).
                self.key_latch.cancel();
                if self.latch.release(node_id) && !suppressed {
                    self.activate(activation, emit);
                }
            }
        }
    }

    fn activate(&mut self, activation: Option<WidgetEvent>, emit: &mut impl FnMut(Resolution)) {
        let Some(activation) = activation else {
            return;
        };
        if let WidgetEvent::CriticalAction(trace) = activation {
            self.critical_sequence = trace.sequence;
        }
        emit(Resolution::Widget(activation));
    }

    fn commit_up(
        &mut self,
        modified: bool,
        suppressed: bool,
        screen: &'static CompiledScreenPackage,
        emit: &mut impl FnMut(Resolution),
    ) {
        // Modifiers held at either end of the press withhold activation, and the arm is spent
        // (MEDUI-PROFILE-KEYBOARD K02).
        if modified {
            self.key_latch.cancel();
            return;
        }
        // Armed implies the focus has not moved since: every move cancels.
        let (Some(_), Some(button)) = (self.key_latch.armed(), self.focused_button) else {
            return;
        };
        let (node_id, activation) =
            activation_at(screen, button.point, self.critical_sequence, emit);
        if self.key_latch.release(node_id) && !suppressed {
            self.activate(activation, emit);
        }
    }

    /// Moves the focus one control along the order, wrapping.
    fn traverse(
        &mut self,
        forward: bool,
        screen: &'static CompiledScreenPackage,
        fields: &impl TextFields,
        emit: &mut impl FnMut(Resolution),
    ) {
        let count = self.order.len();
        if count == 0 {
            return;
        }
        let current = self
            .focused_node()
            .and_then(|id| self.order.iter().position(|control| control.node_id == id));
        let next = match current {
            Some(index) if forward => (index + 1) % count,
            Some(index) => (index + count - 1) % count,
            None if forward => 0,
            None => count - 1,
        };
        let control = self.order[next];
        match text_inputs(screen).find(|input| input.node_id == control.node_id) {
            Some(input) => self.focus(input, fields, emit),
            None => {
                self.blur(emit);
                self.focused_button = Some(control);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn key_down(
        &mut self,
        code: KeyCode,
        repeat: bool,
        modified: bool,
        suppressed: bool,
        screen: &'static CompiledScreenPackage,
        fields: &impl TextFields,
        emit: &mut impl FnMut(Resolution),
    ) {
        match code {
            KeyCode::FocusNext | KeyCode::FocusPrev => {
                self.latch.cancel();
                self.key_latch.cancel();
                self.traverse(code == KeyCode::FocusNext, screen, fields, emit);
                return;
            }
            KeyCode::Cancel => {
                self.latch.cancel();
                self.blur(emit);
                return;
            }
            KeyCode::Commit => {
                // A repeat or a modified `Enter` going down does nothing, and a batch that
                // overflowed activates and commits nothing (K02, K03, I04).
                if repeat || modified || suppressed {
                    return;
                }
                if let Some(button) = self.focused_button {
                    // The same resolution as a pointer press, refusal included.
                    let (node_id, _) =
                        activation_at(screen, button.point, self.critical_sequence, emit);
                    self.key_latch.arm(node_id);
                    return;
                }
            }
            _ => {}
        }
        let Some(input) = self.focused else {
            return;
        };
        let source = input.source;
        let event = match code {
            KeyCode::DeleteBack => {
                if self.caret > 0 {
                    self.caret -= 1;
                    self.text_length = self.text_length.saturating_sub(1);
                }
                self.predict(source);
                WidgetEvent::Backspace { source }
            }
            KeyCode::DeleteForward => {
                if self.text_length > self.caret {
                    self.text_length -= 1;
                }
                self.predict(source);
                WidgetEvent::Delete { source }
            }
            KeyCode::Commit => WidgetEvent::TextCommitted { source },
            _ => {
                // Clamped to `max_length` only: the echoed length may be stale, and clamping to
                // the content is `CaretMoved`'s consumer contract.
                self.caret = match code {
                    KeyCode::CaretLeft => self.caret.saturating_sub(1),
                    KeyCode::CaretRight => self.caret.saturating_add(1).min(input.max_length),
                    KeyCode::CaretHome => 0,
                    _ => input.max_length,
                };
                WidgetEvent::CaretMoved {
                    source,
                    position: self.caret,
                }
            }
        };
        emit(Resolution::Widget(event));
    }

    fn typed(
        &mut self,
        character: char,
        fields: &impl TextFields,
        emit: &mut impl FnMut(Resolution),
    ) {
        let Some(input) = self.focused else {
            return;
        };
        if !fields.accepts(input.node_id, character) || self.text_length >= input.max_length {
            return;
        }
        self.text_length += 1;
        self.caret = self.caret.saturating_add(1).min(input.max_length);
        self.predict(input.source);
        emit(Resolution::Widget(WidgetEvent::CharTyped {
            source: input.source,
            character,
        }));
    }

    fn focus(
        &mut self,
        input: FocusedInput,
        fields: &impl TextFields,
        emit: &mut impl FnMut(Resolution),
    ) {
        self.key_latch.cancel();
        self.focused_button = None;
        self.focused = Some(input);
        self.text_length = self
            .pending
            .iter()
            .find(|entry| entry.0 == input.source)
            .map_or_else(|| fields.content_len(input.source), |entry| entry.1);
        self.caret = self.text_length;
        emit(Resolution::Widget(WidgetEvent::FocusChanged {
            source: Some(input.source),
        }));
        emit(Resolution::Widget(WidgetEvent::CaretMoved {
            source: input.source,
            position: self.caret,
        }));
    }

    /// Leaves whatever has the focus. Only a text input's loss is an event for the application.
    fn blur(&mut self, emit: &mut impl FnMut(Resolution)) {
        self.key_latch.cancel();
        self.focused_button = None;
        if self.focused.take().is_some() {
            emit(Resolution::Widget(WidgetEvent::FocusChanged { source: None }));
        }
    }
}

/// The bounded event queue. Capacity is allocated once at construction and never grows; pushing
/// into a full queue drops the incoming event and increments a saturating counter that the
/// diagnostics surface, so a dropped burst is evidence rather than a mystery.
#[derive(Debug)]
pub struct FrameEvents {
    events: Vec<WidgetEvent>,
    capacity: usize,
    dropped: u32,
}

/// By hand: a derived clone would drop the reserved capacity and allocate on a later push.
impl Clone for FrameEvents {
    fn clone(&self) -> Self {
        let mut events = Vec::with_capacity(self.capacity);
        events.extend_from_slice(&self.events);
        Self { events, ..*self }
    }
}

impl FrameEvents {
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_FRAME_EVENT_CAPACITY)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            events: Vec::with_capacity(capacity),
            capacity,
            dropped: 0,
        }
    }

    /// A queue that has already counted `dropped` drops, to test the counter's saturation.
    #[cfg(feature = "test-support")]
    pub fn with_dropped_events(capacity: usize, dropped: u32) -> Self {
        Self {
            dropped,
            ..Self::with_capacity(capacity)
        }
    }

    /// Queues `event`, or drops it (returning `false` and counting the drop) when the queue is
    /// full. Drop-newest is deliberate: under a burst, the interactions already accepted keep
    /// their order and meaning.
    pub fn push(&mut self, event: WidgetEvent) -> bool {
        if self.events.len() == self.capacity {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        self.events.push(event);
        true
    }

    /// Drains every queued event in arrival order. Called by the application closure once per
    /// frame; the drop counter is *not* reset — it accumulates for the diagnostics.
    pub fn drain(&mut self) -> std::vec::Drain<'_, WidgetEvent> {
        self.events.drain(..)
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Total events dropped to overflow since construction (saturating).
    pub fn dropped_events(&self) -> u32 {
        self.dropped
    }
}

impl Default for FrameEvents {
    fn default() -> Self {
        Self::new()
    }
}

/// An inclusive range of Unicode scalars. `char` bounds cannot name a surrogate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScalarRange {
    pub first: char,
    pub last: char,
}

/// A set of Unicode scalars as ascending, disjoint [`ScalarRange`]s, none of which spans the
/// surrogate gap.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ScalarSet {
    ranges: Vec<ScalarRange>,
}

impl ScalarSet {
    /// The set of the given scalars, in any order and with repeats.
    pub fn from_scalars(scalars: impl IntoIterator<Item = char>) -> Self {
        let mut sorted: Vec<char> = scalars.into_iter().collect();
        sorted.sort_unstable();
        sorted.dedup();
        let mut ranges: Vec<ScalarRange> = Vec::new();
        for scalar in sorted {
            match ranges.last_mut() {
                // U+D7FF and U+E000 are not numerically adjacent, so no range crosses the gap.
                Some(range) if u32::from(range.last) + 1 == u32::from(scalar) => {
                    range.last = scalar;
                }
                _ => ranges.push(ScalarRange {
                    first: scalar,
                    last: scalar,
                }),
            }
        }
        Self { ranges }
    }

    pub fn ranges(&self) -> &[ScalarRange] {
        &self.ranges
    }

    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    pub fn contains(&self, scalar: char) -> bool {
        self.ranges
            .iter()
            .any(|range| range.first <= scalar && scalar <= range.last)
    }
}

/// The two bounds on what a text field may hold or display (ADR-027 §6): what the font package
/// can draw, then the node's narrower set.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldBounds {
    font: ScalarSet,
    node: ScalarSet,
}

impl FieldBounds {
    /// An empty `font` admits nothing. An empty `node` narrows nothing.
    pub fn new(font: ScalarSet, node: ScalarSet) -> Self {
        Self { font, node }
    }

    /// The bounds of a field naming `glyph_set_id` in `package`. The repertoire is every scalar
    /// of every glyph set of the package: those it can draw one at a time, without shaping. A
    /// named set that is missing or empty is an error, never "no narrowing".
    pub fn resolve(package: &TextPackage, glyph_set_id: &str) -> TrustScResult<Self> {
        let node = package
            .find_numeric_glyph_set(glyph_set_id)
            .filter(|set| !set.entries.is_empty())
            .ok_or_else(|| {
                ValidationError::new(format!("missing or empty glyph set {glyph_set_id}"))
            })?;
        Ok(Self {
            font: ScalarSet::from_scalars(
                package
                    .numeric_glyph_sets
                    .iter()
                    .flat_map(|set| set.entries.iter().map(|entry| entry.character)),
            ),
            node: ScalarSet::from_scalars(node.entries.iter().map(|entry| entry.character)),
        })
    }

    pub fn font(&self) -> &ScalarSet {
        &self.font
    }

    pub fn node(&self) -> &ScalarSet {
        &self.node
    }

    /// The font is asked first: a scalar failing both bounds is [`EditRefusal::ScalarNotInFont`].
    pub fn check(&self, scalar: char) -> Result<(), EditRefusal> {
        if !self.font.contains(scalar) {
            return Err(EditRefusal::ScalarNotInFont);
        }
        if !self.node.is_empty() && !self.node.contains(scalar) {
            return Err(EditRefusal::ScalarNotPermitted);
        }
        Ok(())
    }
}

/// The closed set of editing operations. Positions are scalar indices.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditOp {
    /// Insert at the caret, then advance it.
    InsertScalar(char),
    /// Remove the scalar before the caret; nothing at the start.
    DeleteBack,
    /// Remove the scalar after the caret; nothing at the end.
    DeleteForward,
    /// Set the caret to a position in `[0, length]`.
    MoveCaret(usize),
}

/// Why an edit is refused. A refused edit changes nothing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditRefusal {
    NotFocused,
    /// An insertion into a field already at `max_length`.
    FieldAtCapacity,
    /// The font package cannot draw the scalar.
    ScalarNotInFont,
    /// The font can draw the scalar, but the node's set excludes it.
    ScalarNotPermitted,
    /// A caret position beyond the length.
    CaretOutOfRange,
}

impl core::fmt::Display for EditRefusal {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::NotFocused => "text field is not focused",
            Self::FieldAtCapacity => "text field is at capacity",
            Self::ScalarNotInFont => "character is not in the font repertoire",
            Self::ScalarNotPermitted => "character is not permitted in this field",
            Self::CaretOutOfRange => "caret position is out of range",
        })
    }
}

impl std::error::Error for EditRefusal {}

/// Bounded editing model for one `TextInput` source: the application-owned buffer of the
/// controlled component (ADR-015, ADR-027 §6). Positions are Unicode scalar indices. The buffer
/// is reserved at construction and never reallocates.
///
/// There is no IME composition, selection, clipboard or paste, and no key-repeat policy: a
/// repeat is whatever the platform delivers.
#[derive(Debug, Eq, PartialEq)]
pub struct TextInputModel {
    source: &'static str,
    buffer: String,
    /// Scalar index in `0..=len`; `None` while the field is not focused.
    caret: Option<usize>,
    max_length: usize,
    bounds: FieldBounds,
}

/// By hand: a derived clone would drop the reserved capacity and allocate on a later edit.
impl Clone for TextInputModel {
    fn clone(&self) -> Self {
        let mut buffer = String::with_capacity(self.max_length * 4);
        buffer.push_str(&self.buffer);
        Self {
            source: self.source,
            buffer,
            caret: self.caret,
            max_length: self.max_length,
            bounds: self.bounds.clone(),
        }
    }
}

impl TextInputModel {
    /// An empty, unfocused field.
    pub fn new(source: &'static str, max_length: u16, bounds: FieldBounds) -> Self {
        let max_length = usize::from(max_length);
        Self {
            source,
            // Reserved for the worst UTF-8 case so insertions never reallocate.
            buffer: String::with_capacity(max_length * 4),
            caret: None,
            max_length,
            bounds,
        }
    }

    pub fn source(&self) -> &'static str {
        self.source
    }

    pub fn as_str(&self) -> &str {
        &self.buffer
    }

    /// Caret position as a scalar index, or `None` while the field is not focused.
    pub fn caret(&self) -> Option<usize> {
        self.caret
    }

    /// Current length in Unicode scalars.
    pub fn len(&self) -> usize {
        self.buffer.chars().count()
    }

    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    pub fn max_length(&self) -> usize {
        self.max_length
    }

    pub fn bounds(&self) -> &FieldBounds {
        &self.bounds
    }

    /// `Enter` puts the caret at the end; `Leave` removes it.
    pub fn focus(&mut self, kind: FocusKind) {
        self.caret = match kind {
            FocusKind::Enter => Some(self.len()),
            FocusKind::Leave => None,
        };
    }

    /// Whether [`apply_edit`](Self::apply_edit) would accept `op`; changes nothing. An insertion
    /// is checked for capacity, then the font repertoire, then the node's set.
    pub fn edit_would_be_accepted(&self, op: EditOp) -> Result<(), EditRefusal> {
        if self.caret.is_none() {
            return Err(EditRefusal::NotFocused);
        }
        match op {
            EditOp::InsertScalar(scalar) => {
                if self.len() >= self.max_length {
                    return Err(EditRefusal::FieldAtCapacity);
                }
                self.bounds.check(scalar)
            }
            EditOp::MoveCaret(position) if position > self.len() => {
                Err(EditRefusal::CaretOutOfRange)
            }
            EditOp::DeleteBack | EditOp::DeleteForward | EditOp::MoveCaret(_) => Ok(()),
        }
    }

    /// Applies one operation to a focused field, or refuses it without changing anything.
    pub fn apply_edit(&mut self, op: EditOp) -> Result<(), EditRefusal> {
        self.edit_would_be_accepted(op)?;
        let Some(caret) = self.caret else {
            return Err(EditRefusal::NotFocused);
        };
        match op {
            EditOp::InsertScalar(scalar) => {
                self.buffer.insert(self.byte_index(caret), scalar);
                self.caret = Some(caret + 1);
            }
            EditOp::DeleteBack => {
                if caret > 0 {
                    self.buffer.remove(self.byte_index(caret - 1));
                    self.caret = Some(caret - 1);
                }
            }
            EditOp::DeleteForward => {
                if caret < self.len() {
                    self.buffer.remove(self.byte_index(caret));
                }
            }
            EditOp::MoveCaret(position) => self.caret = Some(position),
        }
        Ok(())
    }

    /// Applies one key to a focused field. `Ok(false)` means the editor did not consume it:
    /// `Commit`, `Cancel`, `FocusNext`, `FocusPrev`, or any key while not focused. Caret keys at
    /// an edge stay there.
    pub fn handle_key(&mut self, code: KeyCode) -> Result<bool, EditRefusal> {
        let Some(caret) = self.caret else {
            return Ok(false);
        };
        let op = match code {
            KeyCode::DeleteBack => EditOp::DeleteBack,
            KeyCode::DeleteForward => EditOp::DeleteForward,
            KeyCode::CaretLeft => EditOp::MoveCaret(caret.saturating_sub(1)),
            KeyCode::CaretRight => EditOp::MoveCaret((caret + 1).min(self.len())),
            KeyCode::CaretHome => EditOp::MoveCaret(0),
            KeyCode::CaretEnd => EditOp::MoveCaret(self.len()),
            KeyCode::Commit | KeyCode::Cancel | KeyCode::FocusNext | KeyCode::FocusPrev => {
                return Ok(false);
            }
        };
        self.apply_edit(op)?;
        Ok(true)
    }

    /// Applies one drained widget event; `Ok(true)` when the content or caret changed. Events
    /// for other sources and `TextCommitted` are not consumed. `FocusChanged` naming this source
    /// is focus `Enter`, naming another or none is `Leave`.
    ///
    /// An editing event addressed to this source was already resolved against focus, so it needs
    /// no preceding `FocusChanged`: an unfocused field takes it with the caret at the end. A
    /// `CaretMoved` beyond the end is clamped. A refused event changes nothing.
    pub fn apply(&mut self, event: &WidgetEvent) -> Result<bool, EditRefusal> {
        let (source, op) = match *event {
            WidgetEvent::CharTyped { source, character } => {
                (source, EditOp::InsertScalar(character))
            }
            WidgetEvent::Backspace { source } => (source, EditOp::DeleteBack),
            WidgetEvent::Delete { source } => (source, EditOp::DeleteForward),
            WidgetEvent::CaretMoved { source, position } => (
                source,
                EditOp::MoveCaret(usize::from(position).min(self.len())),
            ),
            WidgetEvent::FocusChanged { source } => {
                let before = self.caret;
                self.focus(if source == Some(self.source) {
                    FocusKind::Enter
                } else {
                    FocusKind::Leave
                });
                return Ok(self.caret != before);
            }
            WidgetEvent::ButtonPressed { .. }
            | WidgetEvent::CriticalAction(_)
            | WidgetEvent::TextCommitted { .. } => return Ok(false),
        };
        if source != self.source {
            return Ok(false);
        }
        let before = (self.len(), self.caret);
        let unfocused = self.caret.is_none();
        if unfocused {
            self.focus(FocusKind::Enter);
        }
        if let Err(refusal) = self.apply_edit(op) {
            self.caret = before.1;
            return Err(refusal);
        }
        Ok((self.len(), self.caret) != before)
    }

    fn byte_index(&self, scalar_index: usize) -> usize {
        self.buffer
            .char_indices()
            .nth(scalar_index)
            .map(|(index, _)| index)
            .unwrap_or(self.buffer.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Inputs and expected outputs copied from `conformance/profiles/<name>.json` of the pinned
    /// MedUI contract (rule I01). The vectors state the scale as device pixels per authored pixel,
    /// so `scaleNumerator` is our denominator and `scaleDenominator` our numerator. No interaction
    /// profile is claimed.
    #[test]
    fn reproduces_the_shared_normalize_vectors() {
        // normalize-fraction.json
        assert_eq!(normalize_surface_point(3, 3, 1, 2, 0, 0), Ok((1, 1)));
        // normalize-negative-floor.json
        assert_eq!(normalize_surface_point(-1, -1, 1, 2, 0, 0), Ok((-1, -1)));
        // normalize-negative-nonunit.json
        assert_eq!(normalize_surface_point(-3, -5, 1, 2, 0, 0), Ok((-2, -3)));
        // normalize-origin.json: scale 3/2, origin subtracted before scaling.
        assert_eq!(normalize_surface_point(13, 13, 2, 3, 10, 10), Ok((2, 2)));
        // normalize-invalid-scalenumerator.json: scaleNumerator 0, scaleDenominator 1.
        assert_eq!(
            normalize_surface_point(3, 3, 1, 0, 0, 0),
            Err(CoordinateError::MalformedScale)
        );
        // normalize-invalid-scaledenominator.json: scaleNumerator 2, scaleDenominator -1. A
        // negative term cannot be expressed in `u32`; its bit pattern is refused too.
        assert!(u32::try_from(-1_i32).is_err());
        assert_eq!(
            normalize_surface_point(3, 3, (-1_i32) as u32, 2, 0, 0),
            Err(CoordinateError::MalformedScale)
        );
    }

    #[test]
    fn floors_toward_negative_infinity_at_the_sign_boundary() {
        // -1, -0.5 and 0 authored pixels.
        assert_eq!(normalize_surface_point(-1, 0, 1, 1, 0, 0), Ok((-1, 0)));
        assert_eq!(normalize_surface_point(-1, 1, 1, 2, 0, 0), Ok((-1, 0)));
        assert_eq!(normalize_surface_point(-2, -3, 1, 2, 0, 0), Ok((-1, -2)));
    }

    #[test]
    fn scale_terms_outside_the_bounds_are_refused() {
        for term in [0, MAX_COORDINATE_SCALE + 1] {
            for (numerator, denominator) in [(term, 1), (1, term)] {
                assert_eq!(
                    normalize_surface_point(1, 1, numerator, denominator, 0, 0),
                    Err(CoordinateError::MalformedScale)
                );
            }
        }
        assert_eq!(
            normalize_surface_point(2, 1, MAX_COORDINATE_SCALE, MAX_COORDINATE_SCALE, 0, 0),
            Ok((2, 1))
        );
    }

    #[test]
    fn a_result_outside_i32_is_refused_never_wrapped() {
        let max = i64::from(i32::MAX);
        let min = i64::from(i32::MIN);
        assert_eq!(
            normalize_surface_point(max, min, 1, 1, 0, 0),
            Ok((i32::MAX, i32::MIN))
        );
        for (x, y, numerator, origin) in [
            (max + 1, 0, 1, 0),
            (0, min - 1, 1, 0),
            (max, 0, 2, 0),
            (max, 0, 1, -1),
            (i64::MAX, 0, 1, -1),
            (i64::MIN, 0, MAX_COORDINATE_SCALE, 0),
        ] {
            assert_eq!(
                normalize_surface_point(x, y, numerator, 1, origin, 0),
                Err(CoordinateError::CoordinateOutOfRange)
            );
        }
    }

    #[test]
    fn surface_mapping_requires_one_reduced_ratio_for_both_axes() {
        let authored = (1920, 1080);
        // 1x, 2x, 1.5x and a window clamped to half size.
        for (framebuffer, expected) in [
            ((1920, 1080), (1919, 1079)),
            ((3840, 2160), (959, 539)),
            ((2880, 1620), (1279, 719)),
            ((960, 540), (3838, 2158)),
        ] {
            let mapping = SurfaceMapping::create(framebuffer, authored).unwrap();
            assert_eq!(mapping.normalize(1919, 1079), Ok(expected));
        }
        assert_eq!(
            SurfaceMapping::create(authored, authored)
                .unwrap()
                .with_origin(10, 20)
                .normalize(9, 20),
            Ok((-1, 0))
        );
        for (framebuffer, authored) in [
            ((1920, 1000), authored),       // differs between the axes
            ((1920, 1081), authored),       // off by one pixel
            ((0, 1080), authored),          // minimised
            ((1920, 0), authored),
            (authored, (0, 1080)),
            (authored, (1920, 0)),
            ((4097, 4097), (1, 1)),         // reduced term above the bound
            ((1, 1), (4097, 4097)),
        ] {
            assert_eq!(
                SurfaceMapping::create(framebuffer, authored),
                Err(CoordinateError::MalformedScale),
                "{framebuffer:?} {authored:?}"
            );
        }
        assert!(SurfaceMapping::create((4096, 4096), (1, 1)).is_ok());
    }

    #[test]
    fn frame_events_drop_newest_on_overflow_and_count_saturating() {
        let mut events = FrameEvents::with_capacity(2);
        assert!(events.push(WidgetEvent::ButtonPressed { source: "A" }));
        assert!(events.push(WidgetEvent::ButtonPressed { source: "B" }));
        assert!(!events.push(WidgetEvent::ButtonPressed { source: "C" }));
        assert_eq!(events.len(), 2);
        assert_eq!(events.dropped_events(), 1);

        // The accepted events keep arrival order; the overflow victim is the newest.
        let drained: Vec<_> = events.drain().collect();
        assert_eq!(
            drained,
            vec![
                WidgetEvent::ButtonPressed { source: "A" },
                WidgetEvent::ButtonPressed { source: "B" },
            ]
        );

        // Draining frees capacity but never resets the audit counter.
        assert!(events.is_empty());
        assert_eq!(events.dropped_events(), 1);
        assert!(events.push(WidgetEvent::TextCommitted { source: "A" }));
    }

    fn ascii_bounds() -> FieldBounds {
        let printable = ScalarSet::from_scalars(' '..='~');
        FieldBounds::new(printable.clone(), printable)
    }

    #[test]
    fn text_input_model_edits_at_the_caret_within_bounds() {
        let mut model = TextInputModel::new("PATIENT_ID", 4, ascii_bounds());
        let typed = |character| WidgetEvent::CharTyped {
            source: "PATIENT_ID",
            character,
        };
        let moved = |position| WidgetEvent::CaretMoved {
            source: "PATIENT_ID",
            position,
        };
        let backspace = WidgetEvent::Backspace {
            source: "PATIENT_ID",
        };
        let delete = WidgetEvent::Delete {
            source: "PATIENT_ID",
        };

        // No FocusChanged first: an addressed edit was already resolved against focus.
        for character in ['A', 'B', 'D'] {
            assert_eq!(model.apply(&typed(character)), Ok(true));
        }
        assert_eq!(model.as_str(), "ABD");
        assert_eq!(model.caret(), Some(3));

        // Move the caret back and insert: caret editing, not append-only.
        assert_eq!(model.apply(&moved(2)), Ok(true));
        assert_eq!(model.apply(&typed('C')), Ok(true));
        assert_eq!(model.as_str(), "ABCD");
        assert_eq!(model.caret(), Some(3));

        assert_eq!(model.apply(&typed('E')), Err(EditRefusal::FieldAtCapacity));
        assert_eq!(model.as_str(), "ABCD");

        // Delete removes at the caret, backspace before it.
        assert_eq!(model.apply(&delete), Ok(true));
        assert_eq!(model.as_str(), "ABC");
        assert_eq!(model.apply(&backspace), Ok(true));
        assert_eq!(model.as_str(), "AB");
        assert_eq!(model.caret(), Some(2));

        // Home / End arrive as absolute positions, clamped to the buffer length.
        assert_eq!(model.apply(&moved(0)), Ok(true));
        assert_eq!(model.caret(), Some(0));
        assert_eq!(model.apply(&backspace), Ok(false));
        assert_eq!(model.apply(&moved(u16::MAX)), Ok(true));
        assert_eq!(model.caret(), Some(2));
        assert_eq!(model.apply(&delete), Ok(false));
    }

    #[test]
    fn text_input_model_ignores_other_sources_and_non_editing_events() {
        let mut model = TextInputModel::new("PATIENT_ID", 8, ascii_bounds());
        let before = model.clone();

        for event in [
            WidgetEvent::CharTyped {
                source: "OTHER",
                character: 'X',
            },
            WidgetEvent::ButtonPressed {
                source: "PATIENT_ID",
            },
            WidgetEvent::TextCommitted {
                source: "PATIENT_ID",
            },
            WidgetEvent::FocusChanged {
                source: Some("OTHER"),
            },
        ] {
            assert_eq!(model.apply(&event), Ok(false));
            assert_eq!(model, before);
        }
    }

    #[test]
    fn focus_enter_puts_the_caret_at_the_end_and_leave_clears_it() {
        let mut model = field("ab", 1, 4);
        model.focus(FocusKind::Leave);
        assert_eq!(model.caret(), None);
        model.focus(FocusKind::Enter);
        assert_eq!(model.caret(), Some(2));
        assert_eq!(
            model.apply(&WidgetEvent::FocusChanged { source: None }),
            Ok(true)
        );
        assert_eq!(model.caret(), None);
        for code in [
            KeyCode::Commit,
            KeyCode::Cancel,
            KeyCode::FocusNext,
            KeyCode::FocusPrev,
        ] {
            model.focus(FocusKind::Enter);
            assert_eq!(model.handle_key(code), Ok(false));
        }
    }

    /// The glyph set of the shared edit vectors, as both bounds.
    fn vector_bounds() -> FieldBounds {
        let glyphs = ScalarSet::from_scalars(['a', 'b', '\u{e9}', '\u{1f600}']);
        FieldBounds::new(glyphs.clone(), glyphs)
    }

    /// A focused field holding `text` with the caret at `caret`.
    fn field(text: &str, caret: usize, max_length: u16) -> TextInputModel {
        let mut model = TextInputModel::new("name", max_length, vector_bounds());
        model.focus(FocusKind::Enter);
        for scalar in text.chars() {
            model.apply_edit(EditOp::InsertScalar(scalar)).unwrap();
        }
        model.apply_edit(EditOp::MoveCaret(caret)).unwrap();
        model
    }

    /// Inputs and expected outputs copied from `conformance/profiles/<name>.json` of the pinned
    /// MedUI contract (rule I06), every one with `maxLength` 4. No interaction profile is
    /// claimed. A vector's `repeat` flag has no counterpart: a repeat is an ordinary key.
    ///
    /// Not applicable:
    /// - `edit-selection`, `edit-selection-backspace`, `edit-selection-delete`,
    ///   `edit-selection-left`, `edit-selection-right`, `edit-reject-selection`: no selection;
    /// - `edit-paste`, `edit-reject-oversize`, `edit-reject-repeat-paste`: no paste;
    /// - `edit-reject-encoding`, `edit-reject-overlong`, `edit-reject-surrogate`: pasted UTF-8
    ///   bytes; no paste, and a `char` cannot hold what they encode;
    /// - `edit-reject-repeat-insert`: no key-repeat rule.
    #[test]
    fn reproduces_the_shared_edit_vectors() {
        use KeyCode::{CaretEnd, CaretHome, CaretLeft, CaretRight, DeleteBack, DeleteForward};
        const SMILE: &str = "a\u{1f600}b";
        for (name, text, caret, keys, expected_text, expected_caret) in [
            ("edit-delete", SMILE, 1, &[DeleteForward][..], "ab", 1),
            ("edit-edge", "ab", 0, &[DeleteBack], "ab", 0),
            ("edit-end-edge", "ab", 2, &[CaretRight, DeleteForward], "ab", 2),
            ("edit-end", "ab", 0, &[CaretEnd], "ab", 2),
            ("edit-home", "ab", 2, &[CaretHome], "ab", 0),
            ("edit-left", SMILE, 2, &[CaretLeft], SMILE, 1),
            ("edit-right", SMILE, 1, &[CaretRight], SMILE, 2),
            ("edit-scalar", SMILE, 2, &[DeleteBack], "ab", 1),
            ("edit-repeat-deletion", "ab", 1, &[DeleteBack], "b", 0),
            ("edit-repeat-navigation", "ab", 1, &[CaretLeft], "ab", 0),
        ] {
            let mut model = field(text, caret, 4);
            for code in keys {
                assert_eq!(model.handle_key(*code), Ok(true), "{name}");
            }
            assert_eq!(model.as_str(), expected_text, "{name}");
            assert_eq!(model.caret(), Some(expected_caret), "{name}");
        }

        // edit-reject-glyph
        let mut model = field("ab", 1, 4);
        let before = model.clone();
        assert_eq!(
            model.apply_edit(EditOp::InsertScalar('z')),
            Err(EditRefusal::ScalarNotInFont)
        );
        assert_eq!(model, before);

        // edit-unfocused
        model.focus(FocusKind::Leave);
        let before = model.clone();
        assert_eq!(
            model.apply_edit(EditOp::InsertScalar('a')),
            Err(EditRefusal::NotFocused)
        );
        assert_eq!(model, before);
    }

    #[test]
    fn multi_byte_scalars_are_one_position_each() {
        let mut model = field("\u{e9}\u{1f600}", 1, 4);
        model.apply_edit(EditOp::InsertScalar('\u{1f600}')).unwrap();
        assert_eq!(model.as_str(), "\u{e9}\u{1f600}\u{1f600}");
        assert_eq!(model.caret(), Some(2));
        model.apply_edit(EditOp::DeleteForward).unwrap();
        model.apply_edit(EditOp::DeleteBack).unwrap();
        assert_eq!(model.as_str(), "\u{e9}");
        model.apply_edit(EditOp::DeleteBack).unwrap();
        assert_eq!((model.as_str(), model.caret()), ("", Some(0)));
    }

    #[test]
    fn refusals_follow_the_check_order_and_change_nothing() {
        // The font draws a, b and the digit 1; the node permits a and z, z not being drawable.
        let bounds = FieldBounds::new(
            ScalarSet::from_scalars(['a', 'b', '1']),
            ScalarSet::from_scalars(['a', 'z']),
        );
        let mut model = TextInputModel::new("name", 1, bounds);
        model.focus(FocusKind::Enter);
        for (op, refusal) in [
            (EditOp::InsertScalar('b'), EditRefusal::ScalarNotPermitted),
            (EditOp::InsertScalar('z'), EditRefusal::ScalarNotInFont),
            // Fails both bounds: the font limit is reported.
            (EditOp::InsertScalar('?'), EditRefusal::ScalarNotInFont),
            (EditOp::MoveCaret(1), EditRefusal::CaretOutOfRange),
        ] {
            let before = model.clone();
            assert_eq!(model.edit_would_be_accepted(op), Err(refusal));
            assert_eq!(model.apply_edit(op), Err(refusal));
            assert_eq!(model, before);
        }

        model.apply_edit(EditOp::InsertScalar('a')).unwrap();
        let before = model.clone();
        // Capacity is reported before either bound.
        assert_eq!(
            model.apply_edit(EditOp::InsertScalar('?')),
            Err(EditRefusal::FieldAtCapacity)
        );
        assert_eq!(model, before);

        // A refused widget event does not focus an unfocused field either.
        model.focus(FocusKind::Leave);
        let before = model.clone();
        assert_eq!(
            model.apply(&WidgetEvent::CharTyped {
                source: "name",
                character: 'a'
            }),
            Err(EditRefusal::FieldAtCapacity)
        );
        assert_eq!(model, before);
    }

    #[test]
    fn an_empty_repertoire_refuses_everything_and_an_empty_node_set_narrows_nothing() {
        let some = ScalarSet::from_scalars(['a']);
        let none = ScalarSet::default();
        assert_eq!(
            FieldBounds::new(none.clone(), some.clone()).check('a'),
            Err(EditRefusal::ScalarNotInFont)
        );
        assert_eq!(FieldBounds::new(some, none).check('a'), Ok(()));
    }

    #[test]
    fn scalar_ranges_are_ascending_disjoint_and_skip_surrogates() {
        let set = ScalarSet::from_scalars(['b', '\u{e000}', 'a', '\u{d7ff}', 'a', 'd']);
        let range = |first, last| ScalarRange { first, last };
        assert_eq!(
            set.ranges(),
            [
                range('a', 'b'),
                range('d', 'd'),
                range('\u{d7ff}', '\u{d7ff}'),
                range('\u{e000}', '\u{e000}'),
            ]
        );
    }

    #[test]
    fn standard_bounds_resolve_to_printable_ascii_and_the_digit_set() {
        let package = crate::default_standard_text_package().unwrap();
        let text = FieldBounds::resolve(&package, "SET-ASCII-TEXT").unwrap();
        assert_eq!(
            text.node().ranges(),
            [ScalarRange {
                first: ' ',
                last: '~'
            }]
        );
        let digits = FieldBounds::resolve(&package, "SET-ASCII-DIGITS").unwrap();
        assert_eq!(digits.check('7'), Ok(()));
        assert_eq!(digits.check('A'), Err(EditRefusal::ScalarNotPermitted));
        assert_eq!(digits.check('\u{e9}'), Err(EditRefusal::ScalarNotInFont));
        assert!(FieldBounds::resolve(&package, "SET-GONE").is_err());
    }

    use trustsc_ui::{
        ButtonSpec, CompiledNode, CriticalButtonSpec, LabelSpec, LayoutKind, LayoutSpec,
        PanelSpec, TextInputSpec,
    };

    const fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    const fn button(id: &'static str, bounds: Rect) -> CompiledNode {
        CompiledNode {
            id,
            bounds,
            kind: CompiledNodeKind::Button(ButtonSpec {
                text_key: "key",
                color_token: "token",
                source: "confirm",
                requirement_id: None,
            }),
        }
    }

    const fn critical(
        id: &'static str,
        bounds: Rect,
        requirement_id: &'static str,
        on_press: SystemEvent,
    ) -> CompiledNode {
        CompiledNode {
            id,
            bounds,
            kind: CompiledNodeKind::CriticalButton(CriticalButtonSpec {
                requirement_id,
                text_key: "key",
                color_token: "token",
                on_press,
            }),
        }
    }

    const fn label(id: &'static str, bounds: Rect) -> CompiledNode {
        CompiledNode {
            id,
            bounds,
            kind: CompiledNodeKind::Label(LabelSpec {
                text_key: "key",
                color_token: "token",
            }),
        }
    }

    const fn panel(id: &'static str, bounds: Rect) -> CompiledNode {
        CompiledNode {
            id,
            bounds,
            kind: CompiledNodeKind::Panel(PanelSpec {
                color_token: "token",
            }),
        }
    }

    const fn input(id: &'static str, source: &'static str, bounds: Rect) -> CompiledNode {
        CompiledNode {
            id,
            bounds,
            kind: CompiledNodeKind::TextInput(TextInputSpec {
                source,
                max_length: 3,
                glyph_set_id: "set",
                color_token: "token",
                requirement_id: None,
            }),
        }
    }

    fn screen(nodes: Vec<CompiledNode>) -> &'static CompiledScreenPackage {
        Box::leak(Box::new(CompiledScreenPackage {
            screen_id: "InputTest",
            layout: LayoutSpec {
                kind: LayoutKind::Vertical,
                spacing: 0,
                padding: 0,
            },
            nodes: nodes.leak(),
            golden_references: &[],
            approved_text_packages: &[],
            approved_font_packages: &[],
            approved_image_packages: &[],
        }))
    }

    const BUTTON: Rect = rect(0, 0, 10, 10);

    fn target_id(screen: &'static CompiledScreenPackage, x: i32, y: i32) -> Option<&'static str> {
        resolve_press(screen, x, y).unwrap().map(|target| match target {
            PressTarget::Button { node_id, .. }
            | PressTarget::Critical { node_id, .. }
            | PressTarget::TextInput { node_id } => node_id,
        })
    }

    #[test]
    fn hit_edges_are_half_open() {
        let screen = screen(vec![button("button", BUTTON)]);
        // hit-origin, hit-interior
        assert_eq!(target_id(screen, 0, 0), Some("button"));
        assert_eq!(target_id(screen, 9, 9), Some("button"));
        // hit-right, hit-bottom, hit-negative, hit-surface
        for (x, y) in [(10, 5), (5, 10), (-1, 0), (20, 0), (i32::MIN, i32::MAX)] {
            assert_eq!(target_id(screen, x, y), None, "({x}, {y})");
        }
    }

    #[test]
    fn the_last_declared_node_covering_the_point_wins_whatever_its_kind() {
        // occlusion-control
        let controls = screen(vec![button("button", BUTTON), button("top", BUTTON)]);
        assert_eq!(target_id(controls, 2, 2), Some("top"));
        // occlusion-decoration, and a panel deliberately placed over a button
        for cover in [label("cover", BUTTON), panel("cover", BUTTON)] {
            let covered = screen(vec![button("button", BUTTON), cover]);
            assert_eq!(target_id(covered, 2, 2), None);
            let critical = screen(vec![
                critical("halt", BUTTON, "REQ-1", SystemEvent::TriggerHalt),
                cover,
            ]);
            assert_eq!(target_id(critical, 2, 2), None);
        }
        // A background declared before its row's children does not block them.
        let underlay = screen(vec![panel("row-background", BUTTON), button("button", BUTTON)]);
        assert_eq!(target_id(underlay, 2, 2), Some("button"));
        // occlusion-clipped, occlusion-disabled: not applicable, no clip or eligibility exists.
    }

    #[test]
    fn an_untraced_critical_control_is_a_refusal_and_covers_what_is_below() {
        let screen = screen(vec![
            button("button", BUTTON),
            critical("halt", BUTTON, "", SystemEvent::NoOp),
        ]);
        assert_eq!(
            resolve_press(screen, 2, 2),
            Err(PressError::UntracedCriticalControl)
        );
        // A press arms nothing and is reported; the next batch is unaffected.
        let mut session = Session::new(screen);
        let refused = Resolution::Refused {
            x: 2,
            y: 2,
            error: PressError::UntracedCriticalControl,
        };
        assert_eq!(session.run(&[down(2, 2), up(2, 2)]), [refused, refused]);
        assert_eq!(session.resolver.latch.armed(), None);
    }

    #[test]
    fn the_latch_activates_only_on_a_release_of_the_armed_id() {
        let mut latch = PressLatch::new();
        assert!(!latch.release("a"));
        latch.arm("a");
        assert!(latch.release("a"));
        assert!(!latch.release("a"), "release always disarms");
        latch.arm("a");
        assert!(!latch.release("b"));
        assert_eq!(latch.armed(), None);
        latch.arm("a");
        latch.cancel();
        assert!(!latch.release("a"));
        latch.arm("a");
        latch.arm("a");
        assert!(latch.release("a"));
        latch.arm("");
        assert!(!latch.release(""));
    }

    struct Fields(u16);

    impl TextFields for Fields {
        fn content_len(&self, _source: &str) -> u16 {
            self.0
        }

        fn accepts(&self, _node_id: &str, character: char) -> bool {
            character.is_ascii_digit()
        }
    }

    struct Session {
        screen: &'static CompiledScreenPackage,
        resolver: InputResolver,
        queue: InputQueue,
        content: u16,
    }

    impl Session {
        fn new(screen: &'static CompiledScreenPackage) -> Self {
            Self {
                screen,
                resolver: InputResolver::new(screen),
                queue: InputQueue::new(),
                content: 0,
            }
        }

        fn run(&mut self, events: &[InputEvent]) -> Vec<Resolution> {
            for event in events {
                self.queue.push(*event);
            }
            let mut results = Vec::new();
            self.resolver.resolve(
                &mut self.queue,
                self.screen,
                &Fields(self.content),
                |result| results.push(result),
            );
            results
        }
    }

    fn pointer(kind: PointerKind, x: i32, y: i32) -> InputEvent {
        InputEvent::Pointer { kind, x, y }
    }

    fn down(x: i32, y: i32) -> InputEvent {
        pointer(PointerKind::Down, x, y)
    }

    fn up(x: i32, y: i32) -> InputEvent {
        pointer(PointerKind::Up, x, y)
    }

    fn key(code: KeyCode) -> InputEvent {
        InputEvent::Key {
            kind: KeyKind::Down,
            code,
            repeat: false,
            modified: false,
        }
    }

    const SURFACE_LEAVE: InputEvent = InputEvent::Focus {
        kind: FocusKind::Leave,
        node: None,
    };

    const PRESSED: Resolution = Resolution::Widget(WidgetEvent::ButtonPressed { source: "confirm" });

    fn focused(source: &'static str, position: u16) -> [Resolution; 2] {
        [
            Resolution::Widget(WidgetEvent::FocusChanged {
                source: Some(source),
            }),
            Resolution::Widget(WidgetEvent::CaretMoved { source, position }),
        ]
    }

    const BLURRED: Resolution = Resolution::Widget(WidgetEvent::FocusChanged { source: None });

    fn two_buttons() -> &'static CompiledScreenPackage {
        screen(vec![
            button("button", BUTTON),
            button("other", rect(20, 0, 10, 10)),
        ])
    }

    #[test]
    fn press_and_release_follow_the_shared_activation_vectors() {
        let cancel = pointer(PointerKind::Cancel, 0, 0);
        let cases: &[(&str, &[InputEvent], &[Resolution])] = &[
            ("activation-activate", &[down(2, 2), up(2, 2)], &[PRESSED]),
            ("activation-cancel", &[down(2, 2), cancel, up(2, 2)], &[]),
            ("activation-focus-loss", &[down(2, 2), SURFACE_LEAVE, up(2, 2)], &[]),
            ("activation-release-outside", &[down(2, 2), up(12, 12)], &[]),
            (
                "activation-repeated-press",
                &[down(2, 2), down(2, 2), up(2, 2)],
                &[PRESSED],
            ),
            (
                "activation-repress-outside",
                &[down(2, 2), down(12, 12), up(2, 2)],
                &[],
            ),
            ("activation-unarmed", &[up(2, 2)], &[]),
            // activation-disabled, activation-removed: not applicable, neither state exists.
            ("release on a different control", &[down(2, 2), up(22, 2)], &[]),
            (
                "an outside release disarms",
                &[down(2, 2), up(12, 12), up(2, 2)],
                &[],
            ),
            ("focus next", &[down(2, 2), key(KeyCode::FocusNext), up(2, 2)], &[]),
            ("focus prev", &[down(2, 2), key(KeyCode::FocusPrev), up(2, 2)], &[]),
            ("escape", &[down(2, 2), key(KeyCode::Cancel), up(2, 2)], &[]),
            (
                "node focus leave",
                &[
                    down(2, 2),
                    InputEvent::Focus {
                        kind: FocusKind::Leave,
                        node: Some("button"),
                    },
                    up(2, 2),
                ],
                &[],
            ),
        ];
        for (name, events, expected) in cases {
            let mut session = Session::new(two_buttons());
            assert_eq!(session.run(events), *expected, "{name}");
            assert_eq!(session.resolver.latch.armed(), None, "{name}");
        }
    }

    #[test]
    fn a_press_stays_armed_across_batches_and_renders_pressed_only_under_the_pointer() {
        let mut session = Session::new(two_buttons());
        assert_eq!(session.run(&[down(2, 2)]), []);
        assert_eq!(session.resolver.pressed_node(session.screen), Some("button"));
        session.run(&[pointer(PointerKind::Move, 22, 2)]);
        assert_eq!(session.resolver.pressed_node(session.screen), None);
        session.run(&[pointer(PointerKind::Move, 3, 3)]);
        assert_eq!(session.resolver.pressed_node(session.screen), Some("button"));
        assert_eq!(session.run(&[up(3, 3)]), [PRESSED]);
        assert_eq!(session.resolver.pressed_node(session.screen), None);
    }

    #[test]
    fn a_critical_release_carries_its_node_and_event() {
        for action in [SystemEvent::NoOp, SystemEvent::TriggerHalt] {
            let mut session =
                Session::new(screen(vec![critical("halt", BUTTON, "REQ-1", action)]));
            assert_eq!(
                session.run(&[down(2, 2), up(2, 2)]),
                [traced(action, 1)]
            );
        }
    }

    fn traced(event: SystemEvent, sequence: u64) -> Resolution {
        Resolution::Widget(WidgetEvent::CriticalAction(ActionTrace {
            node_id: "halt",
            requirement: "REQ-1",
            event,
            sequence,
        }))
    }

    #[test]
    fn only_an_emitted_critical_activation_advances_the_sequence() {
        let mut session = Session::new(screen(vec![
            critical("halt", BUTTON, "REQ-1", SystemEvent::TriggerHalt),
            button("button", rect(20, 0, 10, 10)),
        ]));
        let press = [down(2, 2), up(2, 2)];
        assert_eq!(session.run(&press), [traced(SystemEvent::TriggerHalt, 1)]);
        // An ordinary press yields its source and no trace; an abandoned critical one nothing.
        assert_eq!(session.run(&[down(22, 2), up(22, 2)]), [PRESSED]);
        assert_eq!(session.run(&[down(2, 2), up(22, 2)]), []);
        assert_eq!(session.run(&press), [traced(SystemEvent::TriggerHalt, 2)]);
        assert_eq!(
            session.run(&[down(2, 2), up(2, 2), down(2, 2), up(2, 2)]),
            [
                traced(SystemEvent::TriggerHalt, 3),
                traced(SystemEvent::TriggerHalt, 4)
            ]
        );
        session.resolver.critical_sequence = u64::MAX - 1;
        for _ in 0..2 {
            assert_eq!(
                session.run(&press),
                [traced(SystemEvent::TriggerHalt, u64::MAX)]
            );
        }
    }

    #[test]
    fn only_trigger_halt_controls_are_listed_as_needing_a_handler() {
        let screen = screen(vec![
            critical("note", BUTTON, "REQ-1", SystemEvent::NoOp),
            critical("halt", rect(20, 0, 10, 10), "REQ-1", SystemEvent::TriggerHalt),
        ]);
        assert_eq!(trigger_halt_nodes(screen).collect::<Vec<_>>(), ["halt"]);
    }

    #[test]
    fn the_queue_drops_the_newest_counts_saturating_and_merges_moves() {
        let mut queue = InputQueue::with_capacity(2);
        for x in 0..5 {
            assert!(queue.push(pointer(PointerKind::Move, x, 0)));
        }
        assert_eq!(queue.events(), [pointer(PointerKind::Move, 4, 0)]);
        assert!(queue.push(down(4, 0)));
        assert!(!queue.push(up(4, 0)));
        assert_eq!((queue.len(), queue.dropped_events()), (2, 1));
        assert!(queue.overflowed());
        queue.dropped = u32::MAX;
        assert!(!queue.push(up(4, 0)));
        assert_eq!(queue.dropped_events(), u32::MAX);
        // A Move merges only with an immediately preceding Move.
        let mut queue = InputQueue::new();
        for event in [
            pointer(PointerKind::Move, 1, 1),
            down(1, 1),
            pointer(PointerKind::Move, 2, 2),
        ] {
            queue.push(event);
        }
        assert_eq!(queue.len(), 3);
        assert_eq!(queue.capacity(), DEFAULT_FRAME_EVENT_CAPACITY);
        assert_eq!(InputQueue::with_capacity(0).capacity(), 1);
    }

    #[test]
    fn an_overflowed_batch_activates_nothing_and_the_next_one_is_normal() {
        // queue-overflow, queue-queued-activation-overflow, queue-reset
        for (capacity, batch) in [
            (1, vec![down(2, 2), up(2, 2)]),
            (2, vec![down(2, 2), up(2, 2), down(2, 2)]),
        ] {
            let mut session = Session::new(two_buttons());
            session.queue = InputQueue::with_capacity(capacity);
            assert_eq!(session.run(&batch), []);
            assert_eq!(session.resolver.latch.armed(), None);
            assert_eq!(session.queue.dropped_events(), 1);
            session.queue.capacity = 2;
            assert_eq!(session.run(&[up(2, 2)]), []);
            assert_eq!(session.run(&[down(2, 2), up(2, 2)]), [PRESSED]);
        }
        // A press armed by an earlier batch is cancelled too.
        let mut session = Session::new(two_buttons());
        session.queue = InputQueue::with_capacity(1);
        session.run(&[down(2, 2)]);
        assert_eq!(session.run(&[up(2, 2), up(2, 2)]), []);
    }

    fn two_inputs() -> &'static CompiledScreenPackage {
        screen(vec![
            input("first", "A", BUTTON),
            button("button", rect(20, 0, 10, 10)),
            input("second", "B", rect(40, 0, 10, 10)),
        ])
    }

    #[test]
    fn an_overflowed_batch_still_applies_focus_and_edits() {
        let mut session = Session::new(two_inputs());
        session.queue = InputQueue::with_capacity(2);
        let results = session.run(&[down(2, 2), InputEvent::Text('1'), InputEvent::Text('2')]);
        let mut expected = focused("A", 0).to_vec();
        expected.push(Resolution::Widget(WidgetEvent::CharTyped {
            source: "A",
            character: '1',
        }));
        assert_eq!(results, expected);
    }

    #[test]
    fn a_focus_loss_dropped_by_a_full_queue_still_blurs() {
        let mut session = Session::new(two_inputs());
        session.queue = InputQueue::with_capacity(1);
        let mut expected = focused("A", 0).to_vec();
        expected.push(BLURRED);
        assert_eq!(session.run(&[down(2, 2), SURFACE_LEAVE]), expected);
        assert_eq!(session.resolver.focused_node(), None);
        assert_eq!(session.run(&[InputEvent::Text('1')]), []);
        // It applies once.
        session.run(&[down(2, 2)]);
        assert_eq!(session.resolver.focused_node(), Some("first"));
    }

    #[test]
    fn focus_follows_press_traversal_and_loss() {
        let mut session = Session::new(two_inputs());
        session.content = 2;
        // Editing with no focus produces nothing.
        assert_eq!(
            session.run(&[InputEvent::Text('1'), key(KeyCode::DeleteBack)]),
            []
        );
        // focus-press, with the caret at the end (ADR-027 §6).
        assert_eq!(session.run(&[down(2, 2)]), focused("A", 2));
        assert_eq!(session.resolver.focused_node(), Some("first"));
        // focus-traversal: document order, wrapping, both ways; the button lies between.
        assert_eq!(session.run(&[key(KeyCode::FocusNext)]), [BLURRED]);
        assert_eq!(session.run(&[key(KeyCode::FocusNext)]), focused("B", 2));
        assert_eq!(session.run(&[key(KeyCode::FocusNext)]), focused("A", 2));
        assert_eq!(session.run(&[key(KeyCode::FocusPrev)]), focused("B", 2));
        assert_eq!(session.run(&[key(KeyCode::FocusPrev)]), [BLURRED]);
        assert_eq!(session.run(&[key(KeyCode::FocusPrev)]), focused("A", 2));
        // focus-loss-editing, focus-outside (a button is "elsewhere" too), Escape.
        for leave in [SURFACE_LEAVE, down(15, 15), down(22, 2), key(KeyCode::Cancel)] {
            session.run(&[down(2, 2)]);
            assert_eq!(session.run(&[leave]), [BLURRED]);
            assert_eq!(session.resolver.focused_node(), None);
        }
        // focus-initial: from nothing, Next takes the first and Prev the last.
        assert_eq!(session.run(&[key(KeyCode::FocusNext)]), focused("A", 2));
        session.run(&[SURFACE_LEAVE]);
        assert_eq!(session.run(&[key(KeyCode::FocusPrev)]), focused("B", 2));
    }

    #[test]
    fn pending_edits_survive_a_refocus_within_one_batch() {
        let mut session = Session::new(two_inputs());
        let results = session.run(&[
            down(2, 2),
            InputEvent::Text('1'),
            InputEvent::Text('2'),
            key(KeyCode::FocusNext),
            key(KeyCode::FocusNext),
            key(KeyCode::FocusPrev),
            key(KeyCode::FocusPrev),
            InputEvent::Text('3'),
            InputEvent::Text('4'),
            down(2, 2),
        ]);
        let typed = |character| {
            Resolution::Widget(WidgetEvent::CharTyped {
                source: "A",
                character,
            })
        };
        let mut expected = focused("A", 0).to_vec();
        expected.extend([typed('1'), typed('2')]);
        expected.push(BLURRED);
        expected.extend(focused("B", 0));
        expected.push(BLURRED);
        expected.extend(focused("A", 2));
        // The field holds three: the fourth is not emitted, and a re-press keeps the end.
        expected.push(typed('3'));
        expected.extend(focused("A", 3));
        assert_eq!(results, expected);
        // The next batch trusts the echo again.
        session.content = 1;
        assert_eq!(session.run(&[down(2, 2)]), focused("A", 1));
    }

    #[test]
    fn editing_is_bounded_by_length_and_the_accepted_set() {
        let mut session = Session::new(two_inputs());
        session.content = 2;
        session.run(&[down(2, 2)]);
        let widget = Resolution::Widget;
        assert_eq!(
            session.run(&[
                InputEvent::Text('x'),
                InputEvent::Text('1'),
                InputEvent::Text('2'),
                key(KeyCode::CaretLeft),
                key(KeyCode::DeleteForward),
                key(KeyCode::CaretHome),
                key(KeyCode::CaretRight),
                key(KeyCode::CaretEnd),
                key(KeyCode::DeleteBack),
                key(KeyCode::Commit),
            ]),
            [
                widget(WidgetEvent::CharTyped {
                    source: "A",
                    character: '1'
                }),
                widget(WidgetEvent::CaretMoved {
                    source: "A",
                    position: 2
                }),
                widget(WidgetEvent::Delete { source: "A" }),
                widget(WidgetEvent::CaretMoved {
                    source: "A",
                    position: 0
                }),
                widget(WidgetEvent::CaretMoved {
                    source: "A",
                    position: 1
                }),
                widget(WidgetEvent::CaretMoved {
                    source: "A",
                    position: 3
                }),
                widget(WidgetEvent::Backspace { source: "A" }),
                widget(WidgetEvent::TextCommitted { source: "A" }),
            ]
        );
        // The echo is authoritative.
        session.resolver.resync(&Fields(1));
        assert_eq!(session.resolver.caret(), 1);
    }

    const ENTER_DOWN: InputEvent = enter(KeyKind::Down, false, false);
    const ENTER_UP: InputEvent = enter(KeyKind::Up, false, false);
    /// The platform's auto-repeat of a held key.
    const ENTER_REPEAT: InputEvent = enter(KeyKind::Down, true, false);
    const fn enter(kind: KeyKind, repeat: bool, modified: bool) -> InputEvent {
        InputEvent::Key {
            kind,
            code: KeyCode::Commit,
            repeat,
            modified,
        }
    }
    const HALT: SystemEvent = SystemEvent::TriggerHalt;

    /// A halt first, an ordinary button, then a text field.
    fn controls() -> &'static CompiledScreenPackage {
        screen(vec![
            critical("halt", BUTTON, "REQ-1", HALT),
            label("caption", rect(10, 0, 10, 10)),
            button("button", rect(20, 0, 10, 10)),
            input("field", "A", rect(40, 0, 10, 10)),
        ])
    }

    #[test]
    fn focus_walks_buttons_and_fields_in_node_order_and_starts_nowhere() {
        let mut session = Session::new(controls());
        assert_eq!(session.resolver.focused_node(), None);
        // No initial focus: Enter reaches nothing, the halt included.
        assert_eq!(session.run(&[ENTER_DOWN, ENTER_UP]), []);
        assert_eq!(
            session.resolver.focus_order().collect::<Vec<_>>(),
            ["halt", "button", "field"]
        );
        for expected in ["halt", "button", "field", "halt"] {
            session.run(&[key(KeyCode::FocusNext)]);
            assert_eq!(session.resolver.focused_node(), Some(expected));
        }
        for expected in ["field", "button", "halt"] {
            session.run(&[key(KeyCode::FocusPrev)]);
            assert_eq!(session.resolver.focused_node(), Some(expected));
        }
        let mut backwards = Session::new(controls());
        backwards.run(&[key(KeyCode::FocusPrev)]);
        assert_eq!(backwards.resolver.focused_node(), Some("field"));
    }

    #[test]
    fn enter_activates_the_focused_button_on_release_with_the_pointers_trace() {
        let mut session = Session::new(controls());
        session.run(&[key(KeyCode::FocusNext)]);
        assert_eq!(session.run(&[ENTER_DOWN]), []);
        assert_eq!(session.resolver.pressed_node(session.screen), Some("halt"));
        assert_eq!(session.run(&[ENTER_UP]), [traced(HALT, 1)]);
        assert_eq!(session.resolver.pressed_node(session.screen), None);
        assert_eq!(session.resolver.focused_node(), Some("halt"));
        // One sequence for both ways of operating it.
        let mut by_pointer = Session::new(controls());
        assert_eq!(by_pointer.run(&[down(2, 2), up(2, 2)]), [traced(HALT, 1)]);
        assert_eq!(session.run(&[ENTER_DOWN, ENTER_UP]), [traced(HALT, 2)]);
        assert_eq!(session.run(&[down(2, 2), up(2, 2)]), [traced(HALT, 3)]);
        session.run(&[key(KeyCode::FocusNext), key(KeyCode::FocusNext)]);
        assert_eq!(session.run(&[ENTER_DOWN, ENTER_UP]), [PRESSED]);
        // A release with no press does nothing.
        assert_eq!(session.run(&[ENTER_UP]), []);
    }

    #[test]
    fn a_held_enter_activates_once_and_never_the_control_focus_moves_to() {
        let mut session = Session::new(controls());
        session.run(&[key(KeyCode::FocusNext)]);
        // Repeated downs without a release are one press.
        assert_eq!(
            session.run(&[ENTER_DOWN, ENTER_REPEAT, ENTER_REPEAT, ENTER_UP]),
            [traced(HALT, 1)]
        );
        // Held across a focus change: neither control is activated.
        assert_eq!(
            session.run(&[ENTER_DOWN, key(KeyCode::FocusNext), ENTER_REPEAT, ENTER_UP]),
            []
        );
        // Held in a text field, then moved onto a button.
        let mut typing = Session::new(controls());
        typing.run(&[down(42, 2)]);
        let results = typing.run(&[ENTER_DOWN, key(KeyCode::FocusPrev), ENTER_REPEAT, ENTER_UP]);
        assert_eq!(
            results,
            [
                Resolution::Widget(WidgetEvent::TextCommitted { source: "A" }),
                BLURRED
            ]
        );
    }

    #[test]
    fn typing_in_a_field_activates_nothing() {
        let mut session = Session::new(controls());
        session.run(&[down(42, 2)]);
        let committed = Resolution::Widget(WidgetEvent::TextCommitted { source: "A" });
        assert_eq!(
            session.run(&[InputEvent::Text(' '), ENTER_DOWN, ENTER_UP, ENTER_DOWN, ENTER_UP]),
            [committed, committed]
        );
        // Nor does Space on a focused button.
        session.run(&[key(KeyCode::FocusPrev)]);
        assert_eq!(session.resolver.focused_node(), Some("button"));
        assert_eq!(session.run(&[InputEvent::Text(' ')]), []);
    }

    #[test]
    fn every_cancellation_of_a_pointer_press_cancels_a_key_press() {
        for cause in [
            key(KeyCode::FocusNext),
            key(KeyCode::FocusPrev),
            key(KeyCode::Cancel),
            SURFACE_LEAVE,
            pointer(PointerKind::Cancel, 0, 0),
            down(15, 15),
            down(2, 2),
            InputEvent::Focus {
                kind: FocusKind::Leave,
                node: Some("halt"),
            },
        ] {
            let mut session = Session::new(controls());
            session.run(&[key(KeyCode::FocusNext), ENTER_DOWN]);
            let activated = session.run(&[cause, ENTER_UP]).iter().any(|result| {
                matches!(result, Resolution::Widget(WidgetEvent::CriticalAction(_)))
            });
            assert!(!activated, "{cause:?}");
        }
        // A pointer release does not complete a key press, nor Enter a pointer press.
        let mut session = Session::new(controls());
        session.run(&[key(KeyCode::FocusNext), ENTER_DOWN]);
        assert_eq!(session.run(&[up(2, 2)]), []);
        // It cleared the key arm, as every release does (K02).
        assert_eq!(session.resolver.pressed_node(session.screen), None);
        assert_eq!(session.run(&[ENTER_UP]), []);
        let mut session = Session::new(controls());
        assert_eq!(session.run(&[down(2, 2), ENTER_DOWN, ENTER_UP]), []);
        assert_eq!(session.run(&[up(2, 2)]), [traced(HALT, 1)]);
        // A pointer press anywhere drops the button's focus.
        session.run(&[key(KeyCode::FocusNext), down(15, 15)]);
        assert_eq!(session.resolver.focused_node(), None);
    }

    #[test]
    fn a_repeat_or_a_modified_enter_never_arms_and_a_modified_release_spends_the_arm() {
        const MODIFIED_DOWN: InputEvent = enter(KeyKind::Down, false, true);
        const MODIFIED_UP: InputEvent = enter(KeyKind::Up, false, true);
        let mut session = Session::new(controls());
        session.run(&[key(KeyCode::FocusNext)]);
        // Nothing arms from a repeat or a modifier, so the release finds nothing.
        assert_eq!(session.run(&[ENTER_REPEAT, ENTER_UP]), []);
        assert_eq!(session.run(&[MODIFIED_DOWN, ENTER_UP]), []);
        assert_eq!(session.resolver.pressed_node(session.screen), None);
        // A modifier at the release withholds the activation and ends the press: the plain
        // release that follows finds no arm.
        assert_eq!(session.run(&[ENTER_DOWN, MODIFIED_UP, ENTER_UP]), []);
        // A modifier on the way down and up withholds it too.
        assert_eq!(session.run(&[MODIFIED_DOWN, MODIFIED_UP]), []);
        assert_eq!(session.run(&[ENTER_DOWN, ENTER_UP]), [traced(HALT, 1)]);
        // A text field takes a commit on the way down, once, and only from a plain press.
        let mut typing = Session::new(controls());
        typing.run(&[down(42, 2)]);
        let committed = Resolution::Widget(WidgetEvent::TextCommitted { source: "A" });
        assert_eq!(typing.run(&[ENTER_REPEAT]), []);
        assert_eq!(typing.run(&[MODIFIED_DOWN, MODIFIED_UP]), []);
        assert_eq!(typing.run(&[ENTER_DOWN]), [committed]);
        assert_eq!(typing.run(&[ENTER_REPEAT, ENTER_UP]), []);
    }

    #[test]
    fn an_overflow_suppresses_a_commit_as_it_suppresses_an_activation() {
        let mut typing = Session::new(controls());
        typing.run(&[down(42, 2)]);
        typing.queue = InputQueue::with_capacity(1);
        // The press is accepted, the release is not: the batch is suppressed (I04).
        assert_eq!(typing.run(&[ENTER_DOWN, ENTER_UP]), []);
        let committed = Resolution::Widget(WidgetEvent::TextCommitted { source: "A" });
        assert_eq!(typing.run(&[ENTER_DOWN]), [committed]);
    }

    #[test]
    fn an_overflow_suppresses_a_key_activation_and_a_lost_focus_forgets_the_held_key() {
        let mut session = Session::new(controls());
        session.run(&[key(KeyCode::FocusNext)]);
        session.queue = InputQueue::with_capacity(2);
        assert_eq!(session.run(&[ENTER_DOWN, ENTER_UP, ENTER_DOWN]), []);
        assert_eq!(session.run(&[ENTER_UP]), []);
        assert_eq!(session.run(&[ENTER_DOWN, ENTER_UP]), [traced(HALT, 1)]);
        // The release is lost with the window focus; the next press still works.
        session.run(&[ENTER_DOWN, SURFACE_LEAVE]);
        assert_eq!(session.resolver.focused_node(), None);
        session.run(&[key(KeyCode::FocusNext)]);
        assert_eq!(session.run(&[ENTER_DOWN, ENTER_UP]), [traced(HALT, 2)]);
    }

    #[test]
    fn a_release_dropped_by_a_full_queue_does_not_swallow_the_next_press() {
        let mut session = Session::new(controls());
        session.run(&[key(KeyCode::FocusNext)]);
        session.queue = InputQueue::with_capacity(1);
        assert_eq!(session.run(&[ENTER_DOWN, ENTER_UP]), []);
        session.queue = InputQueue::new();
        assert_eq!(session.run(&[ENTER_DOWN, ENTER_UP]), [traced(HALT, 1)]);
        // A release dropped without any press stays harmless.
        session.queue = InputQueue::with_capacity(1);
        assert_eq!(session.run(&[ENTER_DOWN, SURFACE_LEAVE, ENTER_UP]), []);
    }

    #[test]
    fn the_keyboard_reaches_exactly_the_controls_the_pointer_reaches() {
        let screen = screen(vec![
            button("covered", BUTTON),
            panel("cover", BUTTON),
            button("partly", rect(20, 0, 10, 10)),
            // Covers all but the bottom-right pixel of "partly".
            panel("over-top", rect(20, 0, 10, 9)),
            panel("over-left", rect(20, 9, 9, 1)),
            button("empty", rect(40, 0, 0, 10)),
        ]);
        let mut session = Session::new(screen);
        assert_eq!(session.resolver.focus_order().collect::<Vec<_>>(), ["partly"]);
        assert_eq!(target_id(screen, 29, 9), Some("partly"));
        assert_eq!(
            session.run(&[key(KeyCode::FocusNext), ENTER_DOWN, ENTER_UP]),
            [PRESSED]
        );
    }

    #[test]
    fn an_untraced_critical_control_refuses_enter_as_it_refuses_a_press() {
        let mut session = Session::new(screen(vec![critical("halt", BUTTON, "", HALT)]));
        let refused = Resolution::Refused {
            x: 0,
            y: 0,
            error: PressError::UntracedCriticalControl,
        };
        assert_eq!(
            session.run(&[key(KeyCode::FocusNext), ENTER_DOWN, ENTER_UP]),
            [refused]
        );
    }
}
