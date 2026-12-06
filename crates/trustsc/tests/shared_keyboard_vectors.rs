//! The 32 `keyboard-*` vectors of MEDUI-PROFILE-KEYBOARD version 1 (MEDUI-DEC-017), at the pinned
//! MedUI checkout, run against `InputResolver` (#241, #249).
//!
//! TrustSC does NOT claim the profile in `medui-conformance.toml`: that is the maintainer's
//! decision, and the profile also requires MEDUI-PROFILE-INTERACTION, whose vectors have no
//! adapter yet (#241). This test only observes the keyboard rules.
//!
//! The vectors describe a logical scene; the resolver takes a compiled screen and platform
//! events. The mapping, in one place:
//!
//! - `nodes` become a compiled screen in the listed order. An ineligible node has no counterpart
//!   in a compiled screen (eligibility is not a package property), so it becomes a `Panel` of
//!   the same rectangle: it occludes input and is no target, which is what ineligible means to
//!   I02.
//! - `focused` is reached by `FocusNext` presses before the vector's events, outside the batch.
//! - `press`/`release` are pointer Down/Up, `cancel` a pointer Cancel, `focus-loss` the surface
//!   focus Leave, `focus-next` the key `FocusNext`, `Enter` the key `Commit`.
//! - `remove` and `eligibility` are logical scene changes, which a compiled screen cannot have.
//!   The nearest event TrustSC has is the node-level focus Leave, which clears the arm and the
//!   focus of that node; the two vectors that use them are run that way and listed in
//!   `SCENE_CHANGES` so the substitution stays visible.
//! - `Space` is the text scalar ' ' (what the adapter queues for it).
//! - `modifiers` set `modified`; `repeat` sets `repeat`. Clips equal the surface in every vector
//!   and are not modelled.
//! - `selection` has no counterpart (the text model has a caret and no selection, and focusing a
//!   field puts the caret at the end, ADR-027), so `caret` and `selection` are not judged;
//!   `text` is.

use std::{fs, path::Path};

use trustsc::{
    ButtonSpec, CompiledNode, CompiledNodeKind, CompiledScreenPackage, CriticalButtonSpec,
    FocusKind, InputEvent, InputQueue, InputResolver, KeyCode, KeyKind, LabelSpec, LayoutKind,
    LayoutSpec, PanelSpec, PointerKind, Rect, Resolution, SystemEvent, TextFields, TextInputSpec,
    WidgetEvent,
};
use trustsc_conformance_support::{
    Json, Manifest, assert_checkout_matches, conformance_root, repo_root, validate,
};

const VECTORS: usize = 32;

/// The vectors that use `remove` or `eligibility`.
const SCENE_CHANGES: &[&str] = &["keyboard-eligibility", "keyboard-removed"];

struct Fields<'a>(&'a str);

impl TextFields for Fields<'_> {
    fn content_len(&self, _source: &str) -> u16 {
        self.0.chars().count() as u16
    }

    fn accepts(&self, _node_id: &str, _character: char) -> bool {
        true
    }
}

fn leak(text: &str) -> &'static str {
    Box::leak(text.to_string().into_boxed_str())
}

fn rect_of(path: &Path, value: &Json) -> Rect {
    let parts: Vec<i64> = value.array(path).iter().map(|part| part.integer(path)).collect();
    assert_eq!(parts.len(), 4, "{}: a rectangle has four members", path.display());
    Rect {
        x: parts[0] as i32,
        y: parts[1] as i32,
        width: parts[2] as u32,
        height: parts[3] as u32,
    }
}

fn node_of(path: &Path, node: &Json) -> CompiledNode {
    let id = leak(node.get(path, "id").string(path));
    let bounds = rect_of(path, node.get(path, "rect"));
    let eligible = node.get(path, "eligible").boolean(path);
    let component = node.get(path, "component").string(path);
    let kind = match (component, eligible) {
        (_, false) => CompiledNodeKind::Panel(PanelSpec { color_token: "token" }),
        ("Button", true) => CompiledNodeKind::Button(ButtonSpec {
            text_key: "key",
            color_token: "token",
            source: leak(node.get(path, "source").string(path)),
            requirement_id: None,
        }),
        ("CriticalButton", true) => CompiledNodeKind::CriticalButton(CriticalButtonSpec {
            requirement_id: leak(node.get(path, "requirement").string(path)),
            text_key: "key",
            color_token: "token",
            on_press: match node.get(path, "action").string(path) {
                "TriggerHalt" => SystemEvent::TriggerHalt,
                "NoOp" => SystemEvent::NoOp,
                other => panic!("{}: action {other}", path.display()),
            },
        }),
        ("TextInput", true) => CompiledNodeKind::TextInput(TextInputSpec {
            source: leak(node.get(path, "source").string(path)),
            max_length: 16,
            glyph_set_id: "set",
            color_token: "token",
            requirement_id: None,
        }),
        ("Label", true) => CompiledNodeKind::Label(LabelSpec {
            text_key: "key",
            color_token: "token",
        }),
        (other, _) => panic!("{}: component {other}", path.display()),
    };
    CompiledNode { id, bounds, kind }
}

