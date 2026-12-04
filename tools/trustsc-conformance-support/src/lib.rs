//! What every harness over the pinned `Compliatory/MedUI` checkout shares: reading
//! `medui-conformance.toml`, locating the corpus, verifying its revision and reading its JSON.
//!
//! A development-only crate: it is a dev-dependency of test targets and is linked into no library
//! or binary. It has no dependencies. Every failure is a panic, which is how a test reports it.

#![forbid(unsafe_code)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The pinned checkout, or `None` when a developer is running without one. Absent in CI this is a
/// hard failure: a claimed phase is never silently skipped where the evidence is produced.
pub fn conformance_root() -> Option<PathBuf> {
    match std::env::var_os("MEDUI_CONFORMANCE_DIR") {
        Some(value) => Some(PathBuf::from(value)),
        None if std::env::var_os("CI").is_some() => panic!(
            "MEDUI_CONFORMANCE_DIR is unset in CI. The pinned Compliatory/MedUI checkout is \
             required to substantiate the capabilities and profiles claimed in \
             medui-conformance.toml."
        ),
        None => {
            eprintln!(
                "MedUI conformance: SKIPPED — set MEDUI_CONFORMANCE_DIR to a checkout of the \
                 commit pinned in medui-conformance.toml to run the shared corpus locally."
            );
            None
        }
    }
}

/// Verifies that the cases came from the commit named in the conformance report. Using Git to
/// resolve `HEAD` also handles worktrees, symbolic refs, and packed refs without duplicating
/// Git's repository-layout rules here.
pub fn assert_checkout_matches(root: &Path, commit: &str) {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .unwrap_or_else(|error| {
            panic!(
                "cannot run git to verify the MedUI checkout at {}: {error}",
                root.display()
            )
        });
    assert!(
        output.status.success(),
        "cannot resolve HEAD for the MedUI checkout at {}: {}",
        root.display(),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    let resolved =
        String::from_utf8(output.stdout).expect("the MedUI checkout's commit id should be UTF-8");
    let resolved = resolved.trim();
    assert!(
        resolved.eq_ignore_ascii_case(commit),
        "MEDUI_CONFORMANCE_DIR is at {resolved}, but medui-conformance.toml pins {commit}"
    );
}

// -------------------------------------------------------------------------------------------
// medui-conformance.toml
// -------------------------------------------------------------------------------------------

/// The declared diagnostic position precision from `spec/diagnostics.md`.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Positions {
    /// Line and exact 1-based UTF-8 byte column; both pinned positions are checked.
    Full,
    /// Line only; the pinned line is checked and every column is required to be absent.
    LineOnly,
    /// Neither; both are required to be absent.
    None,
}

/// The profile ids `schemas/consumer-manifest.schema.json` defines, all at version 1.
const PROFILE_IDS: &[&str] = &[
    "MEDUI-PROFILE-RENDERED",
    "MEDUI-PROFILE-EVIDENCE",
    "MEDUI-PROFILE-INTERACTION",
    "MEDUI-PROFILE-BINDING",
    "MEDUI-PROFILE-PRESENTATION",
    "MEDUI-PROFILE-PIXELS",
];

#[derive(Debug)]
pub struct Manifest {
    pub commit: String,
    pub capabilities: Vec<String>,
    pub positions: Positions,
    /// Claimed profile ids, empty when the manifest has no `profiles` key. The reader admits only
    /// version 1, so the version is not kept.
    pub profiles: Vec<String>,
}

impl Manifest {
    /// A deliberately strict reader for this repository's own seven-key manifest rather than a
    /// general TOML parser: `crates/` takes no third-party dependencies, and anything this does
    /// not recognise is an error instead of a silently ignored line.
    pub fn read(path: &Path) -> Manifest {
        let text = fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("{} should read: {error}", path.display()));

