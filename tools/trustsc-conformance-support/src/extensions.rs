//! The rules of MEDUI-DEC-010 on a manifest's `local_extensions` that the schema cannot state,
//! because they need the dictionary of the pinned checkout: an extension must not shadow an entry
//! the pin defines or refuses, must not extend a grammar name, may add a member only to a closed
//! set, must not be declared twice and, when it cites a `MEDUI-DEC-NNN` record, that record must
//! exist at the pin. The reference is `tools/validate.py` of the pinned checkout; this is its
//! port, judged by the same `conformance/contracts` cases.

use std::{collections::BTreeSet, fs, path::Path};

use crate::Json;

/// The compiled kind of a synthesized container background (MEDUI-DEC-009): reserved, not
/// authorable.
const BACKGROUND_KIND: &str = "Panel";

/// Names the grammar defines outside the dictionary tables (`spec/language.md`). They are not
/// dictionary entries, yet no manifest may declare them.
const GRAMMAR_ENTRIES: &[&str] = &[
    "Screen",
    "Screen.layout",
    "Screen.surface",
    "Vertical",
    "Horizontal",
    "Vertical.spacing",
    "Vertical.padding",
    "Horizontal.spacing",
    "Horizontal.padding",
];

/// Real field names a pinned case refuses on one component (MEDUI-DEC-015); a declaration would
/// conflict with that rejection.
const REFUSED_ENTRIES: &[&str] = &["Button.on_press", "CriticalButton.source", "Row.requirement"];

/// The names inside backticks of one table cell.
fn spans(cell: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = cell;
    while let Some((_, tail)) = rest.split_once('`') {
        let Some((name, after)) = tail.split_once('`') else { break };
        if !name.is_empty()
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            found.push(name);
        }
        rest = after;
    }
    found
}

fn cells(row: &str) -> Vec<&str> {
    row.trim().trim_matches('|').split('|').map(str::trim).collect()
}

/// The lines of the table that follows `marker`, up to the first blank line.
fn table_after<'a>(text: &'a str, marker: &str, what: &str) -> Vec<&'a str> {
    let tail = text
        .split_once(marker)
        .unwrap_or_else(|| panic!("spec/component-model.md has no {what} table"))
        .1;
    tail.lines().take_while(|line| !line.trim().is_empty()).collect()
}

/// Every entry `spec/component-model.md` defines, in `local_extensions` spelling.
fn dictionary_entries(model: &str) -> BTreeSet<String> {
    let mut entries: BTreeSet<String> = GRAMMAR_ENTRIES.iter().map(|e| (*e).to_string()).collect();
    entries.insert(BACKGROUND_KIND.to_string());
    for row in table_after(model, "| Construct |", "construct").iter().skip(2) {
        let row = cells(row);
        let component = spans(row[0]).first().copied().unwrap_or_default().to_string();
        for cell in &row[1..] {
            for field in spans(cell) {
                entries.insert(format!("{component}.{field}"));
            }
        }
        entries.insert(component);
    }
    let closed = model
        .split_once("### Closed named values")
        .expect("spec/component-model.md has no closed named values section")
        .1;
    let mut field = String::new();
    let mut owners: Vec<String> = Vec::new();
    for row in table_after(closed, "| Field |", "closed named values").iter().skip(2) {
        let row = cells(row);
        if let Some(name) = spans(row[0]).first() {
            field = (*name).to_string();
        }
        let named = spans(row[1]);
        if !named.is_empty() {
            owners = named.into_iter().map(str::to_string).collect();
        }
        if let Some(member) = spans(row[2]).first() {
            for owner in &owners {
                entries.insert(format!("{owner}.{field}={member}"));
            }
        }
    }
    entries
}

/// The `MEDUI-DEC-NNN` identifiers of the checkout's `decisions` directory.
fn decision_ids(root: &Path) -> BTreeSet<String> {
    let directory = root.join("decisions");
    fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("{} should list: {error}", directory.display()))
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().to_str()?.to_string();
            let id = name.get(..13)?;
            (id.starts_with("MEDUI-DEC-") && name.ends_with(".md")).then(|| id.to_string())
        })
        .collect()
}

/// The problems the declared extensions of `manifest` have against the pinned dictionary; empty
/// when there is no `local_extensions` or all of them hold. Shape (entry and proposal syntax) is
/// the schema's and is checked before this.
pub(crate) fn problems(root: &Path, manifest: &Json) -> Vec<String> {
    let Some(Json::Arr(extensions)) = manifest.optional("local_extensions") else {
        return Vec::new();
    };
    let model_path = root.join("spec").join("component-model.md");
    let model = fs::read_to_string(&model_path)
        .unwrap_or_else(|error| panic!("{} should read: {error}", model_path.display()));
    let defined = dictionary_entries(&model);
    let decisions = decision_ids(root);
    let string = |extension: &Json, key: &str| match extension.optional(key) {
        Some(Json::Str(value)) => value.clone(),
        _ => String::new(),
    };

    let entries: Vec<String> = extensions.iter().map(|e| string(e, "entry")).collect();
    let declared: BTreeSet<&str> = entries.iter().map(String::as_str).collect();
    let mut problems = Vec::new();
    for entry in &entries {
        let component = entry.split('.').next().unwrap_or_default();
        if REFUSED_ENTRIES.contains(&entry.as_str()) {
            problems.push(format!("local extension {entry:?} is refused by a pinned case"));
        } else if defined.contains(entry) {
            problems.push(format!("local extension {entry:?} is defined by the contract"));
        } else if entry.contains('.')
            && [BACKGROUND_KIND, "Screen", "Vertical", "Horizontal"].contains(&component)
        {
            problems.push(format!("local extension {entry:?} extends a reserved or grammar name"));
        } else if let Some((field, _)) = entry.split_once('=') {
            let closed = defined.iter().any(|name| name.starts_with(&format!("{field}=")));
            if !(closed || declared.contains(field) || declared.contains(component)) {
                problems.push(format!(
                    "local extension {entry:?} adds a member to a field that is not a closed set"
                ));
            }
        }
    }
    if entries.len() != declared.len() {
        problems.push("a local extension entry is declared twice".to_string());
    }
    for extension in extensions {
        let proposal = string(extension, "proposal");
        if proposal.starts_with("MEDUI-DEC-") && !decisions.contains(&proposal) {
            problems.push(format!(
                "local extension proposal {proposal} is not a decision of this commit"
            ));
        }
    }
    problems
}