fn key(code: KeyCode, repeat: bool, modified: bool) -> InputEvent {
    InputEvent::Key {
        kind: KeyKind::Down,
        code,
        repeat,
        modified,
    }
}

/// One accepted-or-dropped queue event for one vector event; `None` for a key that does nothing
/// in a queue (the release of Space).
fn event_of(path: &Path, event: &Json, nodes: &'static [CompiledNode]) -> Option<InputEvent> {
    let modified = event
        .optional("modifiers")
        .is_some_and(|modifiers| !modifiers.array(path).is_empty());
    let repeat = event.optional("repeat").is_some_and(|repeat| repeat.boolean(path));
    let node = |id: &str| nodes.iter().find(|node| node.id == id).map(|node| node.id);
    let point = || {
        let parts: Vec<i64> = event.get(path, "point").array(path).iter().map(|p| p.integer(path)).collect();
        (parts[0] as i32, parts[1] as i32)
    };
    Some(match event.get(path, "type").string(path) {
        "key-down" | "key-up" => {
            let kind = if event.get(path, "type").string(path) == "key-down" {
                KeyKind::Down
            } else {
                KeyKind::Up
            };
            match event.get(path, "key").string(path) {
                "Enter" => InputEvent::Key {
                    kind,
                    code: KeyCode::Commit,
                    repeat,
                    modified,
                },
                "Space" if kind == KeyKind::Down => InputEvent::Text(' '),
                "Space" => return None,
                other => panic!("{}: key {other}", path.display()),
            }
        }
        "focus-next" => key(KeyCode::FocusNext, false, false),
        "press" | "release" => {
            let (x, y) = point();
            let kind = if event.get(path, "type").string(path) == "press" {
                PointerKind::Down
            } else {
                PointerKind::Up
            };
            InputEvent::Pointer { kind, x, y }
        }
        "cancel" => InputEvent::Pointer {
            kind: PointerKind::Cancel,
            x: 0,
            y: 0,
        },
        "focus-loss" => InputEvent::Focus {
            kind: FocusKind::Leave,
            node: None,
        },
        "remove" | "eligibility" => InputEvent::Focus {
            kind: FocusKind::Leave,
            node: Some(node(event.get(path, "node").string(path)).expect("a listed node")),
        },
        other => panic!("{}: event type {other}", path.display()),
    })
}

fn describe(
    path: &Path,
    nodes: &'static [CompiledNode],
    resolution: Resolution,
) -> Option<String> {
    let widget = match resolution {
        Resolution::Widget(widget) => widget,
        Resolution::Refused { error, .. } => panic!("{}: refused {error:?}", path.display()),
    };
    let node_of = |source: &str| {
        nodes
            .iter()
            .find(|node| match node.kind {
                CompiledNodeKind::Button(spec) => spec.source == source,
                CompiledNodeKind::TextInput(spec) => spec.source == source,
                _ => false,
            })
            .expect("a node of that source")
            .id
    };
    match widget {
        WidgetEvent::ButtonPressed { source } => {
            Some(format!("source {} {source}", node_of(source)))
        }
        WidgetEvent::CriticalAction(trace) => Some(format!(
            "action {} {:?} {}",
            trace.node_id, trace.event, trace.requirement
        )),
        WidgetEvent::TextCommitted { source } => {
            Some(format!("commit {} {source}", node_of(source)))
        }
        // Focus is observed through `focused`, and the caret is not judged.
        WidgetEvent::FocusChanged { .. } | WidgetEvent::CaretMoved { .. } => None,
        other => panic!("{}: unexpected {other:?}", path.display()),
    }
}

fn expected_output(path: &Path, output: &Json) -> String {
    let field = |name: &str| output.get(path, name).string(path).to_string();
    match output.get(path, "kind").string(path) {
        "source" => format!("source {} {}", field("node"), field("source")),
        "commit" => format!("commit {} {}", field("node"), field("source")),
        "action" => format!(
            "action {} {} {}",
            field("node"),
            field("action"),
            field("requirement")
        ),
        other => panic!("{}: output kind {other}", path.display()),
    }
}