        let mut commit = None;
        let mut capabilities = None;
        let mut positions = None;
        let mut profiles = None;
        let mut seen = Vec::new();

        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once(" = ").unwrap_or_else(|| {
                panic!(
                    "{}:{}: expected `key = value`, got {line:?}",
                    path.display(),
                    index + 1
                )
            });
            assert!(
                !seen.contains(&key),
                "{}:{}: duplicate key {key:?}",
                path.display(),
                index + 1
            );
            seen.push(key);
            match key {
                "commit" => commit = Some(unquote(path, index, value).to_string()),
                "capabilities" => capabilities = Some(string_array(path, index, value)),
                "positions" => {
                    positions = Some(match unquote(path, index, value) {
                        "full" => Positions::Full,
                        "line-only" => Positions::LineOnly,
                        "none" => Positions::None,
                        other => panic!(
                            "{}:{}: positions must be \"full\", \"line-only\" or \"none\", got \
                             {other:?}",
                            path.display(),
                            index + 1
                        ),
                    })
                }
                "profiles" => profiles = Some(profile_claims(path, index, value)),
                "repository" | "version" => {}
                other => panic!(
                    "{}:{}: unknown key {other:?}; update this harness when the manifest grows a key",
                    path.display(),
                    index + 1
                ),
            }
        }

        let commit = commit.unwrap_or_else(|| panic!("{} must pin a `commit`", path.display()));
        assert!(
            commit.len() == 40 && commit.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "{} must pin a 40-character commit SHA, got {commit:?}",
            path.display()
        );
        let capabilities = capabilities
            .unwrap_or_else(|| panic!("{} must declare `capabilities`", path.display()));
        assert!(
            !capabilities.is_empty(),
            "{} declares no capabilities, so this suite would assert nothing. Remove the pin or \
             claim a phase.",
            path.display()
        );

        Manifest {
            commit,
            capabilities,
            positions: positions
                .unwrap_or_else(|| panic!("{} must declare `positions`", path.display())),
            profiles: profiles.unwrap_or_default(),
        }
    }
}

fn unquote<'a>(path: &Path, index: usize, value: &'a str) -> &'a str {
    value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or_else(|| {
            panic!(
                "{}:{}: expected a quoted string, got {value:?}",
                path.display(),
                index + 1
            )
        })
}

fn string_array(path: &Path, index: usize, value: &str) -> Vec<String> {
    let inner = value
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or_else(|| {
            panic!(
                "{}:{}: expected an array, got {value:?}",
                path.display(),
                index + 1
            )
        });
    inner
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| unquote(path, index, entry).to_string())
        .collect()
}

/// `profiles = [{ id = "...", version = 1 }, ...]`: the schema's array of `{ id, version }`
/// objects, nonempty and without duplicates, written as TOML inline tables on one line.
fn profile_claims(path: &Path, index: usize, value: &str) -> Vec<String> {
    let refuse = |why: &str| -> ! { panic!("{}:{}: {why}: {value:?}", path.display(), index + 1) };
    let Some(mut rest) = value
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .map(str::trim)
    else {
        refuse("expected an array of profiles")
    };
    let mut claims: Vec<String> = Vec::new();
    while !rest.is_empty() {
        let Some((table, tail)) = rest
            .strip_prefix('{')
            .and_then(|rest| rest.split_once('}'))
        else {
            refuse("each profile is a `{ id = \"...\", version = 1 }` table")
        };
        let (mut id, mut version) = (None, None);
        for member in table.split(',') {
            match member.split_once('=').map(|(k, v)| (k.trim(), v.trim())) {
                Some(("id", value)) if id.is_none() => id = Some(unquote(path, index, value)),
                Some(("version", value)) if version.is_none() => version = Some(value),
                _ => refuse("a profile has one `id` and one `version`"),
            }
        }
        let (Some(id), Some("1")) = (id, version) else {
            refuse("a profile needs an `id` and `version = 1`")
        };
        if !PROFILE_IDS.contains(&id) {
            refuse("unknown profile id");
        }
        if claims.iter().any(|claim| claim == id) {
            refuse("duplicate profile claim");
        }
        claims.push(id.to_string());
        let tail = tail.trim_start();
        rest = match tail.strip_prefix(',') {
            Some(next) => next.trim_start(),
            None if tail.is_empty() => tail,
            None => refuse("expected `,` between profiles"),
        };
    }
    if claims.is_empty() {
        refuse("`profiles` is nonempty when present");
    }
    claims
}

