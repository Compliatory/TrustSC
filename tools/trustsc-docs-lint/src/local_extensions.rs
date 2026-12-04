//! Checks that the local extensions of ADR-025 are labelled alike in `medui-conformance.toml`, the
//! table of `docs/dsl/conformance.md` and the component inventory, and that the labels match what
//! the compiler accepts. Whether the pinned contract defines a labelled field, value or code is
//! checked by the shared-conformance test, which has the specification.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::Value;
use trustsc_ui_dsl_authoring::{
    CLOCK_FORMATS, SYSTEM_EVENTS, local_code, row_schema, widget_catalog,
};

use crate::inventory::INVENTORY;

const MANIFEST: &str = "medui-conformance.toml";
const TABLE: &str = "docs/dsl/conformance.md";
const HEADING: &str = "## Local dictionary extensions";
const HEADER: [&str; 4] = ["Entry", "Proposal", "Upstream state", "Introduced by"];

/// Entry to proposal reference, as one place states it.
type Labels = BTreeMap<String, String>;

pub fn check(root: &Path, inventory: &Value) -> Vec<String> {
    let read = |path: &str| {
        std::fs::read_to_string(root.join(path))
            .map_err(|err| format!("{path}: cannot read: {err}"))
    };
    match (read(MANIFEST), read(TABLE)) {
        (Ok(manifest), Ok(table)) => {
            issues(inventory, &manifest, &table, &accepted(), local_code::ALL)
        }
        (manifest, table) => [manifest.err(), table.err()].into_iter().flatten().collect(),
    }
}

/// Everything the compiler accepts or emits that a label could name.
fn accepted() -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for schema in std::iter::once(row_schema()).chain(widget_catalog()) {
        names.insert(schema.kind_name.to_string());
        for property in schema.properties {
            names.insert(format!("{}.{}", schema.kind_name, property.key));
        }
    }
    names.extend(CLOCK_FORMATS.iter().map(|(member, _)| format!("Clock.format={member}")));
    names.extend(
        SYSTEM_EVENTS
            .iter()
            .map(|(member, _)| format!("CriticalButton.on_press={member}")),
    );
    names.extend(local_code::ALL.iter().map(|code| (*code).to_string()));
    names
}

