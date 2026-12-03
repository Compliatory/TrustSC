//! Checks `docs/dsl/component-inventory.json` against its schema, the admission criteria of
//! ADR-025, the compiler's component set and the tree. Whether a criterion is really met is a
//! review judgement; this checks the mechanical half.

use std::collections::BTreeSet;
use std::path::{Component, Path};

use serde_json::{Map, Value};
use trustsc_ui_dsl_authoring::{row_schema, widget_catalog};

pub(crate) const INVENTORY: &str = "docs/dsl/component-inventory.json";
const SCHEMA: &str = "docs/dsl/schemas/component-inventory.schema.json";
const ADR_DIR: &str = "docs/adr";
/// Fixed here as well as declared in the inventory, so editing the file cannot lower it.
const FLOOR: [&str; 4] = ["AC-01", "AC-02", "AC-04", "AC-05"];
/// The only criteria whose subject a component may lack.
const CONDITIONAL: [&str; 4] = ["AC-05", "AC-06", "AC-07", "AC-08"];

/// Every component the compiler accepts: the leaf widgets and the `Row` container.
fn compiler_components() -> BTreeSet<String> {
    std::iter::once(row_schema())
        .chain(widget_catalog())
        .map(|schema| schema.kind_name.to_string())
        .collect()
}

/// Returns every violation of the inventory under `root`.
pub fn check(root: &Path) -> Vec<String> {
    let read_json = |path: &str| -> Result<Value, String> {
        let text = std::fs::read_to_string(root.join(path))
            .map_err(|err| format!("{path}: cannot read: {err}"))?;
        serde_json::from_str(&text).map_err(|err| format!("{path}: invalid JSON ({err})"))
    };
    let (inventory, schema) = match (read_json(INVENTORY), read_json(SCHEMA)) {
        (Ok(inventory), Ok(schema)) => (inventory, schema),
        (inventory, schema) => {
            return [inventory.err(), schema.err()].into_iter().flatten().collect();
        }
    };

    let mut issues = Vec::new();
    let mut extension_issues = Vec::new();
    schema_issues(&schema, &schema, &inventory, "$", &mut issues);
    // A malformed document would only produce follow-on noise.
    if issues.is_empty() {
        let decision = inventory["decision"].as_str().unwrap_or_default();
        match decision_text(root, decision) {
            Ok(text) => issues = content_issues(&inventory, &text, &compiler_components(), root),
            Err(issue) => issues.push(issue),
        }
        // Names its own places, so it is not prefixed with the inventory's path.
        extension_issues = crate::local_extensions::check(root, &inventory);
    }
    issues
        .into_iter()
        .map(|issue| format!("{INVENTORY}: {issue}"))
        .chain(extension_issues)
        .collect()
}

/// The text of the one ADR file named `<decision>-*.md`.
fn decision_text(root: &Path, decision: &str) -> Result<String, String> {
    let prefix = format!("{decision}-");
    let mut matches = std::fs::read_dir(root.join(ADR_DIR))
        .map_err(|err| format!("cannot read {ADR_DIR}: {err}"))?
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with(&prefix) && name.ends_with(".md")
        });
    match (matches.next(), matches.next()) {
        (Some(found), None) => std::fs::read_to_string(found.path())
            .map_err(|err| format!("cannot read {}: {err}", found.path().display())),
        _ => Err(format!("`decision` `{decision}` does not name exactly one ADR in {ADR_DIR}")),
    }
}

/// The `### AC-NN Title` headings, in document order.
fn decision_criteria(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let (id, title) = line.strip_prefix("### ")?.split_once(' ')?;
            let digits = id.strip_prefix("AC-")?;
            (digits.len() == 2 && digits.bytes().all(|b| b.is_ascii_digit()))
                .then(|| (id.to_string(), title.trim().to_string()))
        })
        .collect()
}

fn strings(value: &Value) -> Vec<&str> {
    value.as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}