fn run(path: &Path, case: &Json) {
    let name = path.file_stem().unwrap().to_str().unwrap();
    let inputs = case.get(path, "inputs");
    assert_eq!(inputs.get(path, "operation").string(path), "events", "{name}");
    let surface: Vec<i64> = inputs.get(path, "surface").array(path).iter().map(|v| v.integer(path)).collect();
    let nodes: &'static [CompiledNode] = inputs
        .get(path, "nodes")
        .array(path)
        .iter()
        .map(|node| {
            let clip = rect_of(path, node.get(path, "clip"));
            assert_eq!(
                (clip.x, clip.y, i64::from(clip.width), i64::from(clip.height)),
                (0, 0, surface[0], surface[1]),
                "{name}: clips are the surface"
            );
            node_of(path, node)
        })
        .collect::<Vec<_>>()
        .leak();
    let screen: &'static CompiledScreenPackage = Box::leak(Box::new(CompiledScreenPackage {
        screen_id: "Keyboard",
        layout: LayoutSpec {
            kind: LayoutKind::Vertical,
            spacing: 0,
            padding: 0,
        },
        nodes,
        golden_references: &[],
        approved_text_packages: &[],
        approved_font_packages: &[],
        approved_image_packages: &[],
    }));
    let text = inputs.optional("text").map_or("", |text| text.string(path));
    let fields = Fields(text);
    let mut resolver = InputResolver::new(screen);

    // The initial focus, reached the way a keyboard reaches it.
    if let Some(target) = inputs.optional("focused") {
        let target = target.string(path);
        let mut setup = InputQueue::with_capacity(64);
        for _ in 0..nodes.len() {
            if resolver.focused_node() == Some(target) {
                break;
            }
            assert!(setup.push(key(KeyCode::FocusNext, false, false)));
            resolver.resolve(&mut setup, screen, &fields, |_| {});
        }
        assert_eq!(resolver.focused_node(), Some(target), "{name}: reachable initial focus");
    }

    let capacity = inputs
        .optional("capacity")
        .map_or(64, |capacity| capacity.integer(path) as usize);
    let mut queue = InputQueue::with_capacity(capacity);
    for event in inputs.get(path, "events").array(path) {
        if let Some(event) = event_of(path, event, nodes) {
            queue.push(event);
        }
    }
    let mut outputs = Vec::new();
    resolver.resolve(&mut queue, screen, &fields, |resolution| {
        outputs.extend(describe(path, nodes, resolution));
    });

    let expected = case.get(path, "expected");
    let wanted: Vec<String> = expected
        .get(path, "outputs")
        .array(path)
        .iter()
        .map(|output| expected_output(path, output))
        .collect();
    assert_eq!(outputs, wanted, "{name}: outputs");
    let focused = match expected.get(path, "focused") {
        Json::Null => None,
        id => Some(id.string(path)),
    };
    assert_eq!(resolver.focused_node(), focused, "{name}: focused");
    let armed = match expected.get(path, "armed") {
        Json::Null => None,
        id => Some(id.string(path)),
    };
    assert_eq!(resolver.pressed_node(screen), armed, "{name}: armed");
    // The resolver holds no text: editing is the application's. A commit leaves it alone.
    if let Some(wanted) = expected.optional("text") {
        assert_eq!(wanted.string(path), text, "{name}: text");
    }
}

#[test]
fn every_pinned_keyboard_vector_passes() {
    let Some(root) = conformance_root() else { return };
    assert_checkout_matches(&root, &Manifest::read(&repo_root().join("medui-conformance.toml")).commit);
    let schema = Json::read(&root.join("schemas").join("profile-case.schema.json"));
    let directory = root.join("conformance").join("profiles");
    let mut paths: Vec<_> = fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("{} should list: {error}", directory.display()))
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("keyboard-") && name.ends_with(".json"))
        })
        .collect();
    paths.sort();
    for path in &paths {
        let case = Json::read(path);
        assert_eq!(validate(&case, &schema), [""; 0], "{}", path.display());
        run(path, &case);
    }
    assert_eq!(paths.len(), VECTORS, "keyboard vectors in the pinned checkout");
    println!(
        "MedUI keyboard vectors: {VECTORS} of {VECTORS} agree ({} through the node-level focus \
         Leave, no profile claimed)",
        SCENE_CHANGES.len()
    );
}
