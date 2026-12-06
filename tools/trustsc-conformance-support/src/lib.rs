//! What every harness over the pinned `Compliatory/MedUI` checkout shares: reading
//! `medui-conformance.toml`, locating the corpus, verifying its revision, reading its JSON and
//! validating documents against its schemas.
//!
//! A development-only crate: it is a dev-dependency of test targets and is linked into no library
//! or binary. It has no dependencies. Every failure is a panic, which is how a test reports it.

#![forbid(unsafe_code)]

use std::{
    cmp::Ordering,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

mod extensions;
mod schema;
pub use schema::{check_schema, validate, validate_consumer_manifest};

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
    /// Declared `local_extensions` (MEDUI-DEC-010) as `(entry, proposal)`, in manifest order;
    /// empty when the manifest has no such key.
    pub local_extensions: Vec<(String, String)>,
}

impl Manifest {
    /// Reads this repository's own manifest through [`parse_toml`], and refuses anything this
    /// harness does not recognise instead of silently ignoring it. The pinned schema is applied
    /// separately, by [`validate_consumer_manifest`], because that needs the checkout.
    pub fn read(path: &Path) -> Manifest {
        let text = fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("{} should read: {error}", path.display()));
        Manifest::from_document(&parse_toml(&text, path), path)
    }

    fn from_document(document: &Json, path: &Path) -> Manifest {
        for (key, _) in document.members(path) {
            match key.as_str() {
                "repository" | "version" | "commit" | "capabilities" | "positions" | "profiles"
                | "local_extensions" => {}
                other => panic!(
                    "{}: unknown key {other:?}; update this harness when the manifest grows a key",
                    path.display()
                ),
            }
        }

        let commit = document.get(path, "commit").string(path).to_string();
        assert!(
            commit.len() == 40 && commit.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "{} must pin a 40-character commit SHA, got {commit:?}",
            path.display()
        );
        let capabilities: Vec<String> = document
            .get(path, "capabilities")
            .array(path)
            .iter()
            .map(|capability| capability.string(path).to_string())
            .collect();
        assert!(
            !capabilities.is_empty(),
            "{} declares no capabilities, so this suite would assert nothing. Remove the pin or \
             claim a phase.",
            path.display()
        );
        let positions = match document.get(path, "positions").string(path) {
            "full" => Positions::Full,
            "line-only" => Positions::LineOnly,
            "none" => Positions::None,
            other => panic!(
                "{}: positions must be \"full\", \"line-only\" or \"none\", got {other:?}",
                path.display()
            ),
        };

        Manifest {
            commit,
            capabilities,
            positions,
            profiles: document
                .optional("profiles")
                .map(|claims| profile_claims(claims, path))
                .unwrap_or_default(),
            local_extensions: document
                .optional("local_extensions")
                .map(|items| local_extension_claims(items, path))
                .unwrap_or_default(),
        }
    }
}

/// The schema's array of `{ entry, proposal }` objects; their rules are checked by
/// [`validate_consumer_manifest`].
fn local_extension_claims(value: &Json, path: &Path) -> Vec<(String, String)> {
    value
        .array(path)
        .iter()
        .map(|item| {
            assert!(
                item.members(path).len() == 2,
                "{}: a local extension is one `entry` and one `proposal`, got {item:?}",
                path.display()
            );
            (
                item.get(path, "entry").string(path).to_string(),
                item.get(path, "proposal").string(path).to_string(),
            )
        })
        .collect()
}

/// The schema's array of `{ id, version }` objects, nonempty and without duplicates.
fn profile_claims(value: &Json, path: &Path) -> Vec<String> {
    let mut claims: Vec<String> = Vec::new();
    for profile in value.array(path) {
        assert!(
            profile.members(path).len() == 2 && profile.get(path, "version").integer(path) == 1,
            "{}: a profile is one `id` and `version = 1`, got {profile:?}",
            path.display()
        );
        let id = profile.get(path, "id").string(path);
        assert!(
            PROFILE_IDS.contains(&id),
            "{}: unknown profile id {id:?}",
            path.display()
        );
        assert!(
            !claims.iter().any(|claim| claim == id),
            "{}: duplicate profile claim {id:?}",
            path.display()
        );
        claims.push(id.to_string());
    }
    assert!(
        !claims.is_empty(),
        "{}: `profiles` is nonempty when present",
        path.display()
    );
    claims
}

// -------------------------------------------------------------------------------------------
// The TOML subset medui-conformance.toml is written in
// -------------------------------------------------------------------------------------------