fn content_issues(
    inventory: &Value,
    decision: &str,
    components: &BTreeSet<String>,
    root: &Path,
) -> Vec<String> {
    let mut issues = Vec::new();

    let declared: Vec<(String, String)> = inventory["criteria"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| {
            let field = |name: &str| item[name].as_str().unwrap_or_default().to_string();
            (field("id"), field("title"))
        })
        .collect();
    let defined = decision_criteria(decision);
    if declared != defined {
        issues.push(format!(
            "criteria differ from the `### AC-NN` headings of the decision: inventory has \
             {declared:?}, the ADR defines {defined:?}"
        ));
    }
    let ids: BTreeSet<&str> = declared.iter().map(|(id, _)| id.as_str()).collect();
    if strings(&inventory["floor"]) != FLOOR {
        issues.push(format!("`floor` must be {FLOOR:?}"));
    }
    for id in FLOOR.iter().filter(|id| !ids.contains(*id)) {
        issues.push(format!("floor criterion {id} is not among the declared criteria"));
    }

    let mut seen = BTreeSet::new();
    let mut in_dictionary = BTreeSet::new();
    for component in inventory["components"].as_array().into_iter().flatten() {
        let name = component["name"].as_str().unwrap_or_default();
        let status = component["status"].as_str().unwrap_or_default();
        if !seen.insert(name.to_string()) {
            issues.push(format!("{name}: listed more than once"));
        }
        let criteria = component.get("criteria").and_then(Value::as_object);
        if !matches!(status, "admitted" | "provisional") {
            if criteria.is_some() {
                issues.push(format!("{name}: a `{status}` component asserts criteria"));
            }
            if status == "declined" && component.get("reason").is_none() {
                issues.push(format!("{name}: `declined` records no reason"));
            }
            continue;
        }
        in_dictionary.insert(name.to_string());
        match component.get("contract").and_then(Value::as_str) {
            None => issues.push(format!("{name}: states no `contract`")),
            Some("local-extension") if status == "admitted" => {
                issues.push(format!("{name}: a local extension is never `admitted`"));
            }
            Some(_) => {}
        }
        let Some(criteria) = criteria else {
            issues.push(format!("{name}: states no criteria"));
            continue;
        };
        if criteria.keys().map(String::as_str).collect::<BTreeSet<_>>() != ids {
            issues.push(format!("{name}: must state exactly the declared criteria"));
        }
        let mut owed = Vec::new();
        for (id, entry) in criteria {
            let Some(entry) = entry.as_object() else { continue };
            if matches!(entry.get("status").and_then(Value::as_str), Some("partial" | "unmet")) {
                owed.push(id.as_str());
            }
            criterion_issues(&format!("{name} {id}"), id, entry, root, &mut issues);
        }
        if status == "admitted" && !owed.is_empty() {
            issues.push(format!("{name}: `admitted` but {owed:?} are not met"));
        }
        if status == "provisional" && owed.is_empty() {
            issues.push(format!("{name}: `provisional` but records no shortfall"));
        }
    }

    for name in components.difference(&in_dictionary) {
        issues.push(format!(
            "{name}: accepted by the compiler but neither `admitted` nor `provisional` here"
        ));
    }
    for name in in_dictionary.difference(components) {
        issues.push(format!("{name}: in the dictionary here but unknown to the compiler"));
    }
    issues
}

fn criterion_issues(
    place: &str,
    id: &str,
    entry: &Map<String, Value>,
    root: &Path,
    issues: &mut Vec<String>,
) {
    let status = entry.get("status").and_then(Value::as_str).unwrap_or_default();
    // Checked whatever the status: a `partial` citing a missing file is just as false.
    let evidence = entry.get("evidence").map(strings).unwrap_or_default();
    for path in &evidence {
        if !is_repository_path(root, path) {
            issues.push(format!("{place}: evidence `{path}` is not a path in the repository"));
        }
    }
    match status {
        "met" if evidence.is_empty() => issues.push(format!("{place}: `met` names no evidence")),
        "partial" | "unmet" => {
            if FLOOR.contains(&id) {
                issues.push(format!("{place}: a floor criterion cannot be `{status}`"));
            }
            if !entry.contains_key("note") {
                issues.push(format!("{place}: `{status}` must say what is missing in `note`"));
            }
            let owners = match entry.get("closedBy") {
                Some(Value::String(owner)) => vec![owner.as_str()],
                Some(list) => strings(list),
                None => Vec::new(),
            };
            let is_issue = |owner: &str| {
                owner.strip_prefix('#').is_some_and(|digits| {
                    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
                })
            };
            if owners.is_empty() || !owners.iter().all(|owner| is_issue(owner)) {
                issues.push(format!("{place}: `{status}` must name `#NNN` issues in `closedBy`"));
            }
        }
        "not-applicable" => {
            if !CONDITIONAL.contains(&id) {
                issues.push(format!("{place}: `not-applicable` is allowed only for {CONDITIONAL:?}"));
            }
            if !entry.contains_key("reason") {
                issues.push(format!("{place}: `not-applicable` must give a `reason`"));
            }
        }
        _ => {}
    }
}

/// Relative, without `..`, and present: `/` and `../x` both exist but are not repository evidence.
fn is_repository_path(root: &Path, path: &str) -> bool {
    let path = Path::new(path);
    path.components().all(|part| matches!(part, Component::Normal(_)))
        && !path.as_os_str().is_empty()
        && root.join(path).exists()
}

