//! The native-reader review sheets (docs/verification/locale-review) must list exactly the strings
//! of their locale, as the sources have them now, and hold only complete verdicts.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value as Json;
use toml::Table;

const SOURCE_LOCALE: &str = "en-US";
const REVIEWED_LOCALES: [&str; 2] = ["vi-VN", "ru-RU"];
/// The lines of an on-screen entry that are derived from the sources.
const FACTS: [&str; 5] = [
    "en-US source",
    "Current",
    "Line breaking",
    "On screen",
    "Layout id",
];

/// Entry id to its `- Field: value` lines, in order.
type Entries = BTreeMap<String, Vec<(String, String)>>;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn table(path: &str) -> Table {
    read(&repo().join(path)).parse().expect(path)
}

fn text(value: &toml::Value) -> &str {
    value.as_str().expect("a TOML string")
}

/// The `--dump-ir` of every example screen, by example directory.
fn screens() -> Vec<(String, Json)> {
    let mut sources = Vec::new();
    for example in fs::read_dir(repo().join("examples")).expect("examples") {
        let example = example.expect("examples entry").path();
        for file in fs::read_dir(&example).expect("example directory") {
            let file = file.expect("example entry").path();
            if file.extension().is_some_and(|ext| ext == "medui") {
                let name = example.file_name().expect("name").to_string_lossy().into();
                sources.push((name, file));
            }
        }
    }
    sources.sort();
    sources
        .into_iter()
        .map(|(name, file): (String, PathBuf)| {
            let output = Command::new(env!("CARGO_BIN_EXE_trustsc-medui-check"))
                .arg("--dump-ir")
                .arg(&file)
                .output()
                .expect("run trustsc-medui-check");
            assert!(
                output.status.success(),
                "{} does not compile",
                file.display()
            );
            (
                name,
                serde_json::from_slice(&output.stdout).expect("IR JSON"),
            )
        })
        .collect()
}

fn field(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// A short name (32-bit FNV-1a) for the line breaking and screen positions of an entry, which a
/// reviewer copies so that a verdict does not outlive the layout it was given for.
fn layout_id(layout: &[(String, String)]) -> String {
    let joined: Vec<String> = layout
        .iter()
        .map(|(key, value)| format!("- {key}: {value}"))
        .collect();
    let hash = joined
        .join("\n")
        .bytes()
        .fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        });
    format!("{hash:08x}")
}