// -------------------------------------------------------------------------------------------
// profiles/registry.json
// -------------------------------------------------------------------------------------------

/// The rules the pinned checkout's registry lists for version 1 of `profile`.
pub fn registry_rules(root: &Path, profile: &str) -> Vec<String> {
    let path = root.join("profiles").join("registry.json");
    let registry = Json::read(&path);
    let entry = registry
        .get(&path, "profiles")
        .array(&path)
        .iter()
        .find(|entry| {
            entry.get(&path, "id").string(&path) == profile
                && entry.get(&path, "version").integer(&path) == 1
        })
        .unwrap_or_else(|| panic!("{}: no {profile} version 1", path.display()));
    entry
        .get(&path, "rules")
        .array(&path)
        .iter()
        .map(|rule| rule.string(&path).to_string())
        .collect()
}

// -------------------------------------------------------------------------------------------
// A strict reader for the JSON subset the corpus cases and rendered vectors use
// -------------------------------------------------------------------------------------------
//
// The harnesses live in governed crates, which take no third-party dependencies (AGENTS.md trust
// zones), so rather than pull in `serde_json` this reads the small, schema-constrained shape those
// files use. It is strict on purpose: escapes and floats are rejected outright, so a file this
// cannot represent fails loudly instead of being silently misread into a vacuous pass.

/// A parsed value. Equality is that of JSON values: the order of object members is irrelevant.
#[derive(Debug, Clone)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl PartialEq for Json {
    fn eq(&self, other: &Json) -> bool {
        match (self, other) {
            (Json::Null, Json::Null) => true,
            (Json::Bool(a), Json::Bool(b)) => a == b,
            (Json::Int(a), Json::Int(b)) => a == b,
            (Json::Str(a), Json::Str(b)) => a == b,
            (Json::Arr(a), Json::Arr(b)) => a == b,
            // The parser refuses duplicate members, so equal length and inclusion suffice.
            (Json::Obj(a), Json::Obj(b)) => {
                a.len() == b.len() && a.iter().all(|member| b.contains(member))
            }
            _ => false,
        }
    }
}

impl Json {
    pub fn read(path: &Path) -> Json {
        let text = fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("{} should read: {error}", path.display()));
        Json::parse(&text, path)
    }

    pub fn parse(text: &str, path: &Path) -> Json {
        let bytes = text.as_bytes();
        let mut at = 0usize;
        let value = parse_value(bytes, &mut at, path);
        skip_whitespace(bytes, &mut at);
        assert_eq!(
            at,
            bytes.len(),
            "{}: trailing content after the top-level JSON value",
            path.display()
        );
        value
    }

    pub fn get(&self, path: &Path, key: &str) -> &Json {
        match self {
            Json::Obj(members) => members
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value)
                .unwrap_or_else(|| panic!("{}: missing required member {key:?}", path.display())),
            other => panic!("{}: expected an object, got {other:?}", path.display()),
        }
    }

    pub fn optional(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(members) => members
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn members(&self, path: &Path) -> &[(String, Json)] {
        match self {
            Json::Obj(members) => members,
            other => panic!("{}: expected an object, got {other:?}", path.display()),
        }
    }

    pub fn string(&self, path: &Path) -> &str {
        match self {
            Json::Str(value) => value,
            other => panic!("{}: expected a string, got {other:?}", path.display()),
        }
    }

    pub fn integer(&self, path: &Path) -> i64 {
        match self {
            Json::Int(value) => *value,
            other => panic!("{}: expected an integer, got {other:?}", path.display()),
        }
    }

    pub fn boolean(&self, path: &Path) -> bool {
        match self {
            Json::Bool(value) => *value,
            other => panic!("{}: expected a boolean, got {other:?}", path.display()),
        }
    }

    pub fn array(&self, path: &Path) -> &[Json] {
        match self {
            Json::Arr(values) => values,
            other => panic!("{}: expected an array, got {other:?}", path.display()),
        }
    }
}

