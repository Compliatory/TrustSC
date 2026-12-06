//! A validator for the JSON Schema subset the contract's schemas use: a port of the contract's own
//! reference checker, `tools/schema_check.py`. It validates documents, not implementations.
//! `"type": "number"` and a schema-valued `additionalProperties` go beyond that checker, for the
//! recipe schemas under `docs/recipes/`.
//!
//! It fails closed. A keyword, keyword shape, type, reference or pattern it does not implement is
//! reported as a problem, so a constraint the contract adds cannot silently stop being checked.
//! Adding a keyword name to [`check`] without implementing it in [`errors`] would turn a gate into
//! a pass.

use std::{cmp::Ordering, collections::HashSet, path::Path};

use crate::{Json, compare_numbers, json_equal};

/// How many `$ref`s may be followed at one value before the schema is taken to be circular.
const MAX_REFERENCES: usize = 32;

/// What `schema` asks for that this subset does not implement; empty when it can be enforced in
/// full.
pub fn check_schema(schema: &Json) -> Vec<String> {
    let mut problems = Vec::new();
    check(schema, schema, &mut HashSet::new(), &mut problems);
    problems
}

/// The rules `value` breaks against `schema`; empty means valid. When [`check_schema`] reports
/// problems they are returned, prefixed `schema: `, and `value` is not examined.
pub fn validate(value: &Json, schema: &Json) -> Vec<String> {
    let problems = check_schema(schema);
    if !problems.is_empty() {
        return problems
            .into_iter()
            .map(|problem| format!("schema: {problem}"))
            .collect();
    }
    errors(value, schema, schema, "$", 0)
}

/// Validates a parsed `medui-conformance.toml` (see [`crate::parse_toml`]) against the
/// consumer-manifest schema of the checkout at `root`, then against the `local_extensions` rules
/// of MEDUI-DEC-010 that need the checkout's dictionary; empty means valid.
pub fn validate_consumer_manifest(root: &Path, manifest: &Json) -> Vec<String> {
    let schema = Json::read(&root.join("schemas").join("consumer-manifest.schema.json"));
    let mut problems = validate(manifest, &schema);
    // The MEDUI-DEC-010 rules a schema cannot state need the dictionary of the checkout, and only
    // mean something for a document of the right shape.
    if problems.is_empty() {
        problems = crate::extensions::problems(root, manifest);
    }
    problems
}

fn resolve<'a>(root: &'a Json, reference: &str) -> Option<&'a Json> {
    let mut target = root;
    for part in reference.strip_prefix("#/")?.split('/') {
        let key = part.replace("~1", "/").replace("~0", "~");
        target = match target {
            Json::Arr(values) => values.get(key.parse::<usize>().ok()?)?,
            _ => target.optional(&key)?,
        };
    }
    matches!(target, Json::Obj(_)).then_some(target)
}

fn check<'a>(
    schema: &'a Json,
    root: &'a Json,
    referenced: &mut HashSet<&'a str>,
    problems: &mut Vec<String>,
) {
    let Json::Obj(members) = schema else {
        problems.push(format!("schemas must be objects, got {schema:?}"));
        return;
    };
    for (keyword, argument) in members {
        let well_formed = match keyword.as_str() {
            "$schema" | "$id" | "title" | "description" => matches!(argument, Json::Str(_)),
            "$ref" => match argument {
                Json::Str(reference) => match resolve(root, reference) {
                    // A target may sit where the walk below never goes, so it is checked too.
                    Some(target) => {
                        if referenced.insert(reference) {
                            check(target, root, referenced, problems);
                        }
                        true
                    }
                    None => false,
                },
                _ => false,
            },
            "$defs" | "properties" => match argument {
                Json::Obj(children) => {
                    for (_, child) in children {
                        check(child, root, referenced, problems);
                    }
                    true
                }
                _ => false,
            },
            "items" | "contains" => {
                check(argument, root, referenced, problems);
                true
            }
            "anyOf" => match argument {
                Json::Arr(children) => {
                    for child in children {
                        check(child, root, referenced, problems);
                    }
                    !children.is_empty()
                }
                _ => false,
            },
            "type" => matches!(argument, Json::Str(kind)
                if ["object", "array", "string", "boolean", "null", "integer", "number"]
                    .contains(&kind.as_str())),
            // A schema here describes every member `properties` does not name (a TOML map).
            "additionalProperties" => match argument {
                Json::Bool(_) => true,
                _ => {
                    check(argument, root, referenced, problems);
                    true
                }
            },
            "uniqueItems" => matches!(argument, Json::Bool(_)),
            "required" => matches!(argument, Json::Arr(names)
                if names.iter().all(|name| matches!(name, Json::Str(_)))),
            "minItems" | "maxItems" | "minLength" => matches!(argument, Json::Int(0..)),
            "pattern" => matches!(argument, Json::Str(pattern) if matcher(pattern).is_some()),
            "minimum" | "maximum" => matches!(argument, Json::Int(_) | Json::Float(_)),
            "enum" => matches!(argument, Json::Arr(_)),
            "const" => true,
            _ => {
                problems.push(format!("unsupported schema keyword {keyword:?}"));
                true
            }
        };
        if !well_formed {
            problems.push(format!("unsupported value of {keyword:?}: {argument:?}"));
        }
    }
}