/// What each sheet must say, entry by entry.
fn expected(locale: &str, recipe: &Table, manual: &Table, screens: &[(String, Json)]) -> Entries {
    let mut strings = BTreeMap::new();
    for entry in recipe["approved_strings"].as_array().expect("strings") {
        strings.insert(
            (text(&entry["id"]), text(&entry["locale"])),
            text(&entry["value"]),
        );
    }
    let wrap = &recipe["wrap"];
    let wrapped: BTreeMap<&str, i64> = wrap["keys"]
        .as_array()
        .expect("wrap keys")
        .iter()
        .zip(wrap["maxWidths"].as_array().expect("wrap widths"))
        .map(|(key, width)| (text(key), width.as_integer().expect("width")))
        .collect();

    let mut entries = Entries::new();
    for ((key, _), current) in strings.iter().filter(|((_, l), _)| *l == locale) {
        let mut facts = vec![
            field("en-US source", strings[&(*key, SOURCE_LOCALE)]),
            field("Current", *current),
            field(
                "Line breaking",
                match wrapped.get(key) {
                    Some(width) => format!("wrapped at {width} px"),
                    None => "single line".to_string(),
                },
            ),
        ];
        let before = facts.len();
        for (example, ir) in screens {
            for budget in ir["textBudgets"].as_array().expect("budgets") {
                if budget["textKey"].as_str() != Some(key) {
                    continue;
                }
                let node = ir["nodes"]
                    .as_array()
                    .expect("nodes")
                    .iter()
                    .find(|node| node["id"] == budget["nodeId"])
                    .expect("budget node");
                let measure = budget["locales"]
                    .as_array()
                    .expect("locales")
                    .iter()
                    .find(|measure| measure["locale"].as_str() == Some(locale))
                    .expect("locale measure");
                facts.push(field(
                    "On screen",
                    format!(
                        "{example} `{}` ({}), box {}x{} px, current text {} px on {} line(s)",
                        node["id"].as_str().expect("id"),
                        node["kind"].as_str().expect("kind"),
                        node["bounds"]["width"],
                        node["bounds"]["height"],
                        measure["width"],
                        measure["lines"],
                    ),
                ));
            }
        }
        if facts.len() == before {
            facts.push(field("On screen", "none"));
        }
        facts.push(field("Layout id", layout_id(&facts[2..])));
        entries.insert((*key).to_string(), facts);
    }

    let mut add = |key: String, source: &toml::Value, current: &toml::Value| {
        entries.insert(
            format!("manual:{key}"),
            vec![
                field("en-US source", text(source)),
                field("Current", text(current)),
                field("Layout id", "none"),
            ],
        );
    };
    let (source, current) = (
        &manual["locales"][SOURCE_LOCALE],
        &manual["locales"][locale],
    );
    for key in current.as_table().expect("manual locale").keys() {
        add(key.clone(), &source[key], &current[key]);
    }
    for section in manual["section"].as_array().expect("sections") {
        let id = text(&section["id"]);
        let (source, current) = (&section["text"][SOURCE_LOCALE], &section["text"][locale]);
        for (key, value) in current.as_table().expect("section text") {
            if let Some(callouts) = value.as_table() {
                for (node, line) in callouts {
                    add(
                        format!("section.{id}.callouts.{node}"),
                        &source[key][node],
                        line,
                    );
                }
            } else {
                add(format!("section.{id}.{key}"), &source[key], value);
            }
        }
    }
    entries
}

/// The `### `id`` entries of a sheet.
fn parse(sheet: &str) -> Entries {
    let mut entries = Entries::new();
    let mut current: Option<String> = None;
    for line in sheet.lines() {
        if let Some(heading) = line.strip_prefix("### `") {
            let id = heading
                .strip_suffix('`')
                .expect("entry heading")
                .to_string();
            assert!(
                entries.insert(id.clone(), Vec::new()).is_none(),
                "{id} is listed twice"
            );
            current = Some(id);
        } else if line.starts_with("## ") {
            current = None;
        } else if let (Some(id), Some(item)) = (&current, line.strip_prefix("- ")) {
            let (key, value) = item.split_once(':').expect("`- Field: value`");
            entries
                .get_mut(id)
                .expect("entry")
                .push(field(key, value.strip_prefix(' ').unwrap_or(value)));
        }
    }
    entries
}

fn is_date(value: &str) -> bool {
    value.len() == 10
        && value.bytes().enumerate().all(|(index, byte)| match index {
            4 | 7 => byte == b'-',
            _ => byte.is_ascii_digit(),
        })
}

/// Why the review fields of an entry are not acceptable, if they are not.
fn review_problem(fields: &[(String, String)]) -> Option<&'static str> {
    let get = |name: &str| -> Option<&str> {
        let mut found = fields.iter().filter(|(key, _)| key == name);
        let value = found.next()?.1.trim();
        found.next().is_none().then_some(value)
    };
    let (
        Some(verdict),
        Some(source),
        Some(reviewed),
        Some(layout),
        Some(correction),
        Some(reviewer),
        Some(date),
        Some(_),
    ) = (
        get("Verdict"),
        get("Reviewed source"),
        get("Reviewed text"),
        get("Reviewed layout id"),
        get("Proposed correction"),
        get("Reviewer"),
        get("Date"),
        get("Comment"),
    )
    else {
        return Some("each review field must appear exactly once");
    };
    if verdict.is_empty() {
        let blank = source.is_empty()
            && reviewed.is_empty()
            && layout.is_empty()
            && reviewer.is_empty()
            && date.is_empty();
        return (!blank).then_some("review fields are filled without a verdict");
    }
    if source.is_empty()
        || reviewed.is_empty()
        || layout.is_empty()
        || reviewer.is_empty()
        || !is_date(date)
    {
        return Some(
            "a verdict needs the reviewed source, text and layout id, a reviewer and a YYYY-MM-DD date",
        );
    }
    match verdict {
        "accept" if get("en-US source") != Some(source) => {
            Some("accepted source is not the current source: it must be reviewed again")
        }
        "accept" if get("Current") != Some(reviewed) => {
            Some("accepted text is not the current text: it must be reviewed again")
        }
        "accept" if get("Layout id") != Some(layout) => {
            Some("accepted layout is not the current layout: it must be reviewed again")
        }
        "accept" => None,
        "reject" if correction.is_empty() => Some("a rejection needs a proposed correction"),
        "reject" => None,
        _ => Some("the verdict must be `accept` or `reject`"),
    }
}