fn skip_whitespace(bytes: &[u8], at: &mut usize) {
    while *at < bytes.len() && bytes[*at].is_ascii_whitespace() {
        *at += 1;
    }
}

fn expect_byte(bytes: &[u8], at: &mut usize, byte: u8, path: &Path) {
    skip_whitespace(bytes, at);
    assert!(
        *at < bytes.len() && bytes[*at] == byte,
        "{}: expected {:?} at byte {at}",
        path.display(),
        byte as char
    );
    *at += 1;
}

fn parse_value(bytes: &[u8], at: &mut usize, path: &Path) -> Json {
    skip_whitespace(bytes, at);
    assert!(
        *at < bytes.len(),
        "{}: unexpected end of input",
        path.display()
    );
    match bytes[*at] {
        b'{' => parse_object(bytes, at, path),
        b'[' => parse_array(bytes, at, path),
        b'"' => Json::Str(parse_string(bytes, at, path)),
        b't' | b'f' => parse_bool(bytes, at, path),
        b'n' => parse_null(bytes, at, path),
        b'-' | b'0'..=b'9' => parse_integer(bytes, at, path),
        other => panic!(
            "{}: unsupported JSON value starting with {:?} at byte {at}",
            path.display(),
            other as char
        ),
    }
}

fn parse_object(bytes: &[u8], at: &mut usize, path: &Path) -> Json {
    expect_byte(bytes, at, b'{', path);
    let mut members = Vec::new();
    skip_whitespace(bytes, at);
    if *at < bytes.len() && bytes[*at] == b'}' {
        *at += 1;
        return Json::Obj(members);
    }
    loop {
        skip_whitespace(bytes, at);
        let key = parse_string(bytes, at, path);
        expect_byte(bytes, at, b':', path);
        let value = parse_value(bytes, at, path);
        assert!(
            !members
                .iter()
                .any(|(name, _): &(String, Json)| name == &key),
            "{}: duplicate member {key:?}",
            path.display()
        );
        members.push((key, value));
        skip_whitespace(bytes, at);
        match bytes.get(*at) {
            Some(b',') => *at += 1,
            Some(b'}') => {
                *at += 1;
                return Json::Obj(members);
            }
            other => panic!(
                "{}: expected ',' or '}}' in object, got {other:?} at byte {at}",
                path.display()
            ),
        }
    }
}

fn parse_array(bytes: &[u8], at: &mut usize, path: &Path) -> Json {
    expect_byte(bytes, at, b'[', path);
    let mut values = Vec::new();
    skip_whitespace(bytes, at);
    if *at < bytes.len() && bytes[*at] == b']' {
        *at += 1;
        return Json::Arr(values);
    }
    loop {
        values.push(parse_value(bytes, at, path));
        skip_whitespace(bytes, at);
        match bytes.get(*at) {
            Some(b',') => *at += 1,
            Some(b']') => {
                *at += 1;
                return Json::Arr(values);
            }
            other => panic!(
                "{}: expected ',' or ']' in array, got {other:?} at byte {at}",
                path.display()
            ),
        }
    }
}