/// Validates `value` against the JSON Schema keywords the inventory schema uses. Any other keyword
/// is itself a violation, so the schema cannot state a rule that is silently ignored.
fn schema_issues(
    document: &Value,
    schema: &Value,
    value: &Value,
    place: &str,
    issues: &mut Vec<String>,
) {
    let Some(schema) = schema.as_object() else {
        issues.push(format!("{place}: schema node is not an object"));
        return;
    };
    let type_of = match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(number) if number.is_i64() || number.is_u64() => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    for (keyword, rule) in schema {
        match keyword.as_str() {
            "$schema" | "title" | "description" | "$defs" => {}
            "$ref" => match rule.as_str().and_then(|r| r.strip_prefix('#')) {
                Some(pointer) if document.pointer(pointer).is_some() => {
                    let target = document.pointer(pointer).expect("checked above");
                    schema_issues(document, target, value, place, issues);
                }
                _ => issues.push(format!("{place}: unresolvable schema $ref {rule}")),
            },
            "type" => {
                let allowed = match rule {
                    Value::String(name) => vec![name.as_str()],
                    list => strings(list),
                };
                if !allowed.contains(&type_of) {
                    issues.push(format!("{place}: expected {allowed:?}, found {type_of}"));
                }
            }
            "const" => {
                if value != rule {
                    issues.push(format!("{place}: must equal {rule}"));
                }
            }
            "enum" => {
                if !rule.as_array().is_some_and(|members| members.contains(value)) {
                    issues.push(format!("{place}: {value} is not one of {rule}"));
                }
            }
            "minLength" => {
                if let (Some(text), Some(min)) = (value.as_str(), rule.as_u64()) {
                    if (text.chars().count() as u64) < min {
                        issues.push(format!("{place}: string shorter than {min}"));
                    }
                }
            }
            "minItems" => {
                if let (Some(items), Some(min)) = (value.as_array(), rule.as_u64()) {
                    if (items.len() as u64) < min {
                        issues.push(format!("{place}: fewer than {min} items"));
                    }
                }
            }
            "items" => {
                for (index, item) in value.as_array().into_iter().flatten().enumerate() {
                    schema_issues(document, rule, item, &format!("{place}[{index}]"), issues);
                }
            }
            "required" => {
                if let Some(object) = value.as_object() {
                    for name in strings(rule) {
                        if !object.contains_key(name) {
                            issues.push(format!("{place}: missing required `{name}`"));
                        }
                    }
                }
            }
            "properties" => {
                for (name, member) in value.as_object().into_iter().flatten() {
                    if let Some(sub) = rule.get(name) {
                        schema_issues(document, sub, member, &format!("{place}.{name}"), issues);
                    }
                }
            }
            "additionalProperties" => {
                for (name, member) in value.as_object().into_iter().flatten() {
                    if schema.get("properties").is_some_and(|known| known.get(name).is_some()) {
                        continue;
                    }
                    if rule == &Value::Bool(false) {
                        issues.push(format!("{place}: unknown field `{name}`"));
                    } else if rule.is_object() {
                        schema_issues(document, rule, member, &format!("{place}.{name}"), issues);
                    }
                }
            }
            other => issues.push(format!("{place}: unsupported schema keyword `{other}`")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const DECISION: &str = "### AC-01 One\n### AC-02 Two\n### AC-03 Three\n### AC-04 Four\n\
                            ### AC-05 Five\n";

    fn valid() -> Value {
        let met = json!({"status": "met", "evidence": ["Cargo.toml"]});
        let titles = ["One", "Two", "Three", "Four", "Five"];
        let criteria: Vec<Value> = titles
            .iter()
            .enumerate()
            .map(|(i, title)| json!({"id": format!("AC-0{}", i + 1), "title": title}))
            .collect();
        json!({
            "schemaVersion": 1,
            "decision": "ADR-025",
            "criteria": criteria,
            "floor": FLOOR,
            "localEntries": [],
            "components": [{
                "name": "Label", "status": "provisional", "contract": "pinned",
                "criteria": {
                    "AC-01": met, "AC-02": met,
                    "AC-03": {"status": "unmet", "note": "none", "closedBy": "#1"},
                    "AC-04": met,
                    "AC-05": {"status": "not-applicable", "reason": "binds nothing"}
                }
            }]
        })
    }

    fn issues_of(inventory: &Value) -> Vec<String> {
        let components = BTreeSet::from(["Label".to_string()]);
        content_issues(inventory, DECISION, &components, &crate::repo_root())
    }

    /// Applies `edit` to the valid inventory and expects an issue containing `expected`.
    #[track_caller]
    fn refused(edit: impl FnOnce(&mut Value), expected: &str) {
        let mut inventory = valid();
        edit(&mut inventory);
        let issues = issues_of(&inventory);
        assert!(issues.iter().any(|i| i.contains(expected)), "{expected}: {issues:?}");
    }

    fn criterion<'a>(inventory: &'a mut Value, id: &str) -> &'a mut Value {
        &mut inventory["components"][0]["criteria"][id]
    }

    #[test]
    fn the_small_valid_inventory_passes() {
        assert_eq!(issues_of(&valid()), Vec::<String>::new());
    }

    #[test]
    fn the_committed_inventory_passes() {
        assert_eq!(check(&crate::repo_root()), Vec::<String>::new());
    }

    #[test]
    fn component_set_must_equal_the_compilers() {
        refused(|v| v["components"] = json!([]), "Label: accepted by the compiler");
        refused(|v| v["components"][0]["name"] = json!("Gauge"), "Gauge: in the dictionary");
        refused(
            |v| {
                let copy = v["components"][0].clone();
                v["components"].as_array_mut().unwrap().push(copy);
            },
            "listed more than once",
        );
        assert!(compiler_components().contains("Row"));
        assert_eq!(compiler_components().len(), widget_catalog().len() + 1);
    }

    #[test]
    fn criteria_and_floor_must_match_the_decision() {
        refused(|v| v["criteria"][2]["title"] = json!("Other"), "criteria differ");
        refused(|v| v["floor"] = json!(["AC-01"]), "`floor` must be");
        refused(
            |v| {
                v["components"][0]["criteria"].as_object_mut().unwrap().remove("AC-03");
            },
            "exactly the declared criteria",
        );
    }

    #[test]
    fn floor_criteria_are_never_short() {
        for status in ["partial", "unmet"] {
            refused(
                |v| {
                    *criterion(v, "AC-04") =
                        json!({"status": status, "note": "n", "closedBy": "#1"})
                },
                "a floor criterion cannot be",
            );
        }
    }

    #[test]
    fn not_applicable_is_conditional_and_reasoned() {
        refused(
            |v| *criterion(v, "AC-03") = json!({"status": "not-applicable", "reason": "r"}),
            "allowed only for",
        );
        refused(|v| *criterion(v, "AC-05") = json!({"status": "not-applicable"}), "`reason`");
    }

    #[test]
    fn met_and_evidence_paths_are_checked() {
        refused(|v| *criterion(v, "AC-01") = json!({"status": "met"}), "names no evidence");
        for path in ["no/such/file", "/", "../x", ""] {
            refused(
                |v| criterion(v, "AC-01")["evidence"] = json!([path]),
                "is not a path in the repository",
            );
        }
    }

    #[test]
    fn shortfalls_name_an_issue_and_a_note() {
        refused(|v| criterion(v, "AC-03")["closedBy"] = json!("later"), "`closedBy`");
        refused(|v| criterion(v, "AC-03")["closedBy"] = json!(["#1", "x"]), "`closedBy`");
        refused(
            |v| *criterion(v, "AC-03") = json!({"status": "unmet", "closedBy": "#1"}),
            "`note`",
        );
    }

    #[test]
    fn status_must_agree_with_the_criteria() {
        refused(|v| v["components"][0]["status"] = json!("admitted"), "`admitted` but");
        refused(
            |v| *criterion(v, "AC-03") = json!({"status": "met", "evidence": ["Cargo.toml"]}),
            "records no shortfall",
        );
        refused(
            |v| {
                v["components"][0]["status"] = json!("admitted");
                v["components"][0]["contract"] = json!("local-extension");
            },
            "never `admitted`",
        );
        refused(|v| v["components"][0]["status"] = json!("proposed"), "asserts criteria");
    }

    #[test]
    fn schema_violations_are_reported() {
        let text = std::fs::read_to_string(crate::repo_root().join(SCHEMA)).unwrap();
        let schema: Value = serde_json::from_str(&text).unwrap();
        let run = |value: &Value| {
            let mut issues = Vec::new();
            schema_issues(&schema, &schema, value, "$", &mut issues);
            issues
        };
        assert_eq!(run(&valid()), Vec::<String>::new());

        let mut bad = valid();
        bad["schemaVersion"] = json!(2);
        bad["surprise"] = json!(true);
        bad["components"][0]["status"] = json!("done");
        criterion(&mut bad, "AC-01")["evidence"] = json!("Cargo.toml");
        bad.as_object_mut().unwrap().remove("floor");
        let issues = run(&bad).join("\n");
        for expected in ["must equal 1", "`surprise`", "\"done\"", "found string", "`floor`"] {
            assert!(issues.contains(expected), "{expected}: {issues}");
        }

        let mut issues = Vec::new();
        schema_issues(&json!({}), &json!({"pattern": "x"}), &json!("y"), "$", &mut issues);
        assert!(issues[0].contains("unsupported schema keyword"), "{issues:?}");
    }
}