/// `schema` has passed [`check`], so every keyword read here has the expected shape.
fn errors(value: &Json, schema: &Json, root: &Json, at: &str, references: usize) -> Vec<String> {
    let mut found = Vec::new();
    let keyword = |name: &str| schema.optional(name);

    if let Some(Json::Str(reference)) = keyword("$ref") {
        match resolve(root, reference) {
            Some(target) if references < MAX_REFERENCES => {
                found.extend(errors(value, target, root, at, references + 1));
            }
            _ => found.push(format!("{at}: cannot follow {reference}")),
        }
    }
    if let Some(Json::Arr(alternatives)) = keyword("anyOf")
        && !alternatives
            .iter()
            .any(|child| errors(value, child, root, at, references).is_empty())
    {
        found.push(format!("{at}: no anyOf alternative matches"));
    }
    if let Some(Json::Str(kind)) = keyword("type") {
        let matches = match kind.as_str() {
            "object" => matches!(value, Json::Obj(_)),
            "array" => matches!(value, Json::Arr(_)),
            "string" => matches!(value, Json::Str(_)),
            "boolean" => matches!(value, Json::Bool(_)),
            "null" => matches!(value, Json::Null),
            "number" => matches!(value, Json::Int(_) | Json::Float(_)),
            "integer" => match value {
                Json::Int(_) => true,
                Json::Float(number) => number.fract() == 0.0,
                _ => false,
            },
            _ => false,
        };
        if !matches {
            found.push(format!("{at}: expected {kind}"));
            return found;
        }
    }
    if keyword("const").is_some_and(|constant| !json_equal(value, constant)) {
        found.push(format!("{at}: incorrect constant"));
    }
    if let Some(Json::Arr(allowed)) = keyword("enum")
        && !allowed.iter().any(|item| json_equal(value, item))
    {
        found.push(format!("{at}: outside enum"));
    }
    let count = |name: &str| match keyword(name) {
        Some(Json::Int(bound)) => usize::try_from(*bound).ok(),
        _ => None,
    };
    match value {
        Json::Obj(members) => {
            if let Some(Json::Arr(names)) = keyword("required") {
                for name in names {
                    if let Json::Str(name) = name
                        && value.optional(name).is_none()
                    {
                        found.push(format!("{at}: missing {name}"));
                    }
                }
            }
            let additional = keyword("additionalProperties");
            for (name, member) in members {
                match keyword("properties").and_then(|properties| properties.optional(name)) {
                    Some(child) => found.extend(errors(
                        member,
                        child,
                        root,
                        &format!("{at}.{name}"),
                        // A smaller value: recursion through it terminates.
                        0,
                    )),
                    None => match additional {
                        Some(Json::Bool(false)) => found.push(format!("{at}: unknown {name}")),
                        Some(child @ Json::Obj(_)) => found.extend(errors(
                            member,
                            child,
                            root,
                            &format!("{at}.{name}"),
                            0,
                        )),
                        _ => {}
                    },
                }
            }
        }
        Json::Arr(values) => {
            if count("minItems").is_some_and(|bound| values.len() < bound) {
                found.push(format!("{at}: too few items"));
            }
            if count("maxItems").is_some_and(|bound| values.len() > bound) {
                found.push(format!("{at}: too many items"));
            }
            if keyword("uniqueItems") == Some(&Json::Bool(true))
                && values.iter().enumerate().any(|(index, item)| {
                    values[..index]
                        .iter()
                        .any(|earlier| json_equal(item, earlier))
                })
            {
                found.push(format!("{at}: duplicate item"));
            }
            if let Some(child) = keyword("items") {
                for (index, item) in values.iter().enumerate() {
                    found.extend(errors(item, child, root, &format!("{at}[{index}]"), 0));
                }
            }
            // At least one item must satisfy the schema; an empty array has none.
            if let Some(child) = keyword("contains")
                && !values
                    .iter()
                    .any(|item| errors(item, child, root, at, 0).is_empty())
            {
                found.push(format!("{at}: no item matches contains"));
            }
        }
        Json::Str(text) => {
            if count("minLength").is_some_and(|bound| text.chars().count() < bound) {
                found.push(format!("{at}: string too short"));
            }
            if let Some(Json::Str(pattern)) = keyword("pattern")
                && !matcher(pattern).is_some_and(|matches| matches(text))
            {
                found.push(format!("{at}: pattern mismatch"));
            }
        }
        Json::Int(_) | Json::Float(_) => {
            let beyond = |name: &str, side: Ordering| {
                keyword(name).is_some_and(|bound| compare_numbers(value, bound) == Some(side))
            };
            if beyond("minimum", Ordering::Less) {
                found.push(format!("{at}: below minimum"));
            }
            if beyond("maximum", Ordering::Greater) {
                found.push(format!("{at}: above maximum"));
            }
        }
        Json::Null | Json::Bool(_) => {}
    }
    found
}