fn parse_string(bytes: &[u8], at: &mut usize, path: &Path) -> String {
    expect_byte(bytes, at, b'"', path);
    let start = *at;
    while *at < bytes.len() && bytes[*at] != b'"' {
        assert_ne!(
            bytes[*at],
            b'\\',
            "{}: escape sequences are not supported by this reader",
            path.display()
        );
        *at += 1;
    }
    assert!(*at < bytes.len(), "{}: unterminated string", path.display());
    let value = std::str::from_utf8(&bytes[start..*at])
        .unwrap_or_else(|error| panic!("{}: string is not UTF-8: {error}", path.display()))
        .to_string();
    *at += 1;
    value
}

fn parse_bool(bytes: &[u8], at: &mut usize, path: &Path) -> Json {
    if bytes[*at..].starts_with(b"true") {
        *at += 4;
        Json::Bool(true)
    } else if bytes[*at..].starts_with(b"false") {
        *at += 5;
        Json::Bool(false)
    } else {
        panic!("{}: invalid literal at byte {at}", path.display())
    }
}

fn parse_null(bytes: &[u8], at: &mut usize, path: &Path) -> Json {
    assert!(
        bytes[*at..].starts_with(b"null"),
        "{}: invalid literal at byte {at}",
        path.display()
    );
    *at += 4;
    Json::Null
}

fn parse_integer(bytes: &[u8], at: &mut usize, path: &Path) -> Json {
    let start = *at;
    if bytes[*at] == b'-' {
        *at += 1;
    }
    while *at < bytes.len() && bytes[*at].is_ascii_digit() {
        *at += 1;
    }
    // Only integers are expected; a float here means the file says something this reader would
    // otherwise round away.
    assert!(
        !matches!(bytes.get(*at), Some(b'.') | Some(b'e') | Some(b'E')),
        "{}: non-integer numbers are not supported by this reader",
        path.display()
    );
    let text = std::str::from_utf8(&bytes[start..*at]).expect("digits are ASCII");
    Json::Int(
        text.parse().unwrap_or_else(|error| {
            panic!("{}: invalid integer {text:?}: {error}", path.display())
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claims(value: &str) -> Vec<String> {
        profile_claims(Path::new("manifest"), 0, value)
    }

    #[test]
    fn reads_profile_tables() {
        assert_eq!(
            claims(
                r#"[{ id = "MEDUI-PROFILE-RENDERED", version = 1 }, {version=1,id="MEDUI-PROFILE-PIXELS"},]"#
            ),
            ["MEDUI-PROFILE-RENDERED", "MEDUI-PROFILE-PIXELS"]
        );
    }

    #[test]
    fn refuses_what_the_schema_refuses() {
        for value in [
            "[]",
            r#"["MEDUI-PROFILE-RENDERED"]"#,
            r#"[{ id = "MEDUI-PROFILE-RENDERED" }]"#,
            r#"[{ id = "MEDUI-PROFILE-RENDERED", version = 2 }]"#,
            r#"[{ id = "MEDUI-PROFILE-OTHER", version = 1 }]"#,
            r#"[{ id = "MEDUI-PROFILE-RENDERED", version = 1, extra = 1 }]"#,
            r#"[{ id = "MEDUI-PROFILE-RENDERED", version = 1 } { id = "MEDUI-PROFILE-PIXELS", version = 1 }]"#,
            r#"[{ id = "MEDUI-PROFILE-RENDERED", version = 1 }, { id = "MEDUI-PROFILE-RENDERED", version = 1 }]"#,
        ] {
            assert!(
                std::panic::catch_unwind(|| claims(value)).is_err(),
                "{value} should be refused"
            );
        }
    }

    #[test]
    fn json_equality_ignores_member_order_only() {
        let parse = |text: &str| Json::parse(text, Path::new("value"));
        let value = parse(r#"{"a": null, "b": [1, 2]}"#);
        assert_eq!(value, parse(r#"{"b": [1, 2], "a": null}"#));
        for other in [
            r#"{"a": null, "b": [2, 1]}"#,
            r#"{"a": false, "b": [1, 2]}"#,
            r#"{"b": [1, 2]}"#,
        ] {
            assert_ne!(value, parse(other));
        }
    }
}