#[test]
fn review_sheets_match_the_sources() {
    let recipe = table("tools/trustsc-font-baker/fixtures/roboto-demo.toml");
    let manual = table("examples/class_c_monitor/manual.toml");
    let screens = screens();

    // A new locale needs a sheet, or an explicit decision here.
    let locales: Vec<&str> = recipe["font"]["locales"]
        .as_array()
        .expect("locales")
        .iter()
        .map(text)
        .filter(|locale| ![SOURCE_LOCALE, "fr-FR"].contains(locale))
        .collect();
    assert_eq!(locales, REVIEWED_LOCALES);

    let mut problems = Vec::new();
    for locale in REVIEWED_LOCALES {
        let path = repo().join(format!("docs/verification/locale-review/{locale}.md"));
        let listed = parse(&read(&path));
        let wanted = expected(locale, &recipe, &manual, &screens);
        for id in listed.keys().filter(|id| !wanted.contains_key(*id)) {
            problems.push(format!("{locale} {id}: listed but not in the sources"));
        }
        for (id, facts) in &wanted {
            let Some(fields) = listed.get(id) else {
                problems.push(format!("{locale} {id}: not listed; expected {facts:?}"));
                continue;
            };
            let stated: Vec<_> = fields
                .iter()
                .filter(|(key, _)| FACTS.contains(&key.as_str()))
                .cloned()
                .collect();
            if &stated != facts {
                problems.push(format!("{locale} {id}: stale; expected {facts:?}"));
            }
            if let Some(problem) = review_problem(fields) {
                problems.push(format!("{locale} {id}: {problem}"));
            }
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

#[test]
fn incomplete_or_outdated_verdicts_are_refused() {
    let entry = |verdict: &str, reviewed: &str, correction: &str, date: &str| {
        vec![
            field("en-US source", "source"),
            field("Current", "new"),
            field("Layout id", "0a"),
            field("Verdict", verdict),
            field(
                "Reviewed source",
                if verdict.is_empty() { "" } else { "source" },
            ),
            field("Reviewed text", reviewed),
            field(
                "Reviewed layout id",
                if verdict.is_empty() { "" } else { "0a" },
            ),
            field("Proposed correction", correction),
            field("Reviewer", if verdict.is_empty() { "" } else { "R" }),
            field("Date", date),
            field("Comment", ""),
        ]
    };
    assert_eq!(review_problem(&entry("", "", "", "")), None);
    assert_eq!(
        review_problem(&entry("accept", "new", "", "2000-01-02")),
        None
    );
    assert_eq!(
        review_problem(&entry("reject", "old", "x", "2000-01-02")),
        None
    );
    for refused in [
        entry("", "new", "", ""),
        entry("accept", "old", "", "2000-01-02"),
        entry("accept", "new", "", "yesterday"),
        entry("reject", "new", "", "2000-01-02"),
        entry("fine", "new", "", "2000-01-02"),
    ] {
        assert!(review_problem(&refused).is_some(), "{refused:?}");
    }
    let mut changed_source = entry("accept", "new", "", "2000-01-02");
    changed_source[0] = field("en-US source", "another source");
    assert!(review_problem(&changed_source).is_some());
    let mut changed_layout = entry("accept", "new", "", "2000-01-02");
    changed_layout[2] = field("Layout id", "0b");
    assert!(review_problem(&changed_layout).is_some());
}
