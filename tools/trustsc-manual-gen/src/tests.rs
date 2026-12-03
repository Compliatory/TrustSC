use std::path::PathBuf;

use super::*;

const MANUAL: &str = r#"
[locales.en-US]
title = "Title"
intro = "Intro."
states_heading = "States:"

[[section]]
id = "overview"
capture = "base"
callouts = ["status"]

[section.text.en-US]
heading = "Overview"
body = "Body."

[section.text.en-US.callouts]
status = "Shows the device state."
"#;

const INDEX: &str = r#"{
  "schema_version": 1,
  "index_kind": "trustsc-manual-capture",
  "software_item": "item",
  "screen_id": "Screen",
  "locale": "en-US",
  "surface_width": 40,
  "surface_height": 30,
  "backend_id": "lavapipe",
  "nodes": [
    {"id": "status", "bounds": {"x": 2, "y": 2, "width": 20, "height": 10},
     "label": "A*B", "state_labels": ["OK", "FAULT"], "requirement_id": null}
  ],
  "captures": [{"file": "base.ppm", "scenario_id": null, "label": null}]
}"#;

struct Workspace(PathBuf);

impl Workspace {
    fn new(name: &str, manual: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "trustsc-manual-gen-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let captures = root.join("captures").join("en-US");
        fs::create_dir_all(&captures).expect("temp dir");
        fs::write(root.join("manual.toml"), manual).expect("manual");
        fs::write(captures.join("capture-index.json"), INDEX).expect("index");
        let mut ppm = b"P6\n40 30\n255\n".to_vec();
        ppm.extend(std::iter::repeat_n(128u8, 40 * 30 * 3));
        fs::write(captures.join("base.ppm"), ppm).expect("ppm");
        Self(root)
    }

    fn generate(&self) -> Result<Summary, String> {
        generate(
            &self.0.join("manual.toml"),
            &self.0.join("captures"),
            &self.0.join("out"),
        )
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn generates_a_deterministic_manual_and_removes_orphan_images() {
    let workspace = Workspace::new("ok", MANUAL);
    let summary = workspace.generate().expect("generates");
    assert_eq!(
        summary,
        Summary {
            locales: 1,
            sections: 1,
            images: 1
        }
    );
    let out = workspace.0.join("out").join("en-US");
    let markdown = fs::read_to_string(out.join("manual.md")).expect("markdown");
    assert!(markdown.contains("## Overview"));
    assert!(markdown.contains("![Overview](images/overview.png)"));
    assert!(markdown.contains(
        "1. **A\\*B** — Shows the device state. States: **OK**, **FAULT**."
    ));
    let first = fs::read(out.join("images/overview.png")).expect("png");

    // A renamed section orphans its old image; a file the generator never wrote must survive.
    fs::write(out.join("images/mine.png"), b"mine").expect("foreign image");
    let renamed = MANUAL.replace("id = \"overview\"", "id = \"renamed\"");
    fs::write(workspace.0.join("manual.toml"), renamed).expect("manual");
    workspace.generate().expect("generates renamed");
    assert!(!out.join("images/overview.png").exists());
    assert!(out.join("images/mine.png").exists());

    fs::write(workspace.0.join("manual.toml"), MANUAL).expect("manual");
    workspace.generate().expect("generates again");
    assert!(!out.join("images/renamed.png").exists());
    assert_eq!(fs::read(out.join("images/overview.png")).expect("png"), first);
}

#[test]
fn removes_the_manual_of_a_locale_no_longer_declared_and_nothing_else() {
    let workspace = Workspace::new("dropped", MANUAL);
    let out = workspace.0.join("out");
    let dropped = out.join("de-DE");
    let foreign = out.join("notes");
    fs::create_dir_all(dropped.join("images")).expect("dirs");
    fs::create_dir_all(&foreign).expect("dirs");
    fs::write(
        dropped.join("manual.md"),
        format!("{GENERATED_MARKER}\n![Old](images/old.png)\n"),
    )
    .expect("old manual");
    fs::write(dropped.join("images/old.png"), b"old").expect("old image");
    fs::write(foreign.join("manual.md"), "hand written").expect("foreign");

    workspace.generate().expect("generates");

    assert!(!dropped.exists());
    assert!(foreign.join("manual.md").exists());
    assert!(out.join("en-US/manual.md").exists());
}

fn failure(name: &str, manual: &str) -> String {
    let workspace = Workspace::new(name, manual);
    let error = workspace.generate().expect_err("must fail");
    assert!(!workspace.0.join("out").exists(), "a failed run writes nothing");
    error
}

#[test]
fn rejects_unknown_nodes_and_captures() {
    let unknown_node = MANUAL.replace("[\"status\"]", "[\"ghost\"]").replace(
        "status = \"Shows",
        "ghost = \"Shows",
    );
    assert!(failure("node", &unknown_node).contains("unknown node 'ghost'"));
    let unknown_capture = MANUAL.replace("capture = \"base\"", "capture = \"flow/typed\"");
    assert!(failure("capture", &unknown_capture).contains("flow/typed"));
}

#[test]
fn rejects_missing_prose_and_uncovered_locales() {
    let undescribed = MANUAL.replace("status = \"Shows the device state.\"", "");
    assert!(failure("prose", &undescribed).contains("exactly the callouts"));
    let other_locale = MANUAL.replace("en-US", "fr-FR");
    assert!(failure("locale", &other_locale).contains("does not declare it"));
}

#[test]
fn rejects_a_section_id_that_would_escape_the_image_directory() {
    let escaping = MANUAL.replace("id = \"overview\"", "id = \"../overview\"");
    assert!(failure("escape", &escaping).contains("must be unique"));
}

#[test]
fn a_downscaled_region_covers_every_pixel_the_node_touches() {
    let bounds = Bounds { x: 3, y: 4, width: 4, height: 1 };
    let region = scaled_region(&bounds, 2);
    assert_eq!((region.x, region.width), (1, 3));
    assert_eq!((region.y, region.height), (2, 1));
}