/// Parses the manifest's TOML into the structure the pinned schema describes. Not a general TOML
/// parser: one `key = value` per line and whole-line comments, where a value is a basic string
/// without escapes, a decimal integer, an array or an inline table. Everything else is a panic.
pub fn parse_toml(text: &str, path: &Path) -> Json {
    let mut members: Vec<(String, Json)> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let refuse =
            |why: &str| -> ! { panic!("{}:{}: {why}: {line:?}", path.display(), index + 1) };
        let Some((key, mut rest)) = line.split_once('=') else {
            refuse("expected `key = value`")
        };
        let key = key.trim();
        if !is_bare_key(key) {
            refuse("expected a bare key")
        }
        if members.iter().any(|(name, _)| name == key) {
            refuse("duplicate key")
        }
        match toml_value(&mut rest) {
            Some(value) if rest.trim().is_empty() => members.push((key.to_string(), value)),
            _ => refuse("unsupported value"),
        }
    }
    Json::Obj(members)
}

fn is_bare_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// Consumes one value from the front of `rest`; `None` when it is outside the subset.
fn toml_value(rest: &mut &str) -> Option<Json> {
    let text = rest.trim_start();
    if let Some(text) = text.strip_prefix('"') {
        let (string, tail) = text.split_once('"')?;
        *rest = tail;
        (!string.contains('\\')).then(|| Json::Str(string.to_string()))
    } else if let Some(mut text) = text.strip_prefix('[') {
        let mut values = Vec::new();
        loop {
            if let Some(tail) = text.trim_start().strip_prefix(']') {
                *rest = tail;
                return Some(Json::Arr(values));
            }
            values.push(toml_value(&mut text)?);
            text = text.trim_start();
            if !text.starts_with(']') {
                text = text.strip_prefix(',')?;
            }
        }
    } else if let Some(mut text) = text.strip_prefix('{') {
        let mut members: Vec<(String, Json)> = Vec::new();
        if let Some(tail) = text.trim_start().strip_prefix('}') {
            *rest = tail;
            return Some(Json::Obj(members));
        }
        loop {
            let (key, value) = text.split_once('=')?;
            let key = key.trim();
            if !is_bare_key(key) || members.iter().any(|(name, _)| name == key) {
                return None;
            }
            text = value;
            members.push((key.to_string(), toml_value(&mut text)?));
            text = text.trim_start();
            if let Some(tail) = text.strip_prefix('}') {
                *rest = tail;
                return Some(Json::Obj(members));
            }
            // TOML allows no trailing comma in an inline table: a key must follow.
            text = text.strip_prefix(',')?;
        }
    } else {
        let end = text
            .find(|c: char| !(c.is_ascii_digit() || c == '-'))
            .unwrap_or(text.len());
        let (number, tail) = text.split_at(end);
        *rest = tail;
        // TOML forbids leading zeroes, which `str::parse` accepts.
        let magnitude = number.strip_prefix('-').unwrap_or(number);
        if magnitude.len() > 1 && magnitude.starts_with('0') {
            return None;
        }
        number.parse().ok().map(Json::Int)
    }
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
// A strict reader for the corpus's JSON
// -------------------------------------------------------------------------------------------
//
// The harnesses live in governed crates, which take no third-party dependencies (AGENTS.md trust
// zones), so rather than pull in `serde_json` this reads JSON itself. It is strict on purpose:
// anything malformed, a duplicate member or a number it cannot hold fails loudly instead of being
// silently misread into a vacuous pass.

/// A parsed value. Equality is that of [`json_equal`].
#[derive(Debug, Clone)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    /// A number written with a fraction or an exponent; always finite when parsed.
    Float(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl PartialEq for Json {
    fn eq(&self, other: &Json) -> bool {
        match (self, other) {
            (Json::Null, Json::Null) => true,
            (Json::Bool(a), Json::Bool(b)) => a == b,
            (Json::Int(_) | Json::Float(_), Json::Int(_) | Json::Float(_)) => {
                compare_numbers(self, other) == Some(Ordering::Equal)
            }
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

/// Structural JSON equality: the order of object members is irrelevant, numbers compare by value
/// whether written as integers or not, and a boolean never equals a number.
pub fn json_equal(a: &Json, b: &Json) -> bool {
    a == b
}

/// The exact order of two numbers, without rounding an integer through `f64`; `None` when either
/// value is not a number.
fn compare_numbers(a: &Json, b: &Json) -> Option<Ordering> {
    fn mixed(int: i64, float: f64) -> Option<Ordering> {
        const LIMIT: f64 = 9_223_372_036_854_775_808.0; // 2^63
        if float.is_nan() {
            None
        } else if float >= LIMIT {
            Some(Ordering::Less)
        } else if float < -LIMIT {
            Some(Ordering::Greater)
        } else {
            let whole = float.trunc();
            match int.cmp(&(whole as i64)) {
                Ordering::Equal => 0.0.partial_cmp(&(float - whole)),
                order => Some(order),
            }
        }
    }
    match (a, b) {
        (Json::Int(a), Json::Int(b)) => Some(a.cmp(b)),
        (Json::Float(a), Json::Float(b)) => a.partial_cmp(b),
        (Json::Int(a), Json::Float(b)) => mixed(*a, *b),
        (Json::Float(a), Json::Int(b)) => mixed(*b, *a).map(Ordering::reverse),
        _ => None,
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
        b'-' | b'0'..=b'9' => parse_number(bytes, at, path),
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
    let mut value = String::new();
    let mut start = *at;
    loop {
        let Some(&byte) = bytes.get(*at) else {
            panic!("{}: unterminated string", path.display())
        };
        assert!(
            byte >= 0x20,
            "{}: unescaped control character at byte {at}",
            path.display()
        );
        if byte != b'"' && byte != b'\\' {
            *at += 1;
            continue;
        }
        value.push_str(
            std::str::from_utf8(&bytes[start..*at])
                .unwrap_or_else(|error| panic!("{}: string is not UTF-8: {error}", path.display())),
        );
        *at += 1;
        if byte == b'"' {
            return value;
        }
        value.push(parse_escape(bytes, at, path));
        start = *at;
    }
}

/// The character an escape stands for, `at` pointing just past its backslash.
fn parse_escape(bytes: &[u8], at: &mut usize, path: &Path) -> char {
    let invalid = || -> ! { panic!("{}: invalid escape sequence", path.display()) };
    let Some(&kind) = bytes.get(*at) else {
        invalid()
    };
    *at += 1;
    match kind {
        b'"' => '"',
        b'\\' => '\\',
        b'/' => '/',
        b'b' => '\u{8}',
        b'f' => '\u{c}',
        b'n' => '\n',
        b'r' => '\r',
        b't' => '\t',
        b'u' => {
            let mut units = vec![hex4(bytes, at).unwrap_or_else(|| invalid())];
            if (0xD800..0xDC00).contains(&units[0]) && bytes[*at..].starts_with(b"\\u") {
                *at += 2;
                units.push(hex4(bytes, at).unwrap_or_else(|| invalid()));
            }
            // A lone surrogate is not a character, so a Rust string cannot hold it.
            match char::decode_utf16(units)
                .collect::<Result<Vec<_>, _>>()
                .as_deref()
            {
                Ok([character]) => *character,
                _ => invalid(),
            }
        }
        _ => invalid(),
    }
}

fn hex4(bytes: &[u8], at: &mut usize) -> Option<u16> {
    let digits = bytes.get(*at..*at + 4)?;
    if !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    *at += 4;
    u16::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()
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

fn parse_number(bytes: &[u8], at: &mut usize, path: &Path) -> Json {
    fn digits(bytes: &[u8], at: &mut usize) -> usize {
        let start = *at;
        while bytes.get(*at).is_some_and(u8::is_ascii_digit) {
            *at += 1;
        }
        *at - start
    }
    let start = *at;
    let invalid = || -> ! { panic!("{}: invalid number at byte {start}", path.display()) };
    if bytes[*at] == b'-' {
        *at += 1;
    }
    let leading_zero = bytes.get(*at) == Some(&b'0');
    let whole = digits(bytes, at);
    if whole == 0 || (leading_zero && whole > 1) {
        invalid();
    }
    let mut integral = true;
    if bytes.get(*at) == Some(&b'.') {
        *at += 1;
        integral = false;
        if digits(bytes, at) == 0 {
            invalid();
        }
    }
    if matches!(bytes.get(*at), Some(b'e' | b'E')) {
        *at += 1;
        integral = false;
        if matches!(bytes.get(*at), Some(b'+' | b'-')) {
            *at += 1;
        }
        if digits(bytes, at) == 0 {
            invalid();
        }
    }
    let text = std::str::from_utf8(&bytes[start..*at]).expect("digits are ASCII");
    if integral {
        Json::Int(text.parse().unwrap_or_else(|_| invalid()))
    } else {
        match text.parse::<f64>() {
            // Rounding must not turn the written number into another one.
            Ok(value) if value.is_finite() && decimal(text) == decimal(&format!("{value:e}")) => {
                Json::Float(value)
            }
            _ => invalid(),
        }
    }
}

/// The value a JSON number spells, as `(negative, significant digits, power of ten)`, so that two
/// spellings compare exactly; `None` when the exponent does not fit.
fn decimal(text: &str) -> Option<(bool, String, i64)> {
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    let (mantissa, exponent) = unsigned.split_once(['e', 'E']).unwrap_or((unsigned, "0"));
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{fraction}");
    let significant = digits.trim_matches('0');
    if significant.is_empty() {
        return Some((false, String::new(), 0));
    }
    let trailing_zeroes = digits.len() - digits.trim_end_matches('0').len();
    let power = exponent
        .parse::<i64>()
        .ok()?
        .checked_sub(i64::try_from(fraction.len()).ok()?)?
        .checked_add(i64::try_from(trailing_zeroes).ok()?)?;
    Some((text.starts_with('-'), significant.to_string(), power))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(profiles: &str) -> Manifest {
        let text = format!(
            "commit = \"{}\"\ncapabilities = [\"syntax\"]\npositions = \"full\"\nprofiles = {profiles}",
            "a".repeat(40)
        );
        let path = Path::new("manifest");
        Manifest::from_document(&parse_toml(&text, path), path)
    }

    fn panics<T>(run: impl FnOnce() -> T) -> bool {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).is_err()
    }

    #[test]
    fn reads_profile_tables() {
        assert_eq!(
            manifest(
                r#"[{ id = "MEDUI-PROFILE-RENDERED", version = 1 }, {version=1,id="MEDUI-PROFILE-PIXELS"},]"#
            )
            .profiles,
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
            r#"[{ id = "MEDUI-PROFILE-RENDERED", version = 1, }]"#,
            r#"[{ id = "MEDUI-PROFILE-RENDERED", version = 1 } { id = "MEDUI-PROFILE-PIXELS", version = 1 }]"#,
            r#"[{ id = "MEDUI-PROFILE-RENDERED", version = 1 }, { id = "MEDUI-PROFILE-RENDERED", version = 1 }]"#,
        ] {
            assert!(panics(|| manifest(value)), "{value} should be refused");
        }
    }

    #[test]
    fn toml_refuses_what_it_does_not_read() {
        for text in [
            "[table]",
            "key",
            "a = 1\na = 2",
            "a = \"x\" # trailing",
            "a = \"x\\n\"",
            "a = true",
            "a = 1.0",
            "a = 01",
            "a = -01",
            "a = { version = 01 }",
            "a = [1,,2]",
            "a = [,]",
            "a = [1",
            "a = { b = 1, b = 2 }",
        ] {
            assert!(
                panics(|| parse_toml(text, Path::new("manifest"))),
                "{text:?} should be refused"
            );
        }
    }

    fn parse(text: &str) -> Json {
        Json::parse(text, Path::new("value"))
    }

    #[test]
    fn json_numbers_compare_by_value() {
        for (a, b) in [
            ("1", "1.0"),
            ("-0", "0.0"),
            ("100", "1e2"),
            ("[1]", "[1.0]"),
            ("0.1", "10E-2"),
        ] {
            assert!(json_equal(&parse(a), &parse(b)), "{a} == {b}");
        }
        for (a, b) in [
            ("1", "1.5"),
            ("1", "true"),
            ("0", "false"),
            ("0.0", "null"),
            ("1", "\"1\""),
            // 2^53 + 1 is not an f64: rounding the integer would make these equal.
            ("9007199254740993", "9007199254740992.0"),
            ("9223372036854775807", "9.223372036854776e18"),
        ] {
            assert!(!json_equal(&parse(a), &parse(b)), "{a} != {b}");
        }
    }

    #[test]
    fn json_strings_decode_escapes() {
        assert_eq!(
            parse(r#""a\"\\\/\né😀""#),
            Json::Str("a\"\\/\n\u{e9}\u{1f600}".to_string())
        );
        for text in [
            r#""\x""#,
            r#""\u12""#,
            r#""\u+123""#,
            r#""\ud83d""#,
            r#""\ude00""#,
            r#""\ud83dA""#,
            "\"\n\"",
            "01",
            "1.",
            ".5",
            "1e",
            "1e999",
            // Each would read as a different number.
            "1.0000000000000001",
            "9007199254740993.0",
            "1e-400",
        ] {
            assert!(panics(|| parse(text)), "{text:?} should be refused");
        }
    }

    #[test]
    fn json_equality_ignores_member_order_only() {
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