/// `Component`, `Component.field`, `Component.field=Member` or `TRUSTSC-X###`.
fn is_entry(entry: &str) -> bool {
    if let Some(number) = entry.strip_prefix("TRUSTSC-X") {
        return number.len() == 3 && number.bytes().all(|b| b.is_ascii_digit());
    }
    let capitalized = |name: &str| {
        name.starts_with(|c: char| c.is_ascii_uppercase())
            && name.chars().all(|c| c.is_ascii_alphanumeric())
    };
    let field_name = |name: &str| {
        name.starts_with(|c: char| c.is_ascii_lowercase())
            && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    match entry.split_once('.') {
        None => capitalized(entry),
        Some((component, rest)) => {
            let (field, member) = match rest.split_once('=') {
                Some((field, member)) => (field, Some(member)),
                None => (rest, None),
            };
            capitalized(component) && field_name(field) && member.is_none_or(capitalized)
        }
    }
}

/// Records one label, refusing a malformed or repeated entry.
fn record(labels: &mut Labels, place: &str, entry: &str, proposal: &str, out: &mut Vec<String>) {
    if !is_entry(entry) {
        out.push(format!("{place}: `{entry}` is not a local-extension entry form"));
    } else if labels.insert(entry.to_string(), proposal.to_string()).is_some() {
        out.push(format!("{place}: `{entry}` is labelled more than once"));
    }
}

/// Any line that mentions a label must be exactly `# local-extension: <Entry> <proposal-ref>`.
fn manifest_labels(manifest: &str, out: &mut Vec<String>) -> Labels {
    let mut labels = Labels::new();
    for line in manifest.lines() {
        let comment = line.trim_start().strip_prefix('#').map(|rest| rest.trim_start_matches('#'));
        let starts_like_one =
            comment.is_some_and(|rest| rest.trim_start().starts_with("local-extension"));
        if !starts_like_one && !line.contains("local-extension:") {
            continue;
        }
        let tokens = line
            .strip_prefix("# local-extension: ")
            .map(|rest| rest.split(' ').collect::<Vec<_>>());
        match tokens.as_deref() {
            Some([entry, proposal]) if !entry.is_empty() && !proposal.is_empty() => {
                record(&mut labels, MANIFEST, entry, proposal, out);
            }
            _ => out.push(format!("{MANIFEST}: malformed local-extension label {line:?}")),
        }
    }
    labels
}

/// The plain text of a table cell: a link's text, without code spans.
fn cell_text(cell: &str) -> &str {
    let cell = cell.trim();
    let cell = cell
        .strip_prefix('[')
        .and_then(|rest| rest.split_once("]("))
        .map_or(cell, |(text, _)| text);
    cell.trim_matches('`')
}

fn table_labels(document: &str, out: &mut Vec<String>) -> Labels {
    let mut labels = Labels::new();
    let cells = |line: &str| {
        line.trim()
            .trim_start_matches('|')
            .trim_end_matches('|')
            .split('|')
            .map(|cell| cell.trim().to_string())
            .collect::<Vec<_>>()
    };
    let mut section = document
        .lines()
        .skip_while(|line| *line != HEADING)
        .skip(1)
        .take_while(|line| !line.starts_with("## "))
        .skip_while(|line| !line.starts_with('|'));
    let header = section.next().map(cells);
    let separator = section.next();
    if header.is_none_or(|header| header != HEADER)
        || !separator.is_some_and(|line| line.starts_with('|') && line.contains("---"))
    {
        out.push(format!("{TABLE}: no `{HEADING}` table with the columns {HEADER:?}"));
        return labels;
    }
    for line in section.by_ref().take_while(|line| line.starts_with('|')) {
        let row = cells(line);
        if row.len() != HEADER.len() || row.iter().any(String::is_empty) {
            out.push(format!("{TABLE}: row {line:?} must fill all {} columns", HEADER.len()));
            continue;
        }
        record(&mut labels, TABLE, cell_text(&row[0]), cell_text(&row[1]), out);
    }
    // A row cut off from the table by a blank line would otherwise be ignored.
    for line in section.filter(|line| line.starts_with('|')) {
        out.push(format!("{TABLE}: row {line:?} is outside the table"));
    }
    labels
}

fn inventory_labels(inventory: &Value, out: &mut Vec<String>) -> Labels {
    let mut labels = Labels::new();
    let components: Vec<&Value> = inventory["components"].as_array().into_iter().flatten().collect();
    // Only a dictionary component has a contract to speak of.
    let in_dictionary =
        |item: &Value| matches!(item["status"].as_str(), Some("admitted" | "provisional"));
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();

    for component in components.iter().filter(|item| in_dictionary(item)) {
        let name = text(&component["name"]);
        let proposal = component.get("proposal").and_then(Value::as_str);
        if component["contract"] == "local-extension" {
            match proposal {
                Some(proposal) => record(&mut labels, INVENTORY, &name, proposal, out),
                None => out.push(format!("{INVENTORY}: `{name}` names no `proposal`")),
            }
            require_evidence(component, &[MANIFEST, TABLE], out);
        } else if proposal.is_some() {
            out.push(format!("{INVENTORY}: `{name}` is not a local extension but has a `proposal`"));
        }
    }

    for row in inventory["localEntries"].as_array().into_iter().flatten() {
        let entry = text(&row["entry"]);
        let owner = entry.split_once('.').map(|(owner, _)| owner);
        if owner.is_none() && !entry.starts_with("TRUSTSC-X") {
            out.push(format!(
                "{INVENTORY}: `{entry}` is not a field, member or diagnostic; a local component is \
                 labelled by its `contract`"
            ));
            continue;
        }
        record(&mut labels, INVENTORY, &entry, &text(&row["proposal"]), out);
        let Some(owner) = owner else { continue };
        match components
            .iter()
            .find(|item| in_dictionary(item) && item["name"] == owner)
        {
            None => out.push(format!("{INVENTORY}: `{entry}` extends no dictionary component")),
            Some(component) => {
                if component["contract"] == "local-extension" {
                    out.push(format!(
                        "{INVENTORY}: `{entry}` extends `{owner}`, which is local as a whole"
                    ));
                }
                if component["status"] == "admitted" {
                    out.push(format!(
                        "{INVENTORY}: `{owner}` owns `{entry}` and cannot be `admitted`"
                    ));
                }
                require_evidence(component, &[TABLE], out);
            }
        }
    }
    labels
}

fn require_evidence(component: &Value, paths: &[&str], out: &mut Vec<String>) {
    let evidence = component["criteria"]["AC-01"]["evidence"].as_array();
    for path in paths {
        if !evidence.is_some_and(|items| items.iter().any(|item| item == path)) {
            out.push(format!(
                "{INVENTORY}: `{}` AC-01 evidence must name {path}",
                component["name"].as_str().unwrap_or_default()
            ));
        }
    }
}

fn issues(
    inventory: &Value,
    manifest: &str,
    table: &str,
    accepted: &BTreeSet<String>,
    local_codes: &[&str],
) -> Vec<String> {
    let mut out = Vec::new();
    let places = [
        (MANIFEST, manifest_labels(manifest, &mut out)),
        (TABLE, table_labels(table, &mut out)),
        (INVENTORY, inventory_labels(inventory, &mut out)),
    ];
    let labelled: BTreeSet<&String> = places.iter().flat_map(|(_, labels)| labels.keys()).collect();

    for entry in &labelled {
        let mut proposals = BTreeMap::<&str, Vec<&str>>::new();
        for (place, labels) in &places {
            match labels.get(*entry) {
                Some(proposal) => proposals.entry(proposal).or_default().push(place),
                None => out.push(format!("{place}: `{entry}` is labelled elsewhere but not here")),
            }
        }
        if proposals.len() > 1 {
            out.push(format!("`{entry}`: the places name different proposals: {proposals:?}"));
        }
        if !accepted.contains(*entry) {
            out.push(format!("`{entry}`: labelled but the compiler does not accept it"));
        }
    }
    // Every code of the local namespace is a local extension by definition.
    for code in local_codes {
        if !labelled.iter().any(|entry| entry == code) {
            out.push(format!("`{code}`: a local diagnostic that no place labels"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const LINE: &str = "# local-extension: Grid MedUI#32\n";
    const ROWS: &str = "| `Grid` | [MedUI#32](https://example.invalid) | filed | #104 |\n";

    fn table(rows: &str) -> String {
        format!("{HEADING}\n\n| {} |\n|---|---|---|---|\n{rows}", HEADER.join(" | "))
    }

    fn inventory() -> Value {
        json!({
            "localEntries": [],
            "components": [{
                "name": "Grid", "status": "provisional", "contract": "local-extension",
                "proposal": "MedUI#32",
                "criteria": {"AC-01": {"status": "met", "evidence": [MANIFEST, TABLE]}}
            }]
        })
    }

    fn run(inventory: &Value, manifest: &str, table_rows: &str) -> Vec<String> {
        let accepted = ["Grid", "Label", "Label.style"].map(String::from).into();
        issues(inventory, manifest, &table(table_rows), &accepted, &[])
    }

    #[track_caller]
    fn refused(issues: Vec<String>, expected: &[&str]) {
        assert!(
            issues.iter().any(|issue| expected.iter().all(|part| issue.contains(part))),
            "{expected:?}: {issues:?}"
        );
    }

    #[test]
    fn three_agreeing_places_pass() {
        assert_eq!(run(&inventory(), LINE, ROWS), Vec::<String>::new());
    }

    #[test]
    fn an_entry_in_one_place_only_is_named_with_the_places_missing_it() {
        let none = json!({"localEntries": [], "components": []});
        for (issues, missing) in [
            (run(&none, LINE, ""), [TABLE, INVENTORY]),
            (run(&none, "", ROWS), [MANIFEST, INVENTORY]),
            (run(&inventory(), "", ""), [MANIFEST, TABLE]),
        ] {
            for place in missing {
                refused(issues.clone(), &[place, "`Grid` is labelled elsewhere but not here"]);
            }
        }
    }

    #[test]
    fn places_naming_different_proposals_are_refused() {
        let issues = run(&inventory(), "# local-extension: Grid MedUI#99\n", ROWS);
        refused(issues, &["`Grid`", "different proposals", "MedUI#99", MANIFEST]);
    }

    #[test]
    fn a_malformed_comment_line_is_refused() {
        for line in [
            "# local-extension: Grid",
            "# local-extension:Grid MedUI#32",
            "#local-extension: Grid MedUI#32",
            "## local-extension : Grid MedUI#32",
            "  # local-extension: Grid MedUI#32",
            "# local-extension: Grid MedUI#32 ",
            "commit = \"x\" # local-extension: Grid MedUI#32",
        ] {
            refused(run(&inventory(), line, ROWS), &["malformed local-extension label"]);
        }
        let issues = run(&inventory(), "# local-extension: grid MedUI#32", ROWS);
        refused(issues, &["`grid` is not a local-extension entry form"]);
    }

    #[test]
    fn a_label_on_a_pinned_component_is_refused() {
        let mut pinned = inventory();
        pinned["components"][0]["contract"] = json!("pinned");
        pinned["components"][0].as_object_mut().unwrap().remove("proposal");
        refused(run(&pinned, LINE, ROWS), &[INVENTORY, "`Grid` is labelled elsewhere"]);
    }

    #[test]
    fn labels_follow_the_compiler() {
        let issues = run(&inventory(), "# local-extension: Overlay MedUI#32", ROWS);
        refused(issues, &["`Overlay`", "does not accept it"]);
        let accepted = BTreeSet::new();
        let none = json!({"localEntries": [], "components": []});
        let issues = issues_of_codes(&none, &accepted);
        refused(issues, &["`TRUSTSC-X001`", "no place labels"]);
    }

    fn issues_of_codes(inventory: &Value, accepted: &BTreeSet<String>) -> Vec<String> {
        issues(inventory, "", &table(""), accepted, &["TRUSTSC-X001"])
    }

    #[test]
    fn a_local_field_marks_its_pinned_owner() {
        let mut owner = json!({
            "localEntries": [{"entry": "Label.style", "proposal": "D-1"}],
            "components": [{
                "name": "Label", "status": "provisional", "contract": "pinned",
                "criteria": {"AC-01": {"status": "met", "evidence": [TABLE]}}
            }]
        });
        let line = "# local-extension: Label.style D-1";
        let row = "| `Label.style` | D-1 | draft | #1 |\n";
        assert_eq!(run(&owner, line, row), Vec::<String>::new());

        owner["components"][0]["status"] = json!("admitted");
        owner["components"][0]["criteria"]["AC-01"]["evidence"] = json!([]);
        let issues = run(&owner, line, row);
        refused(issues.clone(), &["cannot be `admitted`"]);
        refused(issues, &["AC-01 evidence must name", TABLE]);
    }

    #[test]
    fn the_table_is_read_strictly() {
        let incomplete = "| `Grid` | MedUI#32 |  | #104 |\n";
        refused(run(&inventory(), LINE, incomplete), &["must fill all 4 columns"]);
        let detached = format!("\n{ROWS}\n{ROWS}");
        refused(run(&inventory(), LINE, &detached), &["outside the table"]);
        let issues = issues(&inventory(), LINE, "no table", &BTreeSet::new(), &[]);
        refused(issues, &["no `## Local dictionary extensions` table"]);
    }
}