// -------------------------------------------------------------------------------------------
// `pattern`
// -------------------------------------------------------------------------------------------
//
// Schema patterns are ECMAScript regular expressions. Rather than take a regex dependency, each
// pattern the pinned schemas contain has a hand-written equivalent, and any other is unsupported.
// All of them are anchored at both ends, so each matches the whole string; ECMAScript's `$` does
// not accept a trailing newline.

type Matcher = fn(&str) -> bool;

fn matcher(pattern: &str) -> Option<Matcher> {
    Some(match pattern {
        "^[0-9a-f]{40}$" => |text| lower_hex(text, 40),
        "^[0-9a-f]{64}$" => |text| lower_hex(text, 64),
        "^[a-z0-9][a-z0-9./_-]*$" => |text| {
            let letter_or_digit = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
            text.bytes().next().is_some_and(letter_or_digit)
                && text
                    .bytes()
                    .all(|byte| letter_or_digit(byte) || b"./_-".contains(&byte))
        },
        "^MEDUI-E[0-9]{3}$" => |text| {
            text.strip_prefix("MEDUI-E")
                .is_some_and(|code| code.len() == 3 && code.bytes().all(|b| b.is_ascii_digit()))
        },
        "^MEDUI-CASE-[A-Z0-9-]+$" => |text| case_id(text, "MEDUI-CASE-"),
        "^MEDUI-CONTRACT-CASE-[A-Z0-9-]+$" => |text| case_id(text, "MEDUI-CONTRACT-CASE-"),
        "^MEDUI-PROFILE-CASE-[A-Z0-9-]+$" => |text| case_id(text, "MEDUI-PROFILE-CASE-"),
        "^MEDUI-TEXT-CASE-[A-Z0-9-]+$" => |text| case_id(text, "MEDUI-TEXT-CASE-"),
        "^[A-Z][A-Za-z]*$" => |text| {
            text.bytes().next().is_some_and(|b| b.is_ascii_uppercase())
                && text.bytes().all(|b| b.is_ascii_alphabetic())
        },
        // `local_extensions[].entry` (MEDUI-DEC-010): `Name`, `Name.field` or `Name.field=Member`,
        // no segment starting with `Zz`/`zz`, and no `MEDUI-` prefix.
        r"^(?!MEDUI-)(?!Zz|zz)[A-Za-z0-9_-]+(?:\.(?!Zz|zz)[A-Za-z0-9_-]+(?:=(?!Zz|zz)[A-Za-z0-9_-]+)?)?$" => {
            |text| local_extension_entry(text)
        }
        r"^(?:https://github\.com/Compliatory/MedUI/(?:issues|pull)/[1-9][0-9]*|MEDUI-DEC-[0-9]{3})$" => {
            |text| local_extension_proposal(text)
        }
        r"^[^/]+\.medui$" => |text| {
            text.strip_suffix(".medui")
                .is_some_and(|stem| !stem.is_empty() && !stem.contains('/'))
        },
        "^(0|-?[1-9][0-9]*)$" => |text| {
            let digits = text.strip_prefix('-').unwrap_or(text);
            text == "0"
                || (digits.bytes().next().is_some_and(|b| b != b'0')
                    && digits.bytes().all(|b| b.is_ascii_digit()))
        },
        _ => return None,
    })
}

fn local_extension_entry(text: &str) -> bool {
    let segment = |part: &str| {
        !part.is_empty()
            && !part.starts_with("Zz")
            && !part.starts_with("zz")
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    };
    if text.starts_with("MEDUI-") {
        return false;
    }
    match text.split_once('.') {
        None => segment(text),
        Some((name, rest)) => {
            segment(name)
                && match rest.split_once('=') {
                    None => segment(rest),
                    Some((field, member)) => segment(field) && segment(member),
                }
        }
    }
}

fn local_extension_proposal(text: &str) -> bool {
    if let Some(number) = text.strip_prefix("MEDUI-DEC-") {
        return number.len() == 3 && number.bytes().all(|b| b.is_ascii_digit());
    }
    ["https://github.com/Compliatory/MedUI/issues/", "https://github.com/Compliatory/MedUI/pull/"]
        .iter()
        .filter_map(|prefix| text.strip_prefix(prefix))
        .any(|number| {
            number.bytes().next().is_some_and(|b| (b'1'..=b'9').contains(&b))
                && number.bytes().all(|b| b.is_ascii_digit())
        })
}

fn lower_hex(text: &str, length: usize) -> bool {
    text.len() == length && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn case_id(text: &str, prefix: &str) -> bool {
    text.strip_prefix(prefix).is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Json {
        Json::parse(text, Path::new("value"))
    }

    fn problems(schema: &str, value: &str) -> Vec<String> {
        validate(&parse(value), &parse(schema))
    }

    #[test]
    fn refuses_what_it_does_not_implement() {
        for schema in [
            r#"{"oneOf": [{"type": "string"}]}"#,
            r#"{"properties": {"a": {"oneOf": []}}}"#,
            r#"{"items": {"format": "uri"}}"#,
            r#"{"anyOf": [{"not": {}}]}"#,
            r#"{"$defs": {"a": {"allOf": []}}}"#,
            r##"{"$ref": "#/enum/0", "enum": [{"oneOf": []}]}"##,
            r##"{"$ref": "#/$defs/missing"}"##,
            r#"{"$ref": "other.schema.json"}"#,
            r#"{"type": "float"}"#,
            r#"{"type": ["string", "null"]}"#,
            r#"{"additionalProperties": {"oneOf": []}}"#,
            r#"{"additionalProperties": 1}"#,
            r#"{"items": [{}]}"#,
            r#"{"minItems": "1"}"#,
            r#"{"pattern": "^a+$"}"#,
        ] {
            // `null` satisfies none of these by accident: the schema itself is what is refused.
            let found = problems(schema, "null");
            assert!(
                !found.is_empty() && found.iter().all(|f| f.starts_with("schema: ")),
                "{schema}: {found:?}"
            );
        }
        assert!(problems(r#"{"oneOf": []}"#, "1")[0].contains("unsupported schema keyword"));
    }

    #[test]
    fn enforces_each_keyword() {
        for (schema, valid, invalid) in [
            (r#"{"type": "integer"}"#, "1.0", "1.5"),
            (r#"{"type": "integer"}"#, "-1", "true"),
            (r#"{"type": "null"}"#, "null", "0"),
            (r#"{"type": "number"}"#, "1.5", r#""1.5""#),
            (
                r#"{"properties": {"a": {}}, "additionalProperties": {"type": "string"}}"#,
                r#"{"a": 1, "b": "x"}"#,
                r#"{"b": 1}"#,
            ),
            (r#"{"type": "boolean"}"#, "false", "0"),
            (r#"{"required": ["a"]}"#, r#"{"a": null}"#, "{}"),
            (
                r#"{"properties": {"a": {}}, "additionalProperties": false}"#,
                r#"{"a": 1}"#,
                r#"{"b": 1}"#,
            ),
            (r#"{"items": {"type": "string"}}"#, r#"["a"]"#, "[1]"),
            (r#"{"minItems": 1}"#, "[1]", "[]"),
            (r#"{"contains": {"const": 1}}"#, "[0, 1]", "[0]"),
            (r#"{"contains": {"const": 1}}"#, "[1]", "[]"),
            (r#"{"maxItems": 1}"#, "[1]", "[1, 2]"),
            (r#"{"uniqueItems": true}"#, "[1, true]", "[1, 1.0]"),
            (r#"{"minLength": 2}"#, r#""éé""#, r#""é""#),
            (r#"{"minimum": 0}"#, "0", "-0.5"),
            (r#"{"maximum": 2}"#, "2.0", "3"),
            (r#"{"enum": [1, "a"]}"#, "1.0", "true"),
            (
                r#"{"const": {"a": 1, "b": 2}}"#,
                r#"{"b": 2, "a": 1}"#,
                "{}",
            ),
            (
                r#"{"anyOf": [{"type": "null"}, {"const": "x"}]}"#,
                r#""x""#,
                r#""y""#,
            ),
            (
                r##"{"$ref": "#/$defs/a~1b", "$defs": {"a/b": {"type": "string"}}}"##,
                r#""x""#,
                "1",
            ),
            (
                r##"{"items": {"$ref": "#/$defs/n"}, "$defs": {"n": {"type": "array", "items": {"$ref": "#/$defs/n"}}}}"##,
                "[[[]]]",
                "[[1]]",
            ),
        ] {
            assert_eq!(problems(schema, valid), [""; 0], "{schema} {valid}");
            assert!(!problems(schema, invalid).is_empty(), "{schema} {invalid}");
        }
        let circular = r##"{"$ref": "#/$defs/a", "$defs": {"a": {"$ref": "#/$defs/a"}}}"##;
        assert!(!problems(circular, "1").is_empty());
    }

    #[test]
    fn patterns_match_the_whole_string() {
        let hex = "0".repeat(40);
        for (pattern, valid, invalid) in [
            (
                "^[0-9a-f]{40}$",
                vec![hex.as_str()],
                vec![&hex[1..], "A000000000000000000000000000000000000000"],
            ),
            (
                "^[a-z0-9][a-z0-9./_-]*$",
                vec!["a", "0./_-"],
                vec!["", "-a", "aA", "a\n"],
            ),
            (
                "^MEDUI-E[0-9]{3}$",
                vec!["MEDUI-E011"],
                vec!["MEDUI-E11", "xMEDUI-E011"],
            ),
            (
                "^MEDUI-CASE-[A-Z0-9-]+$",
                vec!["MEDUI-CASE-A-1"],
                vec!["MEDUI-CASE-", "MEDUI-CASE-a"],
            ),
            (
                r"^[^/]+\.medui$",
                vec!["a.medui", "..medui"],
                vec![".medui", "a/b.medui", "axmedui", "a.medui\n"],
            ),
            (
                "^MEDUI-TEXT-CASE-[A-Z0-9-]+$",
                vec!["MEDUI-TEXT-CASE-A"],
                vec!["MEDUI-TEXT-CASE-", "MEDUI-CASE-A"],
            ),
            (
                "^[A-Z][A-Za-z]*$",
                vec!["Bounds", "A"],
                vec!["", "bounds", "A1", "A-b", "A\n"],
            ),
            (
                r"^(?!MEDUI-)(?!Zz|zz)[A-Za-z0-9_-]+(?:\.(?!Zz|zz)[A-Za-z0-9_-]+(?:=(?!Zz|zz)[A-Za-z0-9_-]+)?)?$",
                vec!["Gauge", "Label.tooltip", "Clock.format=Wide", "TRUSTSC-X001", "a-b_c.d=e"],
                vec![
                    "", "MEDUI-E001", "Zzgauge", "zz", "Label.Zzfield", "Label.f=zzm", "A.", "A.b.c",
                    "A=b", "A.b=", "a\n", "a b",
                ],
            ),
            (
                r"^(?:https://github\.com/Compliatory/MedUI/(?:issues|pull)/[1-9][0-9]*|MEDUI-DEC-[0-9]{3})$",
                vec![
                    "https://github.com/Compliatory/MedUI/issues/32",
                    "https://github.com/Compliatory/MedUI/pull/7",
                    "MEDUI-DEC-010",
                ],
                vec![
                    "Compliatory/MedUI#32",
                    "https://github.com/Compliatory/MedUI/issues/0",
                    "https://github.com/Compliatory/MedUI/issues/",
                    "https://github.com/Compliatory/MduX/issues/1",
                    "MEDUI-DEC-10",
                    "MEDUI-DEC-0100",
                    "https://github.com/Compliatory/MedUI/issues/1\n",
                ],
            ),
            (
                "^(0|-?[1-9][0-9]*)$",
                vec!["0", "7", "-10"],
                vec!["", "-", "-0", "01", "1.0", "+1"],
            ),
        ] {
            let matches = matcher(pattern).expect("a supported pattern");
            for text in valid {
                assert!(matches(text), "{pattern} {text:?}");
            }
            for text in invalid {
                assert!(!matches(text), "{pattern} {text:?}");
            }
        }
    }
}
