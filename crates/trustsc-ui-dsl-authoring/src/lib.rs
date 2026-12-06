#![forbid(unsafe_code)]

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::Path,
};

use trustsc_core::TrustScResult;
use trustsc_image_schema::ImagePackage;
use trustsc_text_schema::{NumericGlyphSet, TextPackage};
use trustsc_ui::{ClockFormat, CvCheckKind, LayoutKind, SystemEvent, THEME_COLORS};

/// Glyph set the `Clock` widget renders from (digits, `-`, `:`, space in the standard package).
/// Kept in sync with `trustsc::DEFAULT_STANDARD_DIGITS_GLYPH_SET_ID`.
pub const CLOCK_GLYPH_SET_ID: &str = "SET-ASCII-DIGITS";

/// Glyph set `TextInput` operator entry renders from when `charset: AsciiText` is declared or
/// defaulted (printable ASCII in the standard package). Kept in sync with
/// `trustsc::STANDARD_ASCII_TEXT_GLYPH_SET_ID` (ADR-015).
pub const ASCII_TEXT_GLYPH_SET_ID: &str = "SET-ASCII-TEXT";

/// The approved text packages a screen compiles against: every static label budget checks the
/// `standard` package (all locales), while `NumericDisplay` templates resolve across the
/// `displays` packages with unique-match semantics (ADR-014 — zero matches and multiple
/// matches are both compile errors, so resolution stays deterministic). `displays` may be
/// empty for screens without numeric displays.
#[derive(Clone, Copy)]
pub struct TextPackages<'a> {
    pub standard: &'a TextPackage,
    pub displays: &'a [&'a TextPackage],
}

impl<'a> TextPackages<'a> {
    pub const fn standard_only(standard: &'a TextPackage) -> Self {
        Self {
            standard,
            displays: &[],
        }
    }

    pub const fn with_displays(
        standard: &'a TextPackage,
        displays: &'a [&'a TextPackage],
    ) -> Self {
        Self { standard, displays }
    }
}

/// Resolves a NumericDisplay template across all display packages: exactly one match required.
fn resolve_display_template<'a>(
    node_id: &str,
    template_id: &str,
    displays: &[&'a TextPackage],
) -> TrustScResult<&'a TextPackage> {
    let mut matches = displays
        .iter()
        .filter(|package| package.find_template(template_id).is_some());
    match (matches.next(), matches.next()) {
        (Some(package), None) => Ok(package),
        (None, _) => Err(coded(code::UNKNOWN_RESOURCE_ID, format!(
            "NumericDisplay {node_id} references unknown template {template_id} (searched {} display packages)",
            displays.len()
        ))),
        (Some(_), Some(_)) => Err(coded(local_code::AMBIGUOUS_TEMPLATE, format!(
            "NumericDisplay {node_id} template {template_id} is ambiguous across display packages"
        ))),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CompileOptions {
    pub surface_width: u32,
    pub surface_height: u32,
    pub crate_path: &'static str,
}

impl CompileOptions {
    /// Generated code qualifies every type against `::trustsc` by default, so the including file
    /// needs no `use` statements (see `trustsc::include_medui_screen!`). Call `with_crate_path` to
    /// target a different root, e.g. in-crate tests that re-export the same types locally.
    pub const fn new(surface_width: u32, surface_height: u32) -> Self {
        Self {
            surface_width,
            surface_height,
            crate_path: "::trustsc",
        }
    }

    pub const fn with_crate_path(mut self, crate_path: &'static str) -> Self {
        self.crate_path = crate_path;
        self
    }
}

/// Approved image packages available to `img("...")` references (ADR-014). Empty for screens
/// without `Image` nodes — they compile exactly as before.
#[derive(Clone, Copy, Debug, Default)]
pub struct ImagePackages<'a> {
    pub images: &'a [ImagePackage],
}

impl<'a> ImagePackages<'a> {
    pub const fn none() -> Self {
        Self { images: &[] }
    }

    pub const fn new(images: &'a [ImagePackage]) -> Self {
        Self { images }
    }

    fn find(&self, image_id: &str) -> Option<&'a ImagePackage> {
        self.images.iter().find(|package| package.id == image_id)
    }
}

mod ast;
mod canonical;
mod catalog;
mod diagnostic;
mod examples;
mod grammar;
mod layout;
mod safety;
mod semantic;
mod serialize;
mod span;
mod text_budget;

pub use ast::{
    Align, CompiledNodeSpec, CompiledScreenSpec, ContainerDefinition, ContainerKind, Dimension, Distribute, GoldenReferenceSpec, LayoutDefinition, NodeDefinition, NodeKind, PackageApprovalSpec, RectSpec, SafetyCriticalDefinition, ScreenDefinition, ScreenItem, VAlign,
};
pub use canonical::{emit_screen_ir_json, emit_screen_package_json, screen_digest};
pub use examples::{DiagnosticExample, ExampleSetup, diagnostic_example};
use catalog::container_schemas;
pub use catalog::{
    ImageInfo, LocaleEntry, NumericTemplateInfo, PropDomain, PropSchema, TextKeyInfo,
    Contract, WidgetSchema, enumerate_images, enumerate_numeric_templates, enumerate_text_keys, row_schema,
    widget_catalog,
};
pub use layout::{LayoutOutcome, resolve_layout};
pub use safety::validate_safety;
pub use semantic::{SemanticInputs, SemanticTextPackage, analyze};
pub use serialize::serialize_screen;
pub use text_budget::{KeyMeasurement, LineMetrics, SuppliedText, check_supplied_text_budget};
pub use diagnostic::{
    DiagnosticInfo, RETIRED_DIAGNOSTICS, Severity, Diagnostic, code, diagnostic_info, diagnostics,
    local_code,
};
pub use grammar::{
    FIELD_DOMAINS, FILE_EXTENSION, LANGUAGE_NAME, PRODUCTIONS, Production, TOKENS, named_values,
};
pub use span::{FieldSpan, SourceSpans, Span};

use diagnostic::{coded, coded_at};

pub fn compile_medui_file_to_rust_module(
    input_path: impl AsRef<Path>,
    output_path: impl AsRef<Path>,
    options: CompileOptions,
    text_packages: TextPackages<'_>,
    image_packages: ImagePackages<'_>,
) -> TrustScResult<CompiledScreenSpec> {
    let input_path = input_path.as_ref();
    let output_path = output_path.as_ref();
    let bytes = fs::read(input_path).map_err(|error| {
        coded(code::SOURCE_UNREADABLE, format!(
            "failed to read MedUI source {}: {error}",
            input_path.display()
        ))
    })?;
    let source = decode_medui_source(&bytes)?;
    let compiled = compile_reporting_one_error(source, &options, text_packages, image_packages)?;
    let generated = emit_rust_module(&compiled, options.crate_path);

    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            coded(local_code::OUTPUT_UNWRITABLE, format!(
                "failed to create MedUI output directory {}: {error}",
                parent.display()
            ))
        })?;
    }
    fs::write(output_path, generated).map_err(|error| {
        coded(local_code::OUTPUT_UNWRITABLE, format!(
            "failed to write generated MedUI module {}: {error}",
            output_path.display()
        ))
    })?;

    Ok(compiled)
}

pub fn compile_medui_source_to_rust(
    source: &str,
    options: CompileOptions,
    text_packages: TextPackages<'_>,
    image_packages: ImagePackages<'_>,
) -> TrustScResult<String> {
    let compiled = compile_reporting_one_error(source, &options, text_packages, image_packages)?;
    Ok(emit_rust_module(&compiled, options.crate_path))
}

fn compile_reporting_one_error(
    source: &str,
    options: &CompileOptions,
    text_packages: TextPackages<'_>,
    image_packages: ImagePackages<'_>,
) -> TrustScResult<CompiledScreenSpec> {
    compile_medui_source(source, options, text_packages, image_packages)
        .map_err(|diagnostics| {
            // A single diagnostic keeps its own identity: this string-returning entry point is
            // what `build.rs` and the CLI use, and collapsing every failure to one catch-all code
            // would lose exactly what the raise sites were tagged to preserve. Only a genuine
            // multi-diagnostic join has no single identity to carry.
            match diagnostics.as_slice() {
                [] => coded(
                    code::UNEXPECTED_TOKEN,
                    "compilation failed with no diagnostics",
                ),
                [only] => coded(only.code, only.message.clone())
                    .with_position(only.line, only.column),
                // The first finding's identity and position, with every message.
                many @ [first, ..] => coded(
                    first.code,
                    many.iter()
                        .map(|diagnostic| diagnostic.message.as_str())
                        .collect::<Vec<_>>()
                        .join("; "),
                )
                .with_position(first.line, first.column),
            }
        })
}

/// What [`parse`] produces: the screen, or why there is none.
pub type ParseOutcome = Result<ScreenDefinition, Vec<Diagnostic>>;

/// The syntax phase. The same function as [`parse_medui_bytes`], under the phase's name.
pub fn parse(source: &[u8]) -> ParseOutcome {
    parse_medui_bytes(source)
}

/// Parses source bytes, reporting invalid UTF-8 as `MEDUI-E004` before parsing.
/// Diagnostic positions are 1-based line and UTF-8 byte column, including decoding failures.
/// File-based callers should use this entry point so encoding failures are distinct from I/O.
pub fn parse_medui_bytes(source: &[u8]) -> Result<ScreenDefinition, Vec<Diagnostic>> {
    let source = decode_medui_source(source)
        .map_err(|error| vec![Diagnostic::from_validation_error(&error)])?;
    parse_medui_source(source)
}

fn decode_medui_source(source: &[u8]) -> TrustScResult<&str> {
    std::str::from_utf8(source).map_err(|error| {
        let valid = &source[..error.valid_up_to()];
        let line_start = valid
            .iter()
            .rposition(|&byte| byte == b'\n')
            .map_or(0, |index| index + 1);
        let line = 1 + valid.iter().filter(|&&byte| byte == b'\n').count();
        coded_at(
            Span {
                line: saturate(line),
                column: saturate(valid.len() - line_start + 1),
            },
            code::SOURCE_NOT_UTF8,
            "MedUI source is not valid UTF-8",
        )
    })
}

/// Parses `.medui` source into its AST without compiling it — the entry point a GUI (MedUI
/// Studio, ADR-022) uses to load a screen for editing. The parser is fail-fast (one error stops
/// parsing), so the returned `Vec` currently always has length 1; it is `Vec` rather than a
/// single `Diagnostic` for forward compatibility with a future multi-error parser.
pub fn parse_medui_source(source: &str) -> Result<ScreenDefinition, Vec<Diagnostic>> {
    parse_screen(source).map_err(|error| vec![Diagnostic::from_validation_error(&error)])
}

/// Parses and compiles `.medui` source directly to a [`CompiledScreenSpec`] — resolved nodes,
/// absolute bounds and golden references as data, without generating or parsing Rust source text.
/// The structured counterpart of [`compile_medui_source_to_rust`], for tools (MedUI Studio,
/// ADR-022) that want the compiled shape without a code-generation round trip.
pub fn compile_medui_source(
    source: &str,
    options: &CompileOptions,
    text_packages: TextPackages<'_>,
    image_packages: ImagePackages<'_>,
) -> Result<CompiledScreenSpec, Vec<Diagnostic>> {
    let screen = parse_medui_source(source)?;
    compile_screen_definition(screen, options, text_packages, image_packages)
}

/// Compiles an already-parsed (and possibly GUI-edited) [`ScreenDefinition`] directly, without
/// round-tripping it through [`serialize_screen`](crate::serialize_screen) and re-parsing —
/// the entry point a MedUI Studio editor uses to validate the screen it is currently displaying.
pub fn compile_screen_definition(
    screen: ScreenDefinition,
    options: &CompileOptions,
    text_packages: TextPackages<'_>,
    image_packages: ImagePackages<'_>,
) -> Result<CompiledScreenSpec, Vec<Diagnostic>> {
    compile_screen(screen, *options, text_packages, image_packages)
}

fn saturate(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// One significant source line: its trimmed text and enough of the original to place any
/// sub-slice of it.
struct SourceLine<'a> {
    number: u32,
    raw: &'a str,
    text: &'a str,
}

impl SourceLine<'_> {
    /// The position of `part`, which must be a sub-slice of this line.
    fn span_of(&self, part: &str) -> Span {
        let offset = (part.as_ptr() as usize).saturating_sub(self.raw.as_ptr() as usize);
        Span {
            line: self.number,
            column: saturate(offset.min(self.raw.len()) + 1),
        }
    }

    fn span(&self) -> Span {
        self.span_of(self.text)
    }
}

/// The offset of a second token following a complete value, as in `width: 100px 100px;`.
/// Brackets, calls, quoted strings and comma-separated pairs are single values.
fn trailing_token_offset(value: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut quoted = false;
    let mut gap = false;
    let mut previous = None;
    for (offset, character) in value.char_indices() {
        if !quoted && depth == 0 {
            if character.is_whitespace() {
                gap = previous.is_some();
                continue;
            }
            if gap && character != ',' && previous != Some(',') {
                return Some(offset);
            }
        }
        gap = false;
        match character {
            '"' => quoted = !quoted,
            '(' | '[' if !quoted => depth += 1,
            ')' | ']' if !quoted => depth = depth.saturating_sub(1),
            _ => {}
        }
        previous = Some(character);
    }
    None
}

/// The offset of the first `;` outside quotes, brackets and calls, and whether the quotes and
/// brackets left open before it (or before the end of `text`) are all closed.
fn field_terminator(text: &str) -> (Option<usize>, bool) {
    let mut depth = 0usize;
    let mut quoted = false;
    for (offset, character) in text.char_indices() {
        match character {
            '"' => quoted = !quoted,
            '(' | '[' if !quoted => depth += 1,
            ')' | ']' if !quoted => depth = depth.saturating_sub(1),
            ';' if !quoted && depth == 0 => return (Some(offset), true),
            _ => {}
        }
    }
    (None, !quoted && depth == 0)
}

/// Splits a `key: value;` line, recording where the key, the value and any list element start.
/// Exactly one `;` ends it. `next` is where the following token starts, which is where a missing
/// `;` is reported, as in the reference.
fn split_field<'a>(
    line: &SourceLine<'a>,
    description: &str,
    next: Span,
) -> TrustScResult<(&'a str, &'a str, FieldSpan)> {
    let (terminator, balanced) = field_terminator(line.text);
    // A value with an unclosed quote or bracket hides its `;`: leave it to the value's parser.
    let hidden = terminator.is_none() && !balanced && line.text.ends_with(';');
    let property_line = match terminator {
        Some(offset) => &line.text[..offset],
        None if hidden => &line.text[..line.text.len() - 1],
        None => line.text,
    };
    let (key, value) = property_line.split_once(':').ok_or_else(|| {
        coded_at(line.span(), code::UNEXPECTED_TOKEN, format!(
            "invalid {description} `{property_line}` at line {}",
            line.number
        ))
    })?;
    let key = key.trim();
    let value = value.trim();
    let missing_terminator = || {
        format!("expected `;` after the value of `{key}` at line {}", line.number)
    };
    if let Some(offset) = trailing_token_offset(value) {
        return Err(coded_at(
            line.span_of(&value[offset..]),
            code::UNEXPECTED_TOKEN,
            missing_terminator(),
        ));
    }
    match terminator {
        Some(offset) => {
            let rest = line.text[offset + 1..].trim_start();
            if !rest.is_empty() {
                return Err(coded_at(line.span_of(rest), code::UNEXPECTED_TOKEN, format!(
                    "unexpected `{rest}` after the `;` of `{key}` at line {}",
                    line.number
                )));
            }
        }
        None if hidden => {}
        // An incomplete value is reported by its own parser, as before.
        None if !balanced || value.is_empty() => {}
        None => return Err(coded_at(next, code::UNEXPECTED_TOKEN, missing_terminator())),
    }
    let elements = value
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .map(|inner| {
            inner
                .split(',')
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
                .map(|entry| line.span_of(entry))
                .collect()
        })
        .unwrap_or_default();
    let spans = FieldSpan {
        name: key.to_string(),
        key: line.span_of(key),
        value: line.span_of(value),
        elements,
    };
    Ok((key, value, spans))
}

/// Refuses a field its construct already declares, at the key of the repetition, so that no value is
/// silently dropped (the reference reads the first one).
fn refuse_repeated_field(
    spans: &SourceSpans,
    construct: &str,
    key: &str,
    field: &FieldSpan,
) -> TrustScResult<()> {
    if spans.field(key).is_none() {
        return Ok(());
    }
    Err(coded_at(field.key, code::UNEXPECTED_TOKEN, format!(
        "repeated {construct} property `{key}` at line {}",
        field.key.line
    )))
}

/// A parsed `@safety_critical` annotation waiting for the component it annotates.
struct PendingSafety {
    definition: SafetyCriticalDefinition,
    annotation: Span,
    cv_checks: Vec<Span>,
}

/// Adds an annotation line to the ones waiting for the next component: several on one component
/// ask for all their checks together, as in the reference.
fn annotate(pending: &mut Option<PendingSafety>, line: &SourceLine<'_>) -> TrustScResult<()> {
    let next = parse_safety_critical(line)?;
    match pending {
        None => *pending = Some(next),
        Some(pending) => {
            for (check, span) in next.definition.cv_checks.into_iter().zip(next.cv_checks) {
                if !pending.definition.cv_checks.contains(&check) {
                    pending.definition.cv_checks.push(check);
                    pending.cv_checks.push(span);
                }
            }
        }
    }
    Ok(())
}

/// Refuses an annotation that no component follows, rather than dropping it.
fn nothing_to_annotate(pending: &Option<PendingSafety>) -> TrustScResult<()> {
    match pending {
        None => Ok(()),
        Some(pending) => Err(coded_at(pending.annotation, code::UNEXPECTED_TOKEN, format!(
            "@safety_critical at line {} is followed by no component",
            pending.annotation.line
        ))),
    }
}

fn parse_screen(source: &str) -> TrustScResult<ScreenDefinition> {
    let lines = source
        .lines()
        .enumerate()
        .filter_map(|(index, raw)| {
            let text = raw.trim();
            (!text.is_empty() && !text.starts_with(LINE_COMMENT)).then_some(SourceLine {
                number: saturate(index + 1),
                raw,
                text,
            })
        })
        .collect::<Vec<_>>();

    if lines.len() < 3 {
        return Err(coded_at(
            lines.first().map_or(Span { line: 1, column: 1 }, SourceLine::span),
            code::UNEXPECTED_TOKEN,
            "MedUI source must contain a screen header, layout, and closing brace",
        ));
    }

    let mut spans = SourceSpans {
        keyword: Some(lines[0].span()),
        ..SourceSpans::default()
    };
    let screen_id = parse_screen_header(&lines[0])?;
    let layout = parse_layout(&lines[1])?;
    spans.fields.push(FieldSpan {
        name: "layout".to_string(),
        key: lines[1].span(),
        value: lines[1].span(),
        elements: Vec::new(),
    });
    let mut items = Vec::new();
    let mut node_ids = Vec::new();
    let mut pending_safety: Option<PendingSafety> = None;
    let mut cursor = 2usize;
    // Where the source ends: the position of whatever a truncated source is missing.
    let end = Span {
        line: saturate(source.matches('\n').count() + 1),
        column: saturate(source.len() - source.rfind('\n').map_or(0, |at| at + 1) + 1),
    };
    let mut closed = false;

    // Optional `surface: <W>px, <H>px;` pin immediately after the layout line (ADR-014).
    let mut declared_surface = None;
    if cursor < lines.len() && lines[cursor].text.starts_with("surface:") {
        let next = lines.get(cursor + 1).map_or(end, SourceLine::span);
        let (_, value, field) = split_field(&lines[cursor], "surface declaration", next)?;
        declared_surface = Some(parse_surface(field.value, value)?);
        spans.fields.push(field);
        cursor += 1;
    }

    while cursor < lines.len() {
        let line = &lines[cursor];
        if line.text == "}" {
            nothing_to_annotate(&pending_safety)?;
            if cursor != lines.len() - 1 {
                return Err(coded_at(lines[cursor + 1].span(), code::UNEXPECTED_TOKEN, format!(
                    "unexpected content after screen closing brace at line {}",
                    line.number
                )));
            }
            closed = true;
            break;
        }

        if line.text.starts_with("@safety_critical(") {
            annotate(&mut pending_safety, line)?;
            cursor += 1;
            continue;
        }

        if let Some(keyword) = container_keyword(line) {
            let (container, next_cursor) = parse_container(
                &lines,
                cursor,
                keyword,
                pending_safety.take(),
                Nesting::default(),
                end,
                &mut node_ids,
            )?;
            items.push(ScreenItem::Container(container));
            cursor = next_cursor;
            continue;
        }

        let component_kind = parse_component_start(line)?;
        cursor += 1;

        let properties_start = cursor;
        while cursor < lines.len() && lines[cursor].text != "}" {
            cursor += 1;
        }
        let properties = &lines[properties_start..cursor];
        let closing = lines.get(cursor).map_or(end, SourceLine::span);
        cursor += usize::from(cursor < lines.len());

        let node = parse_component_properties(
            line.span(),
            component_kind,
            pending_safety.take(),
            properties,
            closing,
            &mut node_ids,
        )?;
        items.push(ScreenItem::Component(node));
    }

    nothing_to_annotate(&pending_safety)?;
    if items.is_empty() {
        return Err(coded_at(
            spans.keyword,
            code::MISSING_FIELD,
            "MedUI screen must declare at least one component",
        ));
    }

    if !closed {
        return Err(coded_at(end, code::UNEXPECTED_TOKEN, format!(
            "screen {screen_id} is missing its closing brace"
        )));
    }

    validate_authored_node_ids(&mut node_ids)?;
    Ok(ScreenDefinition {
        id: screen_id,
        layout,
        declared_surface,
        items,
        spans,
    })
}

/// The most containers that may enclose each other, `Row` included, the screen's `layout:` not
/// counted. It also bounds the parser's recursion.
pub const MAX_CONTAINER_DEPTH: usize = 4;

/// Where a container sits: how many containers enclose it, and whether one of them is a `Row`.
#[derive(Clone, Copy, Default)]
struct Nesting {
    containers: usize,
    inside_row: bool,
}

fn container_keyword(line: &SourceLine<'_>) -> Option<&'static str> {
    let name = line.text.strip_suffix('{')?.trim();
    container_schemas()
        .iter()
        .map(|schema| schema.kind_name)
        .find(|kind| *kind == name)
}

/// Parses the container whose `<keyword> {` line is `lines[start]`, with everything inside it.
/// Returns it and the cursor position after its closing brace. Refusals of the container itself
/// are made before its content is read, so a source nested too deeply is never descended into.
fn parse_container(
    lines: &[SourceLine<'_>],
    start: usize,
    keyword: &'static str,
    pending_safety: Option<PendingSafety>,
    nesting: Nesting,
    end: Span,
    node_ids: &mut Vec<(Span, String)>,
) -> TrustScResult<(ContainerDefinition, usize)> {
    let line_number = lines[start].number;
    let keyword_span = lines[start].span();
    let is_row = keyword == "Row";
    if is_row && nesting.inside_row {
        return Err(coded_at(keyword_span, code::NESTED_ROW, format!(
            "nested Row containers are not supported at line {line_number}"
        )));
    }
    let inner = Nesting {
        containers: nesting.containers + 1,
        inside_row: nesting.inside_row || is_row,
    };
    if inner.containers > MAX_CONTAINER_DEPTH {
        return Err(coded_at(keyword_span, code::UNEXPECTED_TOKEN, format!(
            "`{keyword}` nests containers {} deep at line {line_number}; at most {MAX_CONTAINER_DEPTH} are allowed",
            inner.containers
        )));
    }
    if is_row && pending_safety.is_some() {
        return Err(coded_at(keyword_span, code::FORBIDDEN_CONSTRUCT, format!(
            "@safety_critical cannot annotate a Row container at line {line_number}"
        )));
    }

    let mut spans = SourceSpans {
        keyword: Some(keyword_span),
        ..SourceSpans::default()
    };
    let safety_critical = pending_safety.map(|pending| {
        spans.annotation = Some(pending.annotation);
        spans.cv_checks = pending.cv_checks;
        pending.definition
    });
    // The catalog decides which fields a container has, as it does for components.
    let schema = container_schemas()
        .iter()
        .find(|schema| schema.kind_name == keyword)
        .expect("every container keyword has a schema");

    let mut cursor = start + 1;
    let mut id = None;
    let mut width = None;
    let mut height = None;
    let mut columns = None;
    let mut spacing = None;
    let mut align = Align::default();
    let mut distribute = Distribute::default();
    let mut valign = VAlign::default();
    let mut background = None;
    let mut requirement_id = None;
    let mut children = Vec::new();
    let mut pending_child_safety: Option<PendingSafety> = None;
    let mut closed = false;

    while cursor < lines.len() {
        let line = &lines[cursor];

        if line.text == "}" {
            nothing_to_annotate(&pending_child_safety)?;
            cursor += 1;
            closed = true;
            break;
        }

        if line.text.starts_with("@safety_critical(") {
            annotate(&mut pending_child_safety, line)?;
            cursor += 1;
            continue;
        }

        if let Some(child_keyword) = container_keyword(line) {
            let (child, next_cursor) = parse_container(
                lines,
                cursor,
                child_keyword,
                pending_child_safety.take(),
                inner,
                end,
                node_ids,
            )?;
            children.push(ScreenItem::Container(child));
            cursor = next_cursor;
            continue;
        }

        if line.text.ends_with('{') {
            let component_kind = parse_component_start(line)?;
            cursor += 1;

            let properties_start = cursor;
            while cursor < lines.len() && lines[cursor].text != "}" {
                cursor += 1;
            }
            let properties = &lines[properties_start..cursor];
            let closing = lines.get(cursor).map_or(end, SourceLine::span);
            cursor += usize::from(cursor < lines.len());

            let node = parse_component_properties(
                line.span(),
                component_kind,
                pending_child_safety.take(),
                properties,
                closing,
                node_ids,
            )?;
            children.push(ScreenItem::Component(node));
            continue;
        }

        // Scalar container property. An annotation does not reach past one to a later child.
        nothing_to_annotate(&pending_child_safety)?;
        let next = lines.get(cursor + 1).map_or(end, SourceLine::span);
        let (key, value, field) = split_field(line, &format!("{keyword} property"), next)?;
        let at = field.value;
        if !schema.properties.iter().any(|property| property.key == key) {
            return Err(coded_at(field.key, code::UNKNOWN_FIELD, format!(
                "unsupported {keyword} property `{key}` at line {}",
                line.number
            )));
        }
        refuse_repeated_field(&spans, keyword, key, &field)?;
        match key {
            "id" => id = Some((at, parse_identifier(at, &format!("{keyword} id"), value)?)),
            "width" => width = Some(parse_dimension(at, "width", value)?),
            "height" => height = Some(parse_dimension(at, "height", value)?),
            "columns" => columns = Some(parse_columns(at, value)?),
            "spacing" => spacing = Some(parse_px_allowing_zero(at, "spacing", value)?),
            "align" => align = parse_named(at, "align", value, ALIGNMENTS)?,
            "distribute" => distribute = parse_named(at, "distribute", value, DISTRIBUTIONS)?,
            "valign" => valign = parse_named(at, "valign", value, VERTICAL_ALIGNMENTS)?,
            "background" => background = Some(parse_color_token(at, "background", value)?),
            "requirement" => requirement_id = Some(parse_quoted(at, "requirement", value)?),
            other => unreachable!("`{other}` is in the {keyword} schema but has no parser"),
        }
        spans.fields.push(field);
        cursor += 1;
    }

    if !closed {
        return Err(coded_at(keyword_span, code::UNEXPECTED_TOKEN, format!(
            "{keyword} starting at line {line_number} is missing its closing brace"
        )));
    }

    let (id_span, id) = id.ok_or_else(|| {
        coded_at(keyword_span, code::MISSING_FIELD, format!("{keyword} at line {line_number} must declare `id`"))
    })?;
    require_fields(schema, &spans, keyword_span, &id)?;
    let kind = match keyword {
        "Row" => ContainerKind::Row {
            spacing: spacing.unwrap_or(0),
        },
        "Column" => ContainerKind::Column {
            width: required(width),
            spacing: spacing.unwrap_or(0),
            align,
            distribute,
            requirement_id,
        },
        "Grid" => ContainerKind::Grid {
            width: required(width),
            columns: required(columns),
            spacing: spacing.unwrap_or(0),
            align,
            requirement_id,
        },
        "Overlay" => ContainerKind::Overlay {
            width: required(width),
            align,
            valign,
            requirement_id,
        },
        other => unreachable!("`{other}` is not a container keyword"),
    };
    let height = required(height);
    // Only a Row must hold something; the other containers may be empty (ADR-029 §1).
    if is_row && children.is_empty() {
        return Err(coded_at(keyword_span, code::MISSING_FIELD, format!(
            "Row {id} must contain at least one component"
        )));
    }

    node_ids.push((id_span, id.clone()));
    Ok((
        ContainerDefinition {
            id,
            kind,
            height,
            background,
            safety_critical,
            children,
            spans,
        },
        cursor,
    ))
}

fn parse_screen_header(line: &SourceLine<'_>) -> TrustScResult<String> {
    let line_number = line.number;
    let at = line.span();
    let header = line
        .text
        .strip_prefix("Screen ")
        .and_then(|rest| rest.strip_suffix('{'))
        .map(str::trim)
        .ok_or_else(|| {
            coded_at(at, code::UNEXPECTED_TOKEN, format!(
                "expected `Screen <Name> {{` at line {line_number}"
            ))
        })?;
    parse_identifier(line.span_of(header), "screen id", header)
}

fn parse_layout(line: &SourceLine<'_>) -> TrustScResult<LayoutDefinition> {
    let line_number = line.number;
    let at = line.span();
    let payload = line
        .text
        .strip_prefix("layout:")
        .map(str::trim)
        .ok_or_else(|| {
            coded_at(
                at,
                code::UNEXPECTED_TOKEN,
                format!("expected layout declaration at line {line_number}"),
            )
        })?;
    let (kind_name, block) = payload.split_once('{').ok_or_else(|| {
        coded_at(at, code::UNEXPECTED_TOKEN, format!(
            "layout declaration must contain an inline block at line {line_number}"
        ))
    })?;
    let kind_name = kind_name.trim();
    let Some(&(_, layout_kind)) = LAYOUTS.iter().find(|(member, _)| *member == kind_name) else {
        return Err(coded_at(line.span_of(kind_name), local_code::UNSUPPORTED_LAYOUT, format!(
            "unsupported layout `{kind_name}` at line {line_number}"
        )));
    };
    let (spacing, padding) = parse_layout_block(line, block)?;

    Ok(LayoutDefinition {
        kind: layout_kind,
        spacing,
        padding,
    })
}

/// Parses what follows the `{` of the layout line: `spacing` and `padding`, each once and ended
/// by `;`, then `}` and at most one `;`. Returns `(spacing, padding)`.
fn parse_layout_block(line: &SourceLine<'_>, block: &str) -> TrustScResult<(u16, u16)> {
    let line_number = line.number;
    let unexpected = |part: &str, message: &str| {
        coded_at(
            line.span_of(part),
            code::UNEXPECTED_TOKEN,
            format!("{message} at line {line_number}"),
        )
    };
    let Some(close) = block.find('}') else {
        return Err(unexpected(&block[block.len()..], "layout block is missing its `}`"));
    };
    let (mut entries, after) = block.split_at(close);
    let after = after[1..].trim_start();
    let after = after.strip_prefix(';').unwrap_or(after).trim_start();
    if !after.is_empty() {
        return Err(unexpected(after, "unexpected content after the layout block"));
    }

    let mut spacing = None;
    let mut padding = None;
    while !entries.trim().is_empty() {
        let semicolon = entries.find(';');
        let entry = entries[..semicolon.unwrap_or(entries.len())].trim();
        if entry.is_empty() {
            return Err(unexpected(
                &entries[semicolon.unwrap_or(0)..],
                "expected a layout property, found `;`",
            ));
        }
        let (key, value) = entry
            .split_once(':')
            .ok_or_else(|| unexpected(entry, "invalid layout property"))?;
        let (key, value) = (key.trim(), value.trim());
        let slot = match key {
            "spacing" => &mut spacing,
            "padding" => &mut padding,
            _ => {
                return Err(coded_at(line.span_of(entry), code::UNKNOWN_FIELD, format!(
                    "unsupported layout property `{key}` at line {line_number}"
                )));
            }
        };
        if slot.is_some() {
            return Err(unexpected(entry, "repeated layout property"));
        }
        if let Some(offset) = trailing_token_offset(value) {
            return Err(unexpected(&value[offset..], "expected `;` in the layout block"));
        }
        *slot = Some(parse_px_allowing_zero(line.span_of(value), key, value)?);
        let Some(semicolon) = semicolon else {
            return Err(unexpected(
                &block[close..],
                "expected `;` after the last layout property",
            ));
        };
        entries = &entries[semicolon + 1..];
    }

    let require = |value: Option<u16>, key: &str| {
        value.ok_or_else(|| {
            coded_at(line.span(), code::MISSING_FIELD, format!(
                "layout block at line {line_number} must declare `{key}`"
            ))
        })
    };
    Ok((require(spacing, "spacing")?, require(padding, "padding")?))
}

/// The text between the brackets of `@safety_critical(cv_check: [...])`, after checking that the
/// whole line is that and nothing else. A `,` may follow the list, as in the reference.
fn annotation_checks<'a>(line: &SourceLine<'a>) -> TrustScResult<&'a str> {
    let line_number = line.number;
    let refused = |part: &str, code: &'static str, message: &str| {
        coded_at(line.span_of(part), code, format!(
            "{message} at line {line_number}; expected `@safety_critical(cv_check: [...])`"
        ))
    };
    let malformed = |part: &str| refused(part, code::UNEXPECTED_TOKEN, "malformed annotation");
    let is_name_part =
        |character: char| character.is_ascii_alphanumeric() || matches!(character, '_' | '-');
    let unknown_argument = |part: &str| {
        let name = &part[..part.find(|c| !is_name_part(c)).unwrap_or(part.len())];
        if name.is_empty() || name == "cv_check" {
            malformed(part)
        } else {
            refused(part, code::UNKNOWN_FIELD, &format!("unsupported argument `{name}`"))
        }
    };

    let text: &'a str = line.text;
    let arguments = text
        .strip_prefix("@safety_critical(")
        .ok_or_else(|| malformed(text))?
        .trim_start();
    let Some(rest) = arguments
        .strip_prefix("cv_check")
        .filter(|rest| !rest.starts_with(is_name_part))
    else {
        return Err(unknown_argument(arguments));
    };
    let rest = rest.trim_start();
    let rest = rest.strip_prefix(':').ok_or_else(|| malformed(rest))?.trim_start();
    let rest = rest.strip_prefix('[').ok_or_else(|| malformed(rest))?;
    let (checks, rest) = rest.split_once(']').ok_or_else(|| malformed(rest))?;
    let rest = rest.trim_start();
    let (comma, rest) = match rest.strip_prefix(',') {
        Some(rest) => (true, rest.trim_start()),
        None => (false, rest),
    };
    match rest.strip_prefix(')') {
        Some(after) if after.trim().is_empty() => Ok(checks),
        Some(after) => Err(refused(
            after.trim_start(),
            code::UNEXPECTED_TOKEN,
            "unexpected content after the annotation",
        )),
        None if comma => Err(unknown_argument(rest)),
        None => Err(malformed(rest)),
    }
}

fn parse_safety_critical(line: &SourceLine<'_>) -> TrustScResult<PendingSafety> {
    let line_number = line.number;
    let annotation = line.span();
    let checks_block = annotation_checks(line)?;
    let mut spans = Vec::new();
    let cv_checks = checks_block
        .split(',')
        .map(str::trim)
        .map(|entry| {
            let at = line.span_of(entry);
            spans.push(at);
            CV_CHECKS
                .iter()
                .find(|(member, _)| *member == entry)
                .map(|(_, check)| *check)
                .ok_or_else(|| {
                    coded_at(at, code::UNKNOWN_CV_CHECK, format!(
                        "unsupported CV check `{entry}` at line {line_number}"
                    ))
                })
        })
        .collect::<TrustScResult<Vec<_>>>()?;

    if cv_checks.is_empty() {
        return Err(coded_at(annotation, code::MISSING_FIELD, format!(
            "safety-critical annotation at line {line_number} must declare at least one CV check"
        )));
    }

    Ok(PendingSafety {
        definition: SafetyCriticalDefinition { cv_checks },
        annotation,
        cv_checks: spans,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ComponentKind {
    CriticalButton,
    VulkanViewport,
    SignalTrace,
    Label,
    Clock,
    NumericDisplay,
    StatusIndicator,
    Image,
    Button,
    TextInput,
}

/// Every leaf component the parser accepts.
const COMPONENT_KINDS: &[ComponentKind] = &[
    ComponentKind::CriticalButton,
    ComponentKind::VulkanViewport,
    ComponentKind::SignalTrace,
    ComponentKind::Label,
    ComponentKind::Clock,
    ComponentKind::NumericDisplay,
    ComponentKind::StatusIndicator,
    ComponentKind::Image,
    ComponentKind::Button,
    ComponentKind::TextInput,
];

impl ComponentKind {
    fn name(self) -> &'static str {
        match self {
            Self::CriticalButton => "CriticalButton",
            Self::VulkanViewport => "VulkanViewport",
            Self::SignalTrace => "SignalTrace",
            Self::Label => "Label",
            Self::Clock => "Clock",
            Self::NumericDisplay => "NumericDisplay",
            Self::StatusIndicator => "StatusIndicator",
            Self::Image => "Image",
            Self::Button => "Button",
            Self::TextInput => "TextInput",
        }
    }
}

fn parse_component_start(line: &SourceLine<'_>) -> TrustScResult<ComponentKind> {
    let line_number = line.number;
    let at = line.span();
    let kind = line
        .text
        .strip_suffix('{')
        .map(str::trim)
        .ok_or_else(|| {
            coded_at(
                at,
                code::UNEXPECTED_TOKEN,
                format!("expected component block at line {line_number}"),
            )
        })?;
    COMPONENT_KINDS
        .iter()
        .find(|component| component.name() == kind)
        .copied()
        .ok_or_else(|| {
            coded_at(at, code::UNKNOWN_COMPONENT, format!(
                "unsupported component `{kind}` at line {line_number}"
            ))
        })
}

fn parse_component_properties(
    keyword: Span,
    component_kind: ComponentKind,
    pending_safety: Option<PendingSafety>,
    properties: &[SourceLine<'_>],
    closing: Span,
    node_ids: &mut Vec<(Span, String)>,
) -> TrustScResult<NodeDefinition> {
    let line_number = keyword.line;
    let mut spans = SourceSpans {
        keyword: Some(keyword),
        ..SourceSpans::default()
    };
    let safety_critical = pending_safety.map(|pending| {
        spans.annotation = Some(pending.annotation);
        spans.cv_checks = pending.cv_checks;
        pending.definition
    });
    let mut id = None;
    let mut width = None;
    let mut height = None;
    let mut requirement_id = None;
    let mut label_text_key = None;
    let mut color_token = None;
    let mut on_press = None;
    let mut stream_source = None;
    let mut text_key = None;
    let mut clock_format = None;
    let mut template_id = None;
    let mut source = None;
    let mut state_text_keys = None;
    let mut color_tokens = None;
    let mut position = None;
    let mut max_length = None;
    let mut charset = None;

    // The catalog is what the pinned tables are compared with, so it is also what decides which
    // fields exist. `on_press` on an interactive widget keeps its own diagnostic below.
    let schema = widget_catalog()
        .iter()
        .find(|schema| schema.kind_name == component_kind.name())
        .expect("every component kind has a catalog entry");

    for (index, line) in properties.iter().enumerate() {
        let next = properties.get(index + 1).map_or(closing, SourceLine::span);
        let (key, value, field) = split_field(line, "property", next)?;
        let at = field.value;
        let interactive = matches!(
            component_kind,
            ComponentKind::Button | ComponentKind::TextInput
        );
        let defined = schema.properties.iter().any(|property| property.key == key);
        if !defined && !(interactive && key == "on_press") {
            return Err(coded_at(field.key, code::UNKNOWN_FIELD, format!(
                "unsupported property `{key}` on {} at line {}",
                schema.kind_name, line.number
            )));
        }
        refuse_repeated_field(&spans, schema.kind_name, key, &field)?;
        match key {
            "id" => {
                id = Some((at, parse_identifier(at, "component id", value)?));
            }
            "width" => width = Some(parse_dimension(at, "width", value)?),
            "height" => height = Some(parse_dimension(at, "height", value)?),
            "requirement" => {
                requirement_id = Some(parse_quoted(at, "requirement", value)?)
            }
            "label" => {
                label_text_key = Some(parse_text_key(at, value)?)
            }
            "text" => text_key = Some(parse_text_key(at, value)?),
            "color" => color_token = Some(parse_color_token(at, "color", value)?),
            "on_press" => on_press = Some(parse_system_event(at, value)?),
            "stream_source" => {
                stream_source = Some(parse_quoted(at, "stream_source", value)?)
            }
            "format" => clock_format = Some(parse_clock_format(at, value)?),
            "template" => {
                template_id = Some(parse_quoted(at, "template", value)?)
            }
            // `source` is kind-polymorphic: a quoted data-source name for NumericDisplay/
            // StatusIndicator, an img("...") reference for Image — parsed in the kind match.
            "source" => source = Some((at, value.to_string())),
            "states" => {
                state_text_keys = Some(parse_text_key_list(&field, value)?)
            }
            "colors" => {
                color_tokens = Some(parse_token_list(&field, value)?)
            }
            "position" => position = Some(parse_position(at, value)?),
            "max_length" => {
                max_length = Some(parse_max_length(at, value)?)
            }
            "charset" => charset = Some(parse_charset(at, value)?),
            other => {
                return Err(coded_at(field.key, code::UNKNOWN_FIELD, format!(
                    "unsupported property `{other}` at line {}",
                    line.number
                )))
            }
        }
        spans.fields.push(field);
    }

    let (id_span, id) = id.ok_or_else(|| {
        coded_at(keyword, code::MISSING_FIELD, format!("component at line {line_number} must declare `id`"))
    })?;
    if on_press.is_some()
        && matches!(component_kind, ComponentKind::Button | ComponentKind::TextInput)
    {
        return Err(coded_at(keyword, code::FORBIDDEN_CONSTRUCT, format!(
            "{} {id} must not declare `on_press` — framework-governed system events belong to CriticalButton (ADR-015)",
            schema.kind_name
        )));
    }
    require_fields(schema, &spans, keyword, &id)?;
    let width = required(width);
    let height = required(height);

    let kind = match component_kind {
        ComponentKind::CriticalButton => NodeKind::CriticalButton {
            requirement_id: required(requirement_id),
            label_text_key: required(label_text_key),
            color_token: required(color_token),
            on_press: required(on_press),
        },
        ComponentKind::VulkanViewport => NodeKind::VulkanViewport {
            stream_source: required(stream_source),
        },
        ComponentKind::SignalTrace => NodeKind::SignalTrace {
            stream_source: required(stream_source),
            color_token: required(color_token),
        },
        ComponentKind::Label => NodeKind::Label {
            text_key: required(text_key),
            color_token: required(color_token),
        },
        ComponentKind::Clock => NodeKind::Clock {
            format: required(clock_format),
        },
        ComponentKind::NumericDisplay => NodeKind::NumericDisplay {
            requirement_id: required(requirement_id),
            template_id: required(template_id),
            source: quoted_source(source)?,
            color_token: required(color_token),
        },
        ComponentKind::StatusIndicator => {
            let state_text_keys = required(state_text_keys);
            // `colors` is optional: absent means every state uses the neutral status token.
            let color_tokens = color_tokens.unwrap_or_else(|| {
                vec!["Theme.Colors.Neutral".to_string(); state_text_keys.len()]
            });
            if color_tokens.len() != state_text_keys.len() {
                return Err(coded_at(keyword, local_code::STATE_COLOR_COUNT_MISMATCH, format!(
                    "StatusIndicator {id} declares {} states but {} colors",
                    state_text_keys.len(),
                    color_tokens.len()
                )));
            }
            NodeKind::StatusIndicator {
                requirement_id: required(requirement_id),
                source: quoted_source(source)?,
                state_text_keys,
                color_tokens,
            }
        }
        ComponentKind::Image => NodeKind::Image {
            image_id: {
                let (source_span, raw) = required(source);
                parse_image_key(source_span, &raw)?
            },
        },
        ComponentKind::Button => NodeKind::Button {
            label_text_key: required(label_text_key),
            color_token: required(color_token),
            source: quoted_source(source)?,
            requirement_id,
        },
        ComponentKind::TextInput => NodeKind::TextInput {
            source: quoted_source(source)?,
            max_length: required(max_length),
            // `charset` is optional: absent means the printable-ASCII default (ADR-015).
            glyph_set_id: charset.unwrap_or_else(|| ASCII_TEXT_GLYPH_SET_ID.to_string()),
            color_token: required(color_token),
            requirement_id,
        },
    };

    node_ids.push((id_span, id.clone()));
    Ok(NodeDefinition {
        id,
        width,
        height,
        position,
        kind,
        safety_critical,
        spans,
    })
}

/// Refuses a construct that omits a field its catalog entry marks required, the first in catalog
/// order.
fn require_fields(
    schema: &WidgetSchema,
    spans: &SourceSpans,
    keyword: Span,
    id: &str,
) -> TrustScResult<()> {
    let declared = |key: &str| spans.fields.iter().any(|field| field.name == key);
    match schema
        .properties
        .iter()
        .find(|property| property.required && !declared(property.key))
    {
        None => Ok(()),
        Some(property) => Err(coded_at(keyword, code::MISSING_FIELD, format!(
            "{} {id} must declare `{}`",
            schema.kind_name, property.key
        ))),
    }
}

/// The value of a field [`require_fields`] has checked.
fn required<T>(value: Option<T>) -> T {
    value.expect("the catalog marks this field required")
}

fn quoted_source(source: Option<(Span, String)>) -> TrustScResult<String> {
    let (span, raw) = required(source);
    parse_quoted(span, "source", &raw)
}

/// Checks the ids of the authored nodes in declaration order. Containers finish parsing after their
/// children, so sort by the source position of each `id`.
/// The compiled-node check still covers synthetic panels and caller-edited ASTs.
fn validate_authored_node_ids(node_ids: &mut [(Span, String)]) -> TrustScResult<()> {
    node_ids.sort_by_key(|(span, _)| (span.line, span.column));
    let mut seen = BTreeSet::new();
    for (span, id) in node_ids.iter() {
        if !seen.insert(id.as_str()) {
            return Err(coded_at(
                *span,
                code::DUPLICATE_NODE_ID,
                format!("duplicate node id {id}"),
            ));
        }
    }
    Ok(())
}

/// A value that is complete in itself: quotes and brackets close. An incomplete one is a syntax
/// error (`MEDUI-E010`); a complete value of another domain is `MEDUI-E033`.
fn is_complete_value(value: &str) -> bool {
    let mut depth = 0i32;
    let mut quoted = false;
    for character in value.chars() {
        match character {
            '"' => quoted = !quoted,
            '(' | '[' if !quoted => depth += 1,
            ')' | ']' if !quoted => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return false;
        }
    }
    !value.is_empty() && !quoted && depth == 0
}

fn wrong_value(at: Span, raw: &str, expected: &str) -> trustsc_core::ValidationError {
    let code = if is_complete_value(raw.trim()) {
        code::FIELD_VALUE_KIND
    } else {
        code::UNEXPECTED_TOKEN
    };
    coded_at(at, code, format!("{expected} at line {}", at.line))
}

fn is_identifier(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
}

/// A bare named value such as `TimeSeconds`; dots are admitted so that a qualified spelling is
/// reported as outside the closed set rather than as another kind of value.
fn is_name(value: &str) -> bool {
    value.starts_with(|character: char| character.is_ascii_alphabetic())
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.'))
}

fn parse_color_token(at: Span, field_name: &str, raw: &str) -> TrustScResult<String> {
    let value = raw.trim();
    match value.strip_prefix("Theme.Colors.") {
        Some(token) if is_identifier(token) => Ok(value.to_string()),
        _ => Err(wrong_value(at, value, &format!("{field_name} must be `Theme.Colors.<Token>`"))),
    }
}

fn parse_identifier(at: Span, field_name: &str, raw: &str) -> TrustScResult<String> {
    let value = raw.trim();
    if !is_identifier(value) {
        return Err(wrong_value(at, value, &format!("{field_name} must be an identifier")));
    }
    Ok(value.to_string())
}


fn parse_quoted(at: Span, field_name: &str, raw: &str) -> TrustScResult<String> {
    let value = raw.trim();
    let inner = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .filter(|inner| !inner.trim().is_empty())
        .ok_or_else(|| {
            wrong_value(at, value, &format!("{field_name} must be a non-empty quoted string"))
        })?;
    Ok(inner.to_string())
}

fn parse_text_key(at: Span, raw: &str) -> TrustScResult<String> {
    let value = raw.trim();
    if value.starts_with('"') && value.ends_with('"') && value.len() >= 2 {
        return Err(coded_at(at, code::HARDCODED_STRING, format!(
            "hardcoded string at line {}; text must be a t(\"KEY\") reference",
            at.line
        )));
    }
    let inner = value
        .strip_prefix("t(")
        .and_then(|rest| rest.strip_suffix(')'))
        .ok_or_else(|| wrong_value(at, value, "text references must use t(\"key\")"))?;
    parse_quoted(at, "translation key", inner)
}

/// The closed set of screen `layout` kinds, as the parser accepts it.
pub const LAYOUTS: &[(&str, LayoutKind)] = &[
    ("Vertical", LayoutKind::Vertical),
    ("Horizontal", LayoutKind::Horizontal),
];

/// The closed set of `cv_check`, as the parser accepts it.
pub const CV_CHECKS: &[(&str, CvCheckKind)] = &[
    ("Bounds", CvCheckKind::Bounds),
    ("ColorHash", CvCheckKind::ColorHash),
];

/// The closed set of `charset`, each with the glyph set it names. The first is the default.
pub const CHARSETS: &[(&str, &str)] = &[("AsciiText", ASCII_TEXT_GLYPH_SET_ID)];

/// What starts a comment line. A comment cannot follow anything on its line.
pub const LINE_COMMENT: &str = "//";

/// The closed set of `on_press`, as the parser accepts it.
pub const SYSTEM_EVENTS: &[(&str, SystemEvent)] = &[
    ("NoOp", SystemEvent::NoOp),
    ("TriggerHalt", SystemEvent::TriggerHalt),
];

/// The closed set of `format`, as the parser accepts it.
pub const CLOCK_FORMATS: &[(&str, ClockFormat)] = &[
    ("TimeSeconds", ClockFormat::TimeSeconds),
    ("DateTimeSeconds", ClockFormat::DateTimeSeconds),
];

/// The closed set of `align`, as the parser accepts it.
pub const ALIGNMENTS: &[(&str, Align)] = &[
    ("Start", Align::Start),
    ("Center", Align::Center),
    ("End", Align::End),
];

/// The closed set of `distribute`, as the parser accepts it.
pub const DISTRIBUTIONS: &[(&str, Distribute)] = &[
    ("Start", Distribute::Start),
    ("Center", Distribute::Center),
    ("End", Distribute::End),
    ("SpaceBetween", Distribute::SpaceBetween),
];

/// The closed set of `valign`, as the parser accepts it.
pub const VERTICAL_ALIGNMENTS: &[(&str, VAlign)] = &[
    ("Top", VAlign::Top),
    ("Center", VAlign::Center),
    ("Bottom", VAlign::Bottom),
];

fn parse_named<T: Copy>(
    at: Span,
    field_name: &str,
    raw: &str,
    members: &[(&str, T)],
) -> TrustScResult<T> {
    let name = raw.trim();
    if let Some((_, value)) = members.iter().find(|(member, _)| *member == name) {
        return Ok(*value);
    }
    if is_name(name) {
        return Err(coded_at(at, code::NAMED_VALUE_OUTSIDE_SET, format!(
            "unsupported {field_name} `{name}` at line {}", at.line
        )));
    }
    Err(wrong_value(at, name, &format!("{field_name} must be a named value")))
}

/// Parses `columns: <N>;` — a plain positive integer, no larger than a signed 64-bit one.
fn parse_columns(at: Span, raw: &str) -> TrustScResult<u64> {
    let value = raw.trim();
    value
        .parse::<i64>()
        .ok()
        .filter(|columns| *columns > 0 && value.bytes().all(|byte| byte.is_ascii_digit()))
        .map(i64::unsigned_abs)
        .ok_or_else(|| wrong_value(at, value, "columns must be a positive integer"))
}

fn parse_system_event(at: Span, raw: &str) -> TrustScResult<SystemEvent> {
    let name = raw.trim();
    if let Some((_, value)) = SYSTEM_EVENTS.iter().find(|(member, _)| *member == name) {
        return Ok(*value);
    }
    if is_name(name) {
        return Err(coded_at(at, code::NAMED_VALUE_OUTSIDE_SET, format!(
            "unsupported system event `{name}` at line {}", at.line
        )));
    }
    Err(wrong_value(at, name, "system event must be a named value"))
}

fn parse_clock_format(at: Span, raw: &str) -> TrustScResult<ClockFormat> {
    let name = raw.trim();
    if let Some((_, value)) = CLOCK_FORMATS.iter().find(|(member, _)| *member == name) {
        return Ok(*value);
    }
    if is_name(name) {
        return Err(coded_at(at, code::NAMED_VALUE_OUTSIDE_SET, format!(
            "unsupported clock format `{name}` at line {}", at.line
        )));
    }
    Err(wrong_value(at, name, "clock format must be a named value"))
}

/// Parses `max_length: <N>;` — a plain positive integer (a character count, not pixels).
fn parse_max_length(at: Span, raw: &str) -> TrustScResult<u16> {
    raw.trim()
        .parse::<u16>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| wrong_value(at, raw, "max_length must be a positive integer"))
}

/// Parses `charset: <Name>;` — a named approved charset resolving to a baked glyph set
/// (ADR-015). The set of names is closed; growing it means baking a new approved glyph set.
fn parse_charset(at: Span, raw: &str) -> TrustScResult<String> {
    let name = raw.trim();
    if let Some((_, glyph_set_id)) = CHARSETS.iter().find(|(member, _)| *member == name) {
        return Ok((*glyph_set_id).to_string());
    }
    if is_name(name) {
        let approved = CHARSETS.iter().map(|(member, _)| *member).collect::<Vec<_>>().join(", ");
        return Err(coded_at(at, code::CHARSET_ESCAPE, format!(
            "unsupported charset `{name}` at line {}, so what the field can produce is not bounded; approved charsets are: {approved}",
            at.line
        )));
    }
    Err(wrong_value(at, name, "charset must be a named value"))
}

/// Parses `[a, b, c]` into raw element strings. Splitting on `,` is safe for both list kinds:
/// translation keys and color tokens never contain commas.
fn parse_bracket_list(at: Span, field_name: &str, raw: &str) -> TrustScResult<Vec<String>> {
    let inner = raw
        .trim()
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .ok_or_else(|| wrong_value(at, raw, &format!("{field_name} must be a [..] list")))?;
    let mut elements = inner.split(',').collect::<Vec<_>>();
    // One `,` may follow the last element, as in the reference; any other empty element is refused.
    if elements.last().is_some_and(|element| element.trim().is_empty()) {
        elements.pop();
    }
    if let Some(empty) = elements.iter().find(|element| element.trim().is_empty()) {
        // Its end is where the `,` that closes it stands.
        return Err(coded_at(span_within(at, raw, &empty[empty.len()..]), code::UNEXPECTED_TOKEN, format!(
            "{field_name} has an empty list element at line {}",
            at.line
        )));
    }
    let entries = elements
        .into_iter()
        .map(|element| element.trim().to_string())
        .collect::<Vec<_>>();
    if entries.is_empty() {
        return Err(wrong_value(at, raw, &format!("{field_name} must declare at least one entry")));
    }
    Ok(entries)
}

fn parse_text_key_list(field: &FieldSpan, raw: &str) -> TrustScResult<Vec<String>> {
    parse_bracket_list(field.value, "states", raw)?
        .iter()
        .enumerate()
        .map(|(index, entry)| parse_text_key(element_span(field, index), entry))
        .collect()
}

fn parse_token_list(field: &FieldSpan, raw: &str) -> TrustScResult<Vec<String>> {
    parse_bracket_list(field.value, "colors", raw)?
        .iter()
        .enumerate()
        .map(|(index, entry)| parse_color_token(element_span(field, index), "colors", entry))
        .collect()
}

fn element_span(field: &FieldSpan, index: usize) -> Span {
    field.elements.get(index).copied().unwrap_or(field.value)
}

/// The position of `part`, a sub-slice of the value `whole` that starts at `at`.
fn span_within(at: Span, whole: &str, part: &str) -> Span {
    let offset = (part.as_ptr() as usize).saturating_sub(whole.as_ptr() as usize);
    Span {
        line: at.line,
        column: at.column.saturating_add(saturate(offset.min(whole.len()))),
    }
}

/// Parses `img("IMAGE-ID")` — a reference to an approved image package (ADR-014).
fn parse_image_key(at: Span, raw: &str) -> TrustScResult<String> {
    let inner = raw
        .trim()
        .strip_prefix("img(")
        .and_then(|rest| rest.strip_suffix(')'))
        .ok_or_else(|| wrong_value(at, raw, "Image source must use `img(\"IMAGE-ID\")`"))?;
    parse_quoted(at, "img", inner.trim())
}

fn parse_dimension(at: Span, field_name: &str, raw: &str) -> TrustScResult<Dimension> {
    match raw.trim() {
        "Fill" => Ok(Dimension::Fill),
        other => parse_px(at, field_name, other).map(|value| Dimension::Px(u32::from(value))),
    }
}

fn parse_px(at: Span, field_name: &str, raw: &str) -> TrustScResult<u16> {
    let px_value = parse_px_allowing_zero(at, field_name, raw)?;
    if px_value == 0 {
        return Err(wrong_value(at, raw, &format!("{field_name} must be greater than zero")));
    }
    Ok(px_value)
}

/// Like [`parse_px`] but accepts `0px` — legal for layout spacing/padding and `position`
/// coordinates (ADR-014), never for component sizes.
fn parse_px_allowing_zero(at: Span, field_name: &str, raw: &str) -> TrustScResult<u16> {
    raw.trim()
        .strip_suffix("px")
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| {
            wrong_value(at, raw, &format!("{field_name} must be a non-negative integer px value"))
        })
}

/// Parses `<X>px, <Y>px` — the absolute screen coordinates of a positioned component.
fn parse_position(at: Span, raw: &str) -> TrustScResult<(u32, u32)> {
    let (x_raw, y_raw) = raw.split_once(',').ok_or_else(|| wrong_value(at, raw, "position must be `<X>px, <Y>px`"))?;
    let x = parse_px_allowing_zero(span_within(at, raw, x_raw.trim()), "position x", x_raw)?;
    let y = parse_px_allowing_zero(span_within(at, raw, y_raw.trim()), "position y", y_raw)?;
    Ok((u32::from(x), u32::from(y)))
}

/// Parses `<W>px, <H>px` — the screen's declared surface pin.
fn parse_surface(at: Span, raw: &str) -> TrustScResult<(u32, u32)> {
    let (w_raw, h_raw) = raw.split_once(',').ok_or_else(|| wrong_value(at, raw, "surface must be `<X>px, <Y>px`"))?;
    let width = parse_px(span_within(at, raw, w_raw.trim()), "surface width", w_raw)?;
    let height = parse_px(span_within(at, raw, h_raw.trim()), "surface height", h_raw)?;
    Ok((u32::from(width), u32::from(height)))
}

/// Gives an error raised by a position-agnostic helper the span of the construct it was checking.
/// A position assigned closer to the condition is kept.
fn anchored<T>(result: TrustScResult<T>, span: Option<Span>) -> TrustScResult<T> {
    result.map_err(|error| match (error.line(), span) {
        (None, Some(span)) => error.with_position(Some(span.line), Some(span.column)),
        _ => error,
    })
}

/// Records what the content checks ran against, so that a later bind to anything else is refused.
/// Text: the standard package, once per approved locale. Font: each display package a
/// `NumericDisplay` resolved in. Image: each image package an `Image` node resolved to.
fn record_approvals(
    compiled: &mut CompiledScreenSpec,
    text_packages: TextPackages<'_>,
    image_packages: ImagePackages<'_>,
) -> TrustScResult<()> {
    // `verified`: the digest of the content the checks read, only if the evidence records it.
    // Anything else would approve a package other than the one that was checked.
    let approval = |locale: &str, package_id: String, verified: Option<[u8; 32]>| {
        let sha256 = verified.ok_or_else(|| {
            coded(
                code::UNKNOWN_RESOURCE_ID,
                format!("package {package_id} content does not match its package_sha256"),
            )
        })?;
        Ok::<_, trustsc_core::ValidationError>(PackageApprovalSpec {
            locale: locale.to_string(),
            package_id,
            sha256,
        })
    };
    let font_approval = |locale: &str, package: &TextPackage| {
        let package_id = package.package_id().ok_or_else(|| {
            coded(code::UNKNOWN_RESOURCE_ID, "text package declares no font")
        })?;
        approval(locale, package_id, package.verified_sha256())
    };

    let mut draws_text = false;
    let mut fonts = BTreeMap::new();
    let mut images = BTreeMap::new();
    for node in &compiled.nodes {
        match &node.kind {
            NodeKind::NumericDisplay { template_id, .. } => {
                draws_text = true;
                let package =
                    resolve_display_template(&node.id, template_id, text_packages.displays)?;
                let entry = font_approval("", package)?;
                fonts.insert((entry.package_id.clone(), entry.sha256), entry);
            }
            NodeKind::Image { image_id } => {
                if let Some(package) = image_packages.find(image_id) {
                    let entry = approval("", package.id.clone(), package.verified_sha256())?;
                    images.insert(entry.package_id.clone(), entry);
                }
            }
            NodeKind::CriticalButton { .. }
            | NodeKind::Label { .. }
            | NodeKind::Clock { .. }
            | NodeKind::StatusIndicator { .. }
            | NodeKind::Button { .. }
            | NodeKind::TextInput { .. } => draws_text = true,
            NodeKind::VulkanViewport { .. }
            | NodeKind::SignalTrace { .. }
            | NodeKind::Panel { .. } => {}
        }
    }
    if draws_text {
        compiled.approved_text_packages = text_packages
            .standard
            .locales()
            .iter()
            .map(|locale| font_approval(locale, text_packages.standard))
            .collect::<TrustScResult<_>>()?;
    }
    // Two different packages under one id would be a screen no bind can accept.
    if fonts.keys().zip(fonts.keys().skip(1)).any(|(a, b)| a.0 == b.0) {
        return Err(coded(
            code::UNKNOWN_RESOURCE_ID,
            "two different display packages share one package id",
        ));
    }
    compiled.approved_font_packages = fonts.into_values().collect();
    compiled.approved_image_packages = images.into_values().collect();
    Ok(())
}

/// The composition of the phases: configuration, [`analyze`], [`validate_safety`], then layout
/// with the content checks that need the baked packages. It stops at the first that reports.
fn compile_screen(
    screen: ScreenDefinition,
    options: CompileOptions,
    text_packages: TextPackages<'_>,
    image_packages: ImagePackages<'_>,
) -> Result<CompiledScreenSpec, Vec<Diagnostic>> {
    let configuration = |error| vec![Diagnostic::from_validation_error(&error)];
    if options.surface_width == 0 || options.surface_height == 0 {
        return Err(configuration(coded(
            local_code::SURFACE_CONFIGURATION,
            "compile options surface dimensions must be greater than zero",
        )));
    }
    if let Some((declared_width, declared_height)) = screen.declared_surface {
        if (declared_width, declared_height) != (options.surface_width, options.surface_height) {
            return Err(configuration(coded_at(screen.spans.value("surface"), local_code::SURFACE_CONFIGURATION, format!(
                "screen {} declares surface {declared_width}x{declared_height} but the build configured {}x{} — align build.rs .surface(...) with the declaration",
                screen.id, options.surface_width, options.surface_height
            ))));
        }
    }

    let stop_on = |diagnostics: Vec<Diagnostic>| {
        if diagnostics.is_empty() {
            Ok(())
        } else {
            Err(diagnostics)
        }
    };
    stop_on(analyze(
        &screen,
        &semantic_inputs(text_packages, image_packages),
    ))?;
    stop_on(validate_safety(&screen))?;

    let surface = (options.surface_width, options.surface_height);
    let mut placement = layout::place(&screen, surface);
    let content = placement
        .nodes
        .iter()
        .filter(|placed| placed.contained)
        .filter_map(|placed| {
            validate_node_content(&placed.node, placed.bounds, text_packages, image_packages).err()
        })
        .collect::<Vec<_>>();
    content.into_iter().for_each(|error| placement.report(error));
    stop_on(sort_diagnostics(placement.errors))?;
    let mut compiled = layout::compiled(&screen, surface, &placement.nodes);
    record_approvals(&mut compiled, text_packages, image_packages).map_err(configuration)?;
    Ok(compiled)
}

/// What the baked packages offer the semantics phase, and nothing else.
fn semantic_inputs(
    text_packages: TextPackages<'_>,
    image_packages: ImagePackages<'_>,
) -> SemanticInputs {
    SemanticInputs {
        theme_tokens: THEME_COLORS
            .iter()
            .map(|(name, _)| (*name).to_string())
            .collect(),
        text_packages: text_packages
            .standard
            .locales()
            .into_iter()
            .map(|locale| SemanticTextPackage {
                keys: text_packages
                    .standard
                    .approved_strings
                    .iter()
                    .filter(|approved| approved.locale == locale)
                    .map(|approved| approved.id.clone())
                    .collect(),
                locale,
            })
            .collect(),
        templates: text_packages
            .displays
            .iter()
            .flat_map(|package| package.numeric_templates.iter().map(|t| t.id.clone()))
            .collect(),
        image_ids: image_packages
            .images
            .iter()
            .map(|package| package.id.clone())
            .collect(),
    }
}

/// Orders diagnostics by line, column and code.
fn sort_diagnostics(mut diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
    diagnostics.sort_by_key(|diagnostic| (diagnostic.line, diagnostic.column, diagnostic.code));
    diagnostics
}

/// The layout checks that need a baked resource: intrinsic image size and text budgets.
fn validate_node_content(
    node: &NodeDefinition,
    bounds: RectSpec,
    text_packages: TextPackages<'_>,
    image_packages: ImagePackages<'_>,
) -> TrustScResult<()> {
    if let NodeKind::Image { image_id } = &node.kind {
        // ADR-014: images render at intrinsic size only — no runtime scaling.
        if let Some(package) = image_packages.find(image_id) {
            if (bounds.width, bounds.height) != (package.width, package.height) {
                return Err(coded_at(node.spans.value("width"), local_code::IMAGE_SIZE_MISMATCH, format!(
                    "Image {} declares {}x{} but image package {image_id} is {}x{}; images render at intrinsic size only (no scaling)",
                    node.id, bounds.width, bounds.height, package.width, package.height
                )));
            }
        }
    }
    validate_node_text_budget(node, bounds, text_packages)
}

fn validate_node_text_budget(
    node: &NodeDefinition,
    bounds: RectSpec,
    text_packages: TextPackages<'_>,
) -> TrustScResult<()> {
    // The field whose content is being measured.
    let content_field = match &node.kind {
        NodeKind::CriticalButton { .. } | NodeKind::Button { .. } => "label",
        NodeKind::Label { .. } => "text",
        NodeKind::Clock { .. } => "format",
        NodeKind::TextInput { .. } => "max_length",
        NodeKind::NumericDisplay { .. } => "template",
        _ => "id",
    };
    // Anchored outside the measurement so that none of its early returns escapes unpositioned.
    anchored(
        measure_node_text_budget(node, bounds, text_packages),
        node.spans.value(content_field),
    )
}

fn measure_node_text_budget(
    node: &NodeDefinition,
    bounds: RectSpec,
    text_packages: TextPackages<'_>,
) -> TrustScResult<()> {
    match &node.kind {
        NodeKind::CriticalButton { label_text_key, .. } => {
            validate_static_text_budget(node, label_text_key, bounds, text_packages.standard)
        }
        NodeKind::Label { text_key, .. } => {
            validate_static_text_budget(node, text_key, bounds, text_packages.standard)
        }
        NodeKind::StatusIndicator {
            state_text_keys, ..
        } => {
            // Every state label, in every approved locale, must fit — the widest translation of
            // the widest state defines the budget.
            for (index, state_text_key) in state_text_keys.iter().enumerate() {
                anchored(
                    validate_static_text_budget(
                        node,
                        state_text_key,
                        bounds,
                        text_packages.standard,
                    ),
                    node.spans.element("states", index),
                )?;
            }
            Ok(())
        }
        NodeKind::Clock { format } => {
            validate_clock_budget(node, *format, bounds, text_packages.standard)
        }
        NodeKind::Button { label_text_key, .. } => {
            validate_static_text_budget(node, label_text_key, bounds, text_packages.standard)
        }
        NodeKind::TextInput {
            max_length,
            glyph_set_id,
            ..
        } => validate_text_input_budget(
            node,
            *max_length,
            glyph_set_id,
            bounds,
            text_packages.standard,
        ),
        // Panels and Images carry no text.
        NodeKind::Panel { .. } | NodeKind::Image { .. } => Ok(()),
        NodeKind::NumericDisplay { template_id, .. } => {
            if text_packages.displays.is_empty() {
                return Err(coded(code::UNKNOWN_RESOURCE_ID, format!(
                    "NumericDisplay {} requires a display text package (none was provided to the compiler)",
                    node.id
                )));
            }
            let display =
                resolve_display_template(&node.id, template_id, text_packages.displays)?;
            validate_numeric_display_budget(node, template_id, bounds, display)
        }
        NodeKind::VulkanViewport { .. } | NodeKind::SignalTrace { .. } => Ok(()),
    }
}

fn validate_static_text_budget(
    node: &NodeDefinition,
    text_key: &str,
    bounds: RectSpec,
    text_package: &TextPackage,
) -> TrustScResult<()> {
    let locales = text_package
        .approved_strings
        .iter()
        .filter(|approved_string| approved_string.id == *text_key)
        .map(|approved_string| approved_string.locale.as_str())
        .collect::<Vec<_>>();

    if locales.is_empty() {
        return Err(coded(code::UNKNOWN_TEXT_KEY, format!(
            "text key {text_key} for component {} does not exist in the approved text package",
            node.id
        )));
    }

    if let Some(missing) = text_package
        .locales()
        .into_iter()
        .find(|approved| !locales.contains(&approved.as_str()))
    {
        return Err(coded(code::TEXT_KEY_MISSING_LOCALE, format!(
            "text key {text_key} for component {} has no approved string for locale {missing}",
            node.id
        )));
    }

    // MEDUI-DEC-012: the box must hold the worst case over the approved locales of the width and of
    // `(lines - 1) * lineAdvance + lineHeight`. The line metrics are measured from the baked runs
    // (the contract lets a consumer use its own font measurement), so the line height is the ink
    // height of the tallest line of any locale and the advance is the baked baseline pitch.
    let mut widest: Option<(&str, u32)> = None;
    let mut longest: Option<(&str, u32)> = None;
    let (mut advance, mut line_height) = (0u32, 0u32);
    for locale in locales {
        let run = text_package
            .find_run_for_string(text_key, locale)
            .ok_or_else(|| {
                coded(code::TEXT_KEY_MISSING_LOCALE, format!(
                    "text key {text_key} for component {} is missing a compiled run for locale {locale}",
                    node.id
                ))
            })?;
        let measure = text_package.measure_run(run)?;
        if widest.is_none_or(|(_, width)| measure.width > width) {
            widest = Some((locale, measure.width));
        }
        if longest.is_none_or(|(_, lines)| measure.lines > lines) {
            longest = Some((locale, measure.lines));
        }
        advance = advance.max(measure.line_advance);
        line_height = line_height.max(measure.line_height);
    }
    let (Some((widest_locale, width)), Some((longest_locale, lines))) = (widest, longest) else {
        return Ok(());
    };
    let height = u64::from(lines - 1) * u64::from(advance) + u64::from(line_height);
    let overflow = |locale: &str| {
        let lines = match lines {
            1 => String::new(),
            lines => format!(" (lines={lines})"),
        };
        coded(code::TEXT_BUDGET_EXCEEDED, format!(
            "text key {text_key} for component {} exceeds bounds in locale {locale}: required width={width} height={height}{lines}, available width={} height={}",
            node.id, bounds.width, bounds.height
        ))
    };
    if width > bounds.width {
        return Err(overflow(widest_locale));
    }
    if height > u64::from(bounds.height) {
        return Err(overflow(longest_locale));
    }

    Ok(())
}

/// The clock renders a fixed glyph sequence (`HH:MM:SS`, optionally preceded by
/// `YYYY-MM-DD `), so its budget is exactly computable from the glyph set's advances and
/// glyph extents.
fn validate_clock_budget(
    node: &NodeDefinition,
    format: ClockFormat,
    bounds: RectSpec,
    text_package: &TextPackage,
) -> TrustScResult<()> {
    let (required_width, required_height) = clock_extent(&node.id, format, text_package)?;

    if required_width > bounds.width || required_height > bounds.height {
        return Err(coded(code::TEXT_BUDGET_EXCEEDED, format!(
            "Clock {} does not fit its bounds: required width={required_width} height={required_height}, available width={} height={}",
            node.id, bounds.width, bounds.height
        )));
    }

    Ok(())
}

/// The pixels the clock's fixed glyph sequence needs, as (width, height).
fn clock_extent(
    node_id: &str,
    format: ClockFormat,
    text_package: &TextPackage,
) -> TrustScResult<(u32, u32)> {
    let glyph_set = text_package
        .find_numeric_glyph_set(CLOCK_GLYPH_SET_ID)
        .ok_or_else(|| {
            coded(local_code::UNUSABLE_PACKAGE, format!(
                "Clock {node_id} requires glyph set {CLOCK_GLYPH_SET_ID} in the approved text package"
            ))
        })?;

    let characters: &[char] = match format {
        ClockFormat::TimeSeconds => &['0', '0', ':', '0', '0', ':', '0', '0'],
        ClockFormat::DateTimeSeconds => &[
            '0', '0', '0', '0', '-', '0', '0', '-', '0', '0', ' ', '0', '0', ':', '0', '0',
            ':', '0', '0',
        ],
    };

    measure_glyph_run(node_id, glyph_set, characters, text_package)
}

/// ADR-015: operator-typed content must fit its pinned box in the worst case — `max_length`
/// occurrences of the widest glyph (advance-wise) of the declared charset. The ADR-010/014
/// budget doctrine applied to typed content, exactly as the NumericDisplay check applies it to
/// template-formatted numbers: an over-budget `max_length` is a compile error, not a clipped
/// field on a bench.
fn validate_text_input_budget(
    node: &NodeDefinition,
    max_length: u16,
    glyph_set_id: &str,
    bounds: RectSpec,
    text_package: &TextPackage,
) -> TrustScResult<()> {
    let (widest, required_width, required_height) =
        text_input_extent(&node.id, max_length, glyph_set_id, text_package)?;

    if required_width > bounds.width || required_height > bounds.height {
        return Err(coded(code::TEXT_BUDGET_EXCEEDED, format!(
            "TextInput {} does not fit its bounds: max_length {max_length} of the widest '{widest}' glyph requires width={required_width} height={required_height}, available width={} height={}",
            node.id, bounds.width, bounds.height
        )));
    }

    Ok(())
}

/// The widest glyph of the charset and the pixels `max_length` of it need.
fn text_input_extent(
    node_id: &str,
    max_length: u16,
    glyph_set_id: &str,
    text_package: &TextPackage,
) -> TrustScResult<(char, u32, u32)> {
    let glyph_set = text_package
        .find_numeric_glyph_set(glyph_set_id)
        .ok_or_else(|| {
            coded(local_code::UNUSABLE_PACKAGE, format!(
                "TextInput {node_id} requires glyph set {glyph_set_id} in the approved text package"
            ))
        })?;

    let widest = glyph_set
        .entries
        .iter()
        .max_by_key(|entry| entry.advance_x)
        .ok_or_else(|| {
            coded(local_code::UNUSABLE_PACKAGE, format!(
                "TextInput {node_id} charset glyph set {glyph_set_id} is empty"
            ))
        })?;
    // The worst case is max_length repetitions of one glyph, so it is computed directly from
    // that glyph's advance and atlas extents — no need to materialize the character sequence.
    let atlas_glyph = text_package
        .find_glyph(widest.atlas_index, widest.glyph_id)
        .ok_or_else(|| {
            coded(local_code::UNUSABLE_PACKAGE, format!(
                "component {node_id} references glyph set {} entry '{}', but atlas index {} glyph {} does not exist in the package — under-measuring height would let an out-of-budget component compile",
                glyph_set.id, widest.character, widest.atlas_index, widest.glyph_id
            ))
        })?;
    let required_width = (widest.advance_x.max(0) as u32).saturating_mul(u32::from(max_length));
    let required_height = u32::from(atlas_glyph.height);

    Ok((widest.character, required_width, required_height))
}

/// A numeric display renders up to `max_chars` digits (plus optional affix runs); the widest
/// digit of the template's glyph set defines the worst case.
fn validate_numeric_display_budget(
    node: &NodeDefinition,
    template_id: &str,
    bounds: RectSpec,
    display_package: &TextPackage,
) -> TrustScResult<()> {
    let (required_width, required_height) =
        numeric_display_extent(&node.id, template_id, display_package)?;

    if required_width > bounds.width || required_height > bounds.height {
        return Err(coded(code::TEXT_BUDGET_EXCEEDED, format!(
            "NumericDisplay {} does not fit its bounds: required width={required_width} height={required_height}, available width={} height={}",
            node.id, bounds.width, bounds.height
        )));
    }

    Ok(())
}

/// The pixels `max_chars` of the widest digit and the template's affixes need.
fn numeric_display_extent(
    node_id: &str,
    template_id: &str,
    display_package: &TextPackage,
) -> TrustScResult<(u32, u32)> {
    let template = display_package.find_template(template_id).ok_or_else(|| {
        coded(code::UNKNOWN_RESOURCE_ID, format!(
            "NumericDisplay {node_id} references unknown template {template_id} in the display package"
        ))
    })?;
    let glyph_set = display_package
        .find_numeric_glyph_set(&template.glyph_set_id)
        .ok_or_else(|| {
            coded(local_code::UNUSABLE_PACKAGE, format!(
                "NumericDisplay {node_id} template references unknown glyph set {}",
                template.glyph_set_id
            ))
        })?;

    // Worst case: max_chars occurrences of the widest digit (advance-wise).
    let widest = glyph_set
        .entries
        .iter()
        .max_by_key(|entry| entry.advance_x)
        .ok_or_else(|| {
            coded(local_code::UNUSABLE_PACKAGE, format!(
                "NumericDisplay {node_id} template glyph set is empty"
            ))
        })?;
    let characters = vec![widest.character; usize::from(template.max_chars)];
    let (mut required_width, mut required_height) =
        measure_glyph_run(node_id, glyph_set, &characters, display_package)?;

    for affix_run_id in [&template.prefix_run_id, &template.suffix_run_id]
        .into_iter()
        .flatten()
    {
        let run = display_package.find_run(affix_run_id).ok_or_else(|| {
            coded(local_code::UNUSABLE_PACKAGE, format!(
                "NumericDisplay {node_id} template references unknown affix run {affix_run_id}"
            ))
        })?;
        let run_bounds = display_package.measure_run_bounds(run)?;
        required_width += run_bounds.width();
        required_height = required_height.max(run_bounds.height());
    }

    Ok((required_width, required_height))
}

/// Measures the pixel extents of a glyph-set character sequence: width is the sum of advances,
/// height the tallest glyph. Missing characters are compile errors.
fn measure_glyph_run(
    node_id: &str,
    glyph_set: &NumericGlyphSet,
    characters: &[char],
    text_package: &TextPackage,
) -> TrustScResult<(u32, u32)> {
    let mut width: u32 = 0;
    let mut height: u32 = 0;

    for character in characters {
        let entry = glyph_set
            .entries
            .iter()
            .find(|entry| entry.character == *character)
            .ok_or_else(|| {
                coded(code::CHARSET_ESCAPE, format!(
                    "component {node_id} requires character '{character}' missing from glyph set {}",
                    glyph_set.id
                ))
            })?;
        width = width.saturating_add(entry.advance_x.max(0) as u32);
        let atlas_glyph = text_package
            .find_glyph(entry.atlas_index, entry.glyph_id)
            .ok_or_else(|| {
                coded(local_code::UNUSABLE_PACKAGE, format!(
                    "component {node_id} references glyph set {} entry '{character}', but atlas index {} glyph {} does not exist in the package — under-measuring height would let an out-of-budget component compile",
                    glyph_set.id, entry.atlas_index, entry.glyph_id
                ))
            })?;
        height = height.max(u32::from(atlas_glyph.height));
    }

    Ok((width, height))
}

/// One locale's measure of a node's text. `locale` is empty for generated content (a clock, a
/// number, typed text), which no translation changes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocaleMeasure {
    pub locale: String,
    pub width: u32,
    pub lines: u32,
}

/// What the compiler measured against one node's box for one text key, or for its generated
/// content when `text_key` is `None`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextBudget {
    pub node_id: String,
    pub text_key: Option<String>,
    pub box_width: u32,
    /// Sorted by locale.
    pub locales: Vec<LocaleMeasure>,
    /// The first locale, in that order, with the largest width.
    pub widest_locale: String,
}

/// The text budgets of a compiled screen, in node order. A `StatusIndicator` has one per state.
/// `text_packages` must be the ones the screen was compiled against.
pub fn text_budgets(
    compiled: &CompiledScreenSpec,
    text_packages: TextPackages<'_>,
) -> TrustScResult<Vec<TextBudget>> {
    let mut budgets = Vec::new();
    for node in &compiled.nodes {
        let id = node.id.as_str();
        let standard = text_packages.standard;
        let keys: &[String] = match &node.kind {
            NodeKind::CriticalButton { label_text_key, .. }
            | NodeKind::Button { label_text_key, .. } => std::slice::from_ref(label_text_key),
            NodeKind::Label { text_key, .. } => std::slice::from_ref(text_key),
            NodeKind::StatusIndicator {
                state_text_keys, ..
            } => state_text_keys,
            _ => &[],
        };
        for key in keys {
            let locales = standard
                .locales()
                .into_iter()
                .map(|locale| {
                    let run = standard.find_run_for_string(key, &locale).ok_or_else(|| {
                        coded(code::TEXT_KEY_MISSING_LOCALE, format!(
                            "text key {key} for component {id} is missing a compiled run for locale {locale}"
                        ))
                    })?;
                    let measure = standard.measure_run(run)?;
                    Ok(LocaleMeasure {
                        locale,
                        width: measure.width,
                        lines: measure.lines,
                    })
                })
                .collect::<TrustScResult<Vec<_>>>()?;
            budgets.push(text_budget(node, Some(key.clone()), locales));
        }
        let generated = match &node.kind {
            NodeKind::Clock { format } => Some(clock_extent(id, *format, standard)?.0),
            NodeKind::TextInput {
                max_length,
                glyph_set_id,
                ..
            } => Some(text_input_extent(id, *max_length, glyph_set_id, standard)?.1),
            NodeKind::NumericDisplay { template_id, .. } => {
                let display = resolve_display_template(id, template_id, text_packages.displays)?;
                Some(numeric_display_extent(id, template_id, display)?.0)
            }
            _ => None,
        };
        if let Some(width) = generated {
            let measure = LocaleMeasure {
                locale: String::new(),
                width,
                lines: 1,
            };
            budgets.push(text_budget(node, None, vec![measure]));
        }
    }
    Ok(budgets)
}

fn text_budget(
    node: &CompiledNodeSpec,
    text_key: Option<String>,
    locales: Vec<LocaleMeasure>,
) -> TextBudget {
    let widest_locale = locales
        .iter()
        .rev()
        .max_by_key(|measure| measure.width)
        .map(|measure| measure.locale.clone())
        .unwrap_or_default();
    TextBudget {
        node_id: node.id.clone(),
        text_key,
        box_width: node.bounds.width,
        locales,
        widest_locale,
    }
}

fn emit_rust_module(compiled: &CompiledScreenSpec, crate_path: &str) -> String {
    let mut output = String::new();
    let primary_text_node_id = compiled
        .nodes
        .iter()
        .find_map(|node| matches!(&node.kind, NodeKind::CriticalButton { .. }).then_some(node.id.as_str()))
        .unwrap_or("");
    let _ = writeln!(
        output,
        "pub const GENERATED_PRIMARY_TEXT_NODE_ID: &str = {primary_text_node_id:?};"
    );
    let _ = writeln!(
        output,
        "pub const GENERATED_MEDUI_SCREEN_DIGEST: &str = {:?};",
        screen_digest(compiled)
    );
    let _ = writeln!(
        output,
        "pub const GENERATED_MEDUI_SURFACE: (u32, u32) = ({}, {});",
        compiled.surface.0, compiled.surface.1
    );
    let _ = writeln!(
        output,
        "pub const GENERATED_MEDUI_PACKAGE: {crate_path}::CompiledScreenPackage = {crate_path}::CompiledScreenPackage {{"
    );
    let _ = writeln!(output, "    screen_id: {:?},", compiled.id);
    let _ = writeln!(
        output,
        "    layout: {crate_path}::LayoutSpec {{ kind: {}, spacing: {}, padding: {} }},",
        emit_layout_kind(compiled.layout.kind, crate_path),
        compiled.layout.spacing,
        compiled.layout.padding
    );
    let _ = writeln!(output, "    nodes: &[");
    for node in &compiled.nodes {
        let _ = writeln!(output, "        {crate_path}::CompiledNode {{");
        let _ = writeln!(output, "            id: {:?},", node.id);
        let _ = writeln!(
            output,
            "            bounds: {crate_path}::Rect {{ x: {}, y: {}, width: {}, height: {} }},",
            node.bounds.x, node.bounds.y, node.bounds.width, node.bounds.height
        );
        let _ = writeln!(
            output,
            "            kind: {},",
            emit_node_kind(&node.kind, crate_path)
        );
        let _ = writeln!(output, "        }},");
    }
    let _ = writeln!(output, "    ],");
    let _ = writeln!(output, "    golden_references: &[");
    for golden_reference in &compiled.golden_references {
        let _ = writeln!(output, "        {crate_path}::GoldenReferenceEntry {{");
        let _ = writeln!(output, "            node_id: {:?},", golden_reference.node_id);
        let _ = writeln!(
            output,
            "            bounds: {crate_path}::Rect {{ x: {}, y: {}, width: {}, height: {} }},",
            golden_reference.bounds.x,
            golden_reference.bounds.y,
            golden_reference.bounds.width,
            golden_reference.bounds.height
        );
        let _ = writeln!(
            output,
            "            text_key: {},",
            emit_optional_string(golden_reference.text_key.as_deref())
        );
        let _ = writeln!(
            output,
            "            color_token: {},",
            emit_optional_string(golden_reference.color_token.as_deref())
        );
        let _ = writeln!(
            output,
            "            cv_checks: {},",
            emit_cv_checks(&golden_reference.cv_checks, crate_path)
        );
        let _ = writeln!(output, "        }},");
    }
    let _ = writeln!(output, "    ],");
    for (field, approvals) in [
        ("approved_text_packages", &compiled.approved_text_packages),
        ("approved_font_packages", &compiled.approved_font_packages),
        ("approved_image_packages", &compiled.approved_image_packages),
    ] {
        if approvals.is_empty() {
            let _ = writeln!(output, "    {field}: &[],");
            continue;
        }
        let _ = writeln!(output, "    {field}: &[");
        for approval in approvals {
            let _ = writeln!(
                output,
                "        {crate_path}::PackageApproval {{ locale: {:?}, package_id: {:?}, sha256: {:?} }},",
                approval.locale, approval.package_id, approval.sha256
            );
        }
        let _ = writeln!(output, "    ],");
    }
    let _ = writeln!(output, "}};");
    let _ = writeln!(
        output,
        "pub fn screen() -> &'static {crate_path}::CompiledScreenPackage {{ &GENERATED_MEDUI_PACKAGE }}"
    );
    let _ = writeln!(
        output,
        "pub fn primary_text_node_id() -> &'static str {{ GENERATED_PRIMARY_TEXT_NODE_ID }}"
    );
    output
}

fn emit_layout_kind(kind: LayoutKind, crate_path: &str) -> String {
    match kind {
        LayoutKind::Vertical => format!("{crate_path}::LayoutKind::Vertical"),
        LayoutKind::Horizontal => format!("{crate_path}::LayoutKind::Horizontal"),
    }
}

fn emit_node_kind(kind: &NodeKind, crate_path: &str) -> String {
    match kind {
        NodeKind::CriticalButton {
            requirement_id,
            label_text_key,
            color_token,
            on_press,
        } => format!(
            "{crate_path}::CompiledNodeKind::CriticalButton({crate_path}::CriticalButtonSpec {{ requirement_id: {requirement_id:?}, text_key: {label_text_key:?}, color_token: {color_token:?}, on_press: {} }})",
            emit_system_event(*on_press, crate_path)
        ),
        NodeKind::VulkanViewport { stream_source } => format!(
            "{crate_path}::CompiledNodeKind::VulkanViewport({crate_path}::ViewportReservation {{ stream_source: {stream_source:?} }})"
        ),
        NodeKind::SignalTrace {
            stream_source,
            color_token,
        } => format!(
            "{crate_path}::CompiledNodeKind::SignalTrace({crate_path}::SignalTraceSpec {{ stream_source: {stream_source:?}, color_token: {color_token:?} }})"
        ),
        NodeKind::Label {
            text_key,
            color_token,
        } => format!(
            "{crate_path}::CompiledNodeKind::Label({crate_path}::LabelSpec {{ text_key: {text_key:?}, color_token: {color_token:?} }})"
        ),
        NodeKind::Clock { format } => format!(
            "{crate_path}::CompiledNodeKind::Clock({crate_path}::ClockSpec {{ format: {} }})",
            emit_clock_format(*format, crate_path)
        ),
        NodeKind::NumericDisplay {
            requirement_id,
            template_id,
            source,
            color_token,
        } => format!(
            "{crate_path}::CompiledNodeKind::NumericDisplay({crate_path}::NumericDisplaySpec {{ requirement_id: {requirement_id:?}, template_id: {template_id:?}, source: {source:?}, color_token: {color_token:?} }})"
        ),
        NodeKind::StatusIndicator {
            requirement_id,
            source,
            state_text_keys,
            color_tokens,
        } => format!(
            "{crate_path}::CompiledNodeKind::StatusIndicator({crate_path}::StatusIndicatorSpec {{ requirement_id: {requirement_id:?}, source: {source:?}, state_text_keys: {}, color_tokens: {} }})",
            emit_str_slice(state_text_keys),
            emit_str_slice(color_tokens)
        ),
        NodeKind::Panel { color_token } => format!(
            "{crate_path}::CompiledNodeKind::Panel({crate_path}::PanelSpec {{ color_token: {color_token:?} }})"
        ),
        NodeKind::Image { image_id } => format!(
            "{crate_path}::CompiledNodeKind::Image({crate_path}::ImageSpec {{ image_id: {image_id:?} }})"
        ),
        NodeKind::Button {
            label_text_key,
            color_token,
            source,
            requirement_id,
        } => format!(
            "{crate_path}::CompiledNodeKind::Button({crate_path}::ButtonSpec {{ text_key: {label_text_key:?}, color_token: {color_token:?}, source: {source:?}, requirement_id: {} }})",
            emit_optional_string(requirement_id.as_deref())
        ),
        NodeKind::TextInput {
            source,
            max_length,
            glyph_set_id,
            color_token,
            requirement_id,
        } => format!(
            "{crate_path}::CompiledNodeKind::TextInput({crate_path}::TextInputSpec {{ source: {source:?}, max_length: {max_length}, glyph_set_id: {glyph_set_id:?}, color_token: {color_token:?}, requirement_id: {} }})",
            emit_optional_string(requirement_id.as_deref())
        ),
    }
}

fn emit_clock_format(format: ClockFormat, crate_path: &str) -> String {
    match format {
        ClockFormat::TimeSeconds => format!("{crate_path}::ClockFormat::TimeSeconds"),
        ClockFormat::DateTimeSeconds => format!("{crate_path}::ClockFormat::DateTimeSeconds"),
    }
}

fn emit_str_slice(values: &[String]) -> String {
    format!(
        "&[{}]",
        values
            .iter()
            .map(|value| format!("{value:?}"))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn emit_system_event(event: SystemEvent, crate_path: &str) -> String {
    match event {
        SystemEvent::NoOp => format!("{crate_path}::SystemEvent::NoOp"),
        SystemEvent::TriggerHalt => format!("{crate_path}::SystemEvent::TriggerHalt"),
    }
}

fn emit_optional_string(value: Option<&str>) -> String {
    value
        .map(|entry| format!("Some({entry:?})"))
        .unwrap_or_else(|| "None".to_string())
}

fn emit_cv_checks(checks: &[CvCheckKind], crate_path: &str) -> String {
    if checks.is_empty() {
        "&[]".to_string()
    } else {
        format!(
            "&[{}]",
            checks
                .iter()
                .map(|check| match check {
                    CvCheckKind::Bounds => format!("{crate_path}::CvCheckKind::Bounds"),
                    CvCheckKind::ColorHash => format!("{crate_path}::CvCheckKind::ColorHash"),
                })
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trustsc_text_schema::{
        ApprovedString, AtlasGlyph, CompiledGlyph, CompiledTextRun, DeterminismEvidence, FontAsset, TextDirection,
        TextPackage, TextureAtlas,
    };

    const SAMPLE_MEDUI: &str = r#"
Screen HelloWorld {
    layout: Vertical { spacing: 16px; padding: 24px; }

    @safety_critical(cv_check: [Bounds, ColorHash])
    CriticalButton {
        id: hello-world-label;
        requirement: "REQ-HELLO-001";
        width: Fill;
        height: 80px;
        label: t("STR-HELLO-WORLD");
        color: Theme.Colors.PrimaryAction;
        on_press: NoOp;
    }

    VulkanViewport {
        id: hello-world-viewport;
        width: Fill;
        height: 280px;
        stream_source: "HELLO_WORLD_SIM";
    }
}
"#;

    #[test]
    fn emits_generated_package_for_minimal_vertical_screen() {
        let generated = compile_medui_source_to_rust(
            SAMPLE_MEDUI,
            CompileOptions::new(800, 480),
            TextPackages::standard_only(&sample_text_package()),
            ImagePackages::none(),
        )
        .expect("sample medui should compile");

        assert!(generated.contains("pub const GENERATED_MEDUI_PACKAGE"));
        assert!(generated.contains("screen_id: \"HelloWorld\""));
        assert!(generated.contains("id: \"hello-world-label\""));
        assert!(generated.contains("stream_source: \"HELLO_WORLD_SIM\""));
        assert!(generated.contains(
            "cv_checks: &[::trustsc::CvCheckKind::Bounds, ::trustsc::CvCheckKind::ColorHash]"
        ));
        assert!(generated.contains("pub fn screen() -> &'static ::trustsc::CompiledScreenPackage"));
        assert!(generated.contains("pub fn primary_text_node_id() -> &'static str"));
    }

    #[test]
    fn compiles_a_signal_trace_node_with_stream_source_and_color() {
        let source = SAMPLE_MEDUI.replace(
            "    VulkanViewport {\n        id: hello-world-viewport;\n        width: Fill;\n        height: 280px;\n        stream_source: \"HELLO_WORLD_SIM\";\n    }\n",
            "    SignalTrace {\n        id: hello-world-trace;\n        width: Fill;\n        height: 280px;\n        stream_source: \"HELLO_WORLD_ECG\";\n        color: Theme.Colors.Nominal;\n    }\n",
        );

        let generated = compile_medui_source_to_rust(
            &source,
            CompileOptions::new(800, 480),
            TextPackages::standard_only(&sample_text_package()),
            ImagePackages::none(),
        )
        .expect("signal trace screen should compile");

        assert!(generated.contains(
            "::trustsc::CompiledNodeKind::SignalTrace(::trustsc::SignalTraceSpec { stream_source: \"HELLO_WORLD_ECG\", color_token: \"Theme.Colors.Nominal\" })"
        ));
    }

    #[test]
    fn rejects_a_signal_trace_with_an_unknown_color_token() {
        let source = SAMPLE_MEDUI.replace(
            "    VulkanViewport {\n        id: hello-world-viewport;\n        width: Fill;\n        height: 280px;\n        stream_source: \"HELLO_WORLD_SIM\";\n    }\n",
            "    SignalTrace {\n        id: hello-world-trace;\n        width: Fill;\n        height: 280px;\n        stream_source: \"HELLO_WORLD_ECG\";\n        color: Theme.Colors.DoesNotExist;\n    }\n",
        );

        let error = compile_medui_source_to_rust(
            &source,
            CompileOptions::new(800, 480),
            TextPackages::standard_only(&sample_text_package()),
            ImagePackages::none(),
        )
        .expect_err("unknown theme color token should be rejected");

        assert!(error.to_string().contains("unknown theme color token"));
    }

    #[test]
    fn rejects_missing_requirement_binding() {
        let source = SAMPLE_MEDUI.replace("        requirement: \"REQ-HELLO-001\";\n", "");
        let error = compile_medui_source_to_rust(
            &source,
            CompileOptions::new(800, 480),
            TextPackages::standard_only(&sample_text_package()),
            ImagePackages::none(),
        )
        .expect_err("critical buttons must bind requirements");

        assert_eq!(
            error.to_string(),
            "CriticalButton hello-world-label must declare `requirement`"
        );
    }

    #[test]
    fn rejects_layouts_that_exceed_the_available_surface() {
        let source = SAMPLE_MEDUI.replace("        height: 280px;\n", "        height: 420px;\n");
        let error = compile_medui_source_to_rust(
            &source,
            CompileOptions::new(800, 480),
            TextPackages::standard_only(&sample_text_package()),
            ImagePackages::none(),
        )
        .expect_err("oversized layouts should be rejected");

        assert_eq!(
            error.to_string(),
            "layout exceeds available surface"
        );
    }

    #[test]
    fn rejects_the_widest_translation_that_overflows_button_bounds() {
        let source = SAMPLE_MEDUI.replace("        width: Fill;\n", "        width: 80px;\n");
        let error = compile_medui_source_to_rust(
            &source,
            CompileOptions::new(800, 480),
            TextPackages::standard_only(&sample_text_package()),
            ImagePackages::none(),
        )
        .expect_err("widest translation should be rejected at compile time");

        assert_eq!(
            error.to_string(),
            "text key STR-HELLO-WORLD for component hello-world-label exceeds bounds in locale fr-FR: required width=96 height=16, available width=80 height=80"
        );
    }

    /// The sample package with its en-US run broken into `lines` baselines, 20px apart.
    fn wrapped_text_package(lines: i32) -> TextPackage {
        let mut package = sample_text_package();
        let run = &mut package.runs[0];
        let first = run.glyphs[0];
        run.glyphs = (0..lines)
            .map(|line| CompiledGlyph {
                x: 0,
                y: first.y + 20 * line,
                ..first
            })
            .collect();
        sealed(package)
    }

    #[test]
    fn a_three_line_run_in_a_two_line_box_is_over_budget() {
        let compile = |height: &str| {
            let source = format!(
                "Screen Probe {{\n    layout: Vertical {{ spacing: 0px; padding: 0px; }}\n    Label {{\n        id: notice;\n        width: Fill;\n        height: {height};\n        text: t(\"STR-HELLO-WORLD\");\n        color: Theme.Colors.Title;\n    }}\n}}\n"
            );
            compile_medui_source_to_rust(
                &source,
                CompileOptions::new(800, 480),
                TextPackages::standard_only(&wrapped_text_package(3)),
                ImagePackages::none(),
            )
        };

        // Two lines are 20 + 16 px high, three are 40 + 16 px.
        let error = compile("36px").expect_err("three lines in a two-line box");
        assert_eq!(error.code(), Some("MEDUI-E050"));
        assert!(error.to_string().contains("height=56 (lines=3)"), "{error}");
        compile("56px").expect("three lines fit");
    }

    const MONITOR_MEDUI: &str = r#"
Screen NeuroSense500 {
    layout: Vertical { spacing: 8px; padding: 16px; }

    Row {
        id: topbar;
        height: 48px;
        spacing: 16px;
        Label {
            id: device-title;
            width: 340px;
            height: 48px;
            text: t("STR-NS-TITLE");
            color: Theme.Colors.Title;
        }
        Clock {
            id: wall-clock;
            width: Fill;
            height: 48px;
            format: DateTimeSeconds;
        }
        StatusIndicator {
            id: system-status;
            width: 200px;
            height: 48px;
            requirement: "REQ-NS-003";
            source: "MONITOR_STATUS";
            states: [t("STR-NS-NOMINAL"), t("STR-NS-ALERT"), t("STR-NS-FAULT")];
        }
    }

    @safety_critical(cv_check: [Bounds, ColorHash])
    NumericDisplay {
        id: sedation-index;
        width: Fill;
        height: 120px;
        requirement: "REQ-NS-001";
        template: "TPL-SEDATION-INDEX";
        source: "SEDATION_INDEX";
        color: Theme.Colors.ScoreDigits;
    }

    VulkanViewport {
        id: eeg-dsa;
        width: Fill;
        height: Fill;
        stream_source: "EEG_DSA";
    }
}
"#;

    #[test]
    fn compiles_monitor_screen_with_row_to_flat_absolute_bounds() {
        let standard = monitor_text_package();
        let display = display_text_package();
        let generated = compile_medui_source_to_rust(
            MONITOR_MEDUI,
            CompileOptions::new(1280, 720),
            TextPackages::with_displays(&standard, &[&display]),
            ImagePackages::none(),
        )
        .expect("monitor screen should compile");

        // The Row disappears: only its children remain, at absolute positions.
        assert!(!generated.contains("topbar"));
        // Row children: title at padding, clock fills between, status flush right.
        assert!(generated.contains("id: \"device-title\""));
        assert!(generated.contains("bounds: ::trustsc::Rect { x: 16, y: 16, width: 340, height: 48 }"));
        assert!(generated.contains("bounds: ::trustsc::Rect { x: 372, y: 16, width: 676, height: 48 }"));
        assert!(generated.contains("bounds: ::trustsc::Rect { x: 1064, y: 16, width: 200, height: 48 }"));
        // Vertical flow after the row: numeric display then viewport filling the rest.
        assert!(generated.contains("bounds: ::trustsc::Rect { x: 16, y: 72, width: 1248, height: 120 }"));
        assert!(generated.contains("bounds: ::trustsc::Rect { x: 16, y: 200, width: 1248, height: 504 }"));
        // Kinds emitted fully qualified.
        assert!(generated.contains("::trustsc::CompiledNodeKind::Label(::trustsc::LabelSpec"));
        assert!(generated.contains("::trustsc::ClockFormat::DateTimeSeconds"));
        assert!(generated.contains(
            "state_text_keys: &[\"STR-NS-NOMINAL\", \"STR-NS-ALERT\", \"STR-NS-FAULT\"]"
        ));
        // Golden reference for the safety-critical numeric display: bounds + color, no text key.
        assert!(generated.contains("node_id: \"sedation-index\""));
        assert!(generated.contains("color_token: Some(\"Theme.Colors.ScoreDigits\")"));
    }

    #[test]
    fn row_spacing_of_zero_is_legal() {
        // ADR-014: 0px is legal for layout spacing/padding, including a Row's `spacing`.
        let source = MONITOR_MEDUI.replace("        spacing: 16px;", "        spacing: 0px;");
        let standard = monitor_text_package();
        let display = display_text_package();
        let generated = compile_medui_source_to_rust(
            &source,
            CompileOptions::new(1280, 720),
            TextPackages::with_displays(&standard, &[&display]),
            ImagePackages::none(),
        )
        .expect("Row spacing: 0px should compile");

        // With zero spacing, the title (340px) is immediately followed by the clock, and the
        // Fill clock absorbs the spacing that used to be reserved (708 = 1248 - 340 - 200).
        assert!(generated.contains("bounds: ::trustsc::Rect { x: 16, y: 16, width: 340, height: 48 }"));
        assert!(generated.contains("bounds: ::trustsc::Rect { x: 356, y: 16, width: 708, height: 48 }"));
    }

    #[test]
    fn rejects_status_state_wider_than_its_bounds() {
        let standard = monitor_text_package();
        let display = display_text_package();
        // Shrink the status indicator below the widest fr-FR state label (2 glyphs = 16px).
        let source = MONITOR_MEDUI.replace(
            "            width: 200px;\n            height: 48px;\n            requirement: \"REQ-NS-003\";",
            "            width: 15px;\n            height: 48px;\n            requirement: \"REQ-NS-003\";",
        );
        let error = compile_medui_source_to_rust(
            &source,
            CompileOptions::new(1280, 720),
            TextPackages::with_displays(&standard, &[&display]),
            ImagePackages::none(),
        )
        .expect_err("over-wide status state should be rejected");

        assert!(error.to_string().contains("exceeds bounds"), "{error}");
    }

    #[test]
    fn rejects_numeric_display_without_display_package() {
        let standard = monitor_text_package();
        let error = compile_medui_source_to_rust(
            MONITOR_MEDUI,
            CompileOptions::new(1280, 720),
            TextPackages::standard_only(&standard),
            ImagePackages::none(),
        )
        .expect_err("numeric display requires the display package");

        assert_eq!(error.code(), Some(code::UNKNOWN_RESOURCE_ID), "{error}");
    }

    #[test]
    fn rejects_numeric_display_narrower_than_its_worst_case_digits() {
        let standard = monitor_text_package();
        let display = display_text_package();
        // Worst case is 2 × 26px = 52px wide; a 240px-wide fixed screen leaves 240-32=208 for
        // content, so shrink via an explicit narrow width instead.
        let source = MONITOR_MEDUI.replace(
            "        id: sedation-index;\n        width: Fill;",
            "        id: sedation-index;\n        width: 51px;",
        );
        let error = compile_medui_source_to_rust(
            &source,
            CompileOptions::new(1280, 720),
            TextPackages::with_displays(&standard, &[&display]),
            ImagePackages::none(),
        )
        .expect_err("too-narrow numeric display should be rejected");

        assert!(error.to_string().contains("does not fit its bounds"), "{error}");
    }

    #[test]
    fn rejects_nested_row_containers() {
        let source = MONITOR_MEDUI.replace(
            "        Label {",
            "        Row {\n            id: inner;\n            height: 24px;\n        }\n        Label {",
        );
        let standard = monitor_text_package();
        let display = display_text_package();
        let error = compile_medui_source_to_rust(
            &source,
            CompileOptions::new(1280, 720),
            TextPackages::with_displays(&standard, &[&display]),
            ImagePackages::none(),
        )
        .expect_err("nested rows should be rejected");

        assert!(
            error.to_string().contains("nested Row containers are not supported"),
            "{error}"
        );
    }

    #[test]
    fn rejects_rows_in_horizontal_screen_layouts() {
        let source = MONITOR_MEDUI.replace(
            "layout: Vertical { spacing: 8px; padding: 16px; }",
            "layout: Horizontal { spacing: 8px; padding: 16px; }",
        );
        let standard = monitor_text_package();
        let display = display_text_package();
        let error = compile_medui_source_to_rust(
            &source,
            CompileOptions::new(1280, 720),
            TextPackages::with_displays(&standard, &[&display]),
            ImagePackages::none(),
        )
        .expect_err("rows require a vertical screen layout");

        assert!(
            error.to_string().contains("Row containers require a Vertical screen layout"),
            "{error}"
        );
    }

    #[test]
    fn rejects_clock_narrower_than_its_fixed_format() {
        // DateTimeSeconds needs 19 glyphs × 8px = 152px.
        let source = MONITOR_MEDUI.replace(
            "            id: wall-clock;\n            width: Fill;",
            "            id: wall-clock;\n            width: 151px;",
        );
        let standard = monitor_text_package();
        let display = display_text_package();
        let error = compile_medui_source_to_rust(
            &source,
            CompileOptions::new(1280, 720),
            TextPackages::with_displays(&standard, &[&display]),
            ImagePackages::none(),
        )
        .expect_err("too-narrow clock should be rejected");

        assert!(error.to_string().contains("does not fit its bounds"), "{error}");
    }

    #[test]
    fn status_indicator_without_colors_defaults_to_the_neutral_theme_token() {
        let standard = monitor_text_package();
        let display = display_text_package();
        let generated = compile_medui_source_to_rust(
            MONITOR_MEDUI,
            CompileOptions::new(1280, 720),
            TextPackages::with_displays(&standard, &[&display]),
            ImagePackages::none(),
        )
        .expect("monitor screen should compile");

        assert!(generated.contains("Theme.Colors.Neutral"), "{generated}");
        assert!(!generated.contains("Theme.Colors.StatusState"), "{generated}");
    }

    #[test]
    fn rejects_a_numeric_glyph_set_entry_with_no_matching_atlas_glyph() {
        let standard = monitor_text_package();
        let mut display = display_text_package();
        // Remove the widest digit's atlas glyph: the sedation-index budget check measures it,
        // and must fail loudly rather than silently under-measuring height.
        display.atlas_glyphs.retain(|glyph| glyph.glyph_id != 109);

        let error = compile_medui_source_to_rust(
            MONITOR_MEDUI,
            CompileOptions::new(1280, 720),
            TextPackages::with_displays(&standard, &[&display]),
            ImagePackages::none(),
        )
        .expect_err("a numeric glyph set entry with a dangling atlas reference should be rejected");

        assert!(error.to_string().contains("does not exist in the package"), "{error}");
    }

    /// ADR-014 positioning fixture: zero padding, a full-width topbar Row with a background
    /// and only positioned children, and two positioned top-level components filling the rest.
    /// Uses the same 8px-advance monitor_text_package/display_text_package fixtures.
    const POSITIONED_MEDUI: &str = r#"
Screen PositionedMonitor {
    layout: Vertical { spacing: 8px; padding: 0px; }
    surface: 1280px, 720px;
    Row {
        id: topbar;
        height: 48px;
        background: Theme.Colors.TopbarBackground;
        Label {
            id: device-title;
            width: 340px;
            height: 48px;
            position: 16px, 0px;
            text: t("STR-NS-TITLE");
            color: Theme.Colors.Title;
        }
        Clock {
            id: wall-clock;
            width: 448px;
            height: 48px;
            position: 372px, 0px;
            format: DateTimeSeconds;
        }
    }
    @safety_critical(cv_check: [Bounds, ColorHash])
    NumericDisplay {
        id: sedation-index;
        width: 512px;
        height: 512px;
        position: 752px, 56px;
        requirement: "REQ-NS-001";
        template: "TPL-SEDATION-INDEX";
        source: "SEDATION_INDEX";
        color: Theme.Colors.ScoreDigits;
    }
    VulkanViewport {
        id: eeg-dsa;
        width: 736px;
        height: 656px;
        position: 0px, 56px;
        stream_source: "EEG_DSA";
    }
}
"#;

    fn compile_positioned(source: &str) -> TrustScResult<String> {
        let standard = monitor_text_package();
        let display = display_text_package();
        compile_medui_source_to_rust(
            source,
            CompileOptions::new(1280, 720),
            TextPackages::with_displays(&standard, &[&display]),
            ImagePackages::none(),
        )
    }

    #[test]
    fn compiles_positioned_screen_with_exact_declared_rects() {
        let generated = compile_positioned(POSITIONED_MEDUI)
            .expect("positioned monitor screen should compile");

        // The surface pin is emitted as the app's single source of truth.
        assert!(generated.contains("pub const GENERATED_MEDUI_SURFACE: (u32, u32) = (1280, 720);"));
        // Full-width Panel underlay synthesized from the Row background at padding 0.
        assert!(generated.contains(r#"id: "topbar-background""#));
        assert!(generated.contains(
            r#"::trustsc::CompiledNodeKind::Panel(::trustsc::PanelSpec { color_token: "Theme.Colors.TopbarBackground" })"#
        ));
        assert!(generated.contains("bounds: ::trustsc::Rect { x: 0, y: 0, width: 1280, height: 48 }"));
        // Positioned nodes land at EXACTLY their declared coordinates.
        assert!(generated.contains("bounds: ::trustsc::Rect { x: 16, y: 0, width: 340, height: 48 }"));
        assert!(generated.contains("bounds: ::trustsc::Rect { x: 372, y: 0, width: 448, height: 48 }"));
        assert!(generated.contains("bounds: ::trustsc::Rect { x: 752, y: 56, width: 512, height: 512 }"));
        assert!(generated.contains("bounds: ::trustsc::Rect { x: 0, y: 56, width: 736, height: 656 }"));
    }

    #[test]
    fn a_row_background_is_listed_before_a_control_declared_before_its_row() {
        // A positioned node declared first, over the area of the row declared after it.
        let source = POSITIONED_MEDUI.replacen(
            "    Row {",
            "    VulkanViewport {\n        id: early;\n        width: 8px;\n        height: 8px;\n        position: 1000px, 8px;\n        stream_source: \"EEG_DSA\";\n    }\n    Row {",
            1,
        );
        let generated = compile_positioned(&source).expect("an underlay is overlap-exempt");
        let at = |id: &str| generated.find(&format!("id: {id:?}")).expect("a compiled node");
        assert!(at("topbar-background") < at("early"));
    }

    #[test]
    fn positioned_nodes_get_automatic_bounds_golden_references() {
        let generated = compile_positioned(POSITIONED_MEDUI)
            .expect("positioned monitor screen should compile");

        // Four positioned nodes -> four golden entries; the Panel gets none.
        assert_eq!(generated.matches("::trustsc::GoldenReferenceEntry {").count(), 4);
        assert!(!generated.contains(r#"node_id: "topbar-background""#));
        // Un-annotated positioned nodes are pinned with Bounds only.
        assert!(generated.contains(r#"node_id: "device-title""#));
        assert!(generated.contains(r#"node_id: "wall-clock""#));
        assert!(generated.contains(r#"node_id: "eeg-dsa""#));
        // The @safety_critical positioned node gets ONE merged entry (its own checks already
        // contain Bounds — no duplicate).
        assert_eq!(generated.matches(r#"node_id: "sedation-index""#).count(), 1);
        assert!(generated.contains(
            "cv_checks: &[::trustsc::CvCheckKind::Bounds, ::trustsc::CvCheckKind::ColorHash]"
        ));
    }

    #[test]
    fn positioned_component_rejects_widest_translation_growth() {
        // The epic's headline requirement: the title box is pinned at exactly the width of the
        // widest approved translation (fr-FR "ABC" = 3 glyphs x 8px = 24px). A translation
        // growing by a single pixel must fail the compile — the i18n alert.
        let fits = POSITIONED_MEDUI
            .replace("            width: 340px;", "            width: 24px;");
        compile_positioned(&fits).expect("box exactly as wide as the widest translation fits");

        let overflows = POSITIONED_MEDUI
            .replace("            width: 340px;", "            width: 23px;");
        let error = compile_positioned(&overflows)
            .expect_err("a pinned box narrower than the widest approved translation must fail");
        assert!(error.to_string().contains("exceeds bounds"), "{error}");
    }

    #[test]
    fn rejects_positioned_child_escaping_its_row() {
        // Push the clock 1px below the 48px row.
        let source = POSITIONED_MEDUI.replace(
            "            position: 372px, 0px;",
            "            position: 372px, 1px;",
        );
        let error = compile_positioned(&source).expect_err("escaping row child must fail");
        assert!(error.to_string().contains("escapes its Row topbar"), "{error}");
    }

    #[test]
    fn rejects_positioned_component_escaping_the_surface() {
        // 769 + 512 = 1281 > 1280.
        let source = POSITIONED_MEDUI.replace(
            "        position: 752px, 56px;",
            "        position: 769px, 56px;",
        );
        let error = compile_positioned(&source).expect_err("surface escape must fail");
        assert!(error.to_string().contains("escapes the padded surface"), "{error}");
        assert_eq!(error.code(), Some(code::LAYOUT_OVERFLOW));
    }

    #[test]
    fn rejects_overlapping_positioned_components() {
        // Slide the numeric display left onto the viewport (700 < 736 = viewport right edge).
        let source = POSITIONED_MEDUI.replace(
            "        position: 752px, 56px;",
            "        position: 700px, 56px;",
        );
        let error = compile_positioned(&source).expect_err("overlap must fail");
        assert!(
            error.to_string().contains("overlaps component"),
            "{error}"
        );

        // Positioned-vs-flow: raise the viewport into the topbar row's flow children.
        let source = POSITIONED_MEDUI.replace(
            "        position: 0px, 56px;",
            "        position: 0px, 40px;",
        );
        let error = compile_positioned(&source).expect_err("positioned-vs-flow overlap must fail");
        assert!(error.to_string().contains("overlaps component"), "{error}");
    }

    #[test]
    fn rejects_fill_with_position() {
        let source = POSITIONED_MEDUI.replace(
            "        width: 736px;",
            "        width: Fill;",
        );
        let error = compile_positioned(&source).expect_err("Fill + position must fail");
        assert!(
            error.to_string().contains("`position` requires fixed `width`/`height`"),
            "{error}"
        );
    }

    #[test]
    fn rejects_surface_pin_mismatch() {
        let source = POSITIONED_MEDUI.replace(
            "    surface: 1280px, 720px;",
            "    surface: 1920px, 1080px;",
        );
        let error = compile_positioned(&source).expect_err("surface pin mismatch must fail");
        assert!(
            error.to_string().contains("declares surface 1920x1080 but the build configured 1280x720"),
            "{error}"
        );
    }

    #[test]
    fn rejects_unknown_theme_color_token() {
        let source = POSITIONED_MEDUI.replace(
            "            color: Theme.Colors.Title;",
            "            color: Theme.Colors.Titel;",
        );
        let error = compile_positioned(&source).expect_err("unknown token must fail");
        assert!(
            error.to_string().contains("unknown theme color token `Theme.Colors.Titel`"),
            "{error}"
        );
        assert!(error.to_string().contains("Theme.Colors.Title"), "{error}");
    }

    #[test]
    fn rejects_a_user_id_colliding_with_a_synthesized_background_id() {
        let source = POSITIONED_MEDUI.replace(
            "        id: sedation-index;",
            "        id: topbar-background;",
        );
        let error = compile_positioned(&source).expect_err("duplicate node id must fail");
        assert!(
            error.to_string().contains("duplicate node id topbar-background"),
            "{error}"
        );
    }

    #[test]
    fn zero_is_legal_for_layout_but_not_for_component_sizes() {
        // POSITIONED_MEDUI already exercises padding: 0px and position: ...,0px — compiled above.
        let source = POSITIONED_MEDUI.replace(
            "            width: 340px;",
            "            width: 0px;",
        );
        let error = compile_positioned(&source).expect_err("zero component width must fail");
        assert!(error.to_string().contains("greater than zero"), "{error}");
    }

    fn sample_image_package() -> ImagePackage {
        let mut package = ImagePackage {
            id: "LOGO-TEST".to_string(),
            width: 144,
            height: 48,
            pixels: vec![0u8; 144 * 48 * 4],
            evidence: trustsc_image_schema::ImageEvidence {
                package_sha256: "0".repeat(64),
                source_sha256: "1".repeat(64),
                toolchain_id: "test".to_string(),
                build_recipe_sha256: "2".repeat(64),
            },
        };
        package.evidence.package_sha256 = hex(package.content_sha256());
        package
    }

    /// POSITIONED_MEDUI with the numeric display swapped for a positioned Image, compiled with
    /// one approved 144x48 test image.
    fn image_medui(width: &str, height: &str, source: &str) -> String {
        POSITIONED_MEDUI.replace(
            r#"    @safety_critical(cv_check: [Bounds, ColorHash])
    NumericDisplay {
        id: sedation-index;
        width: 512px;
        height: 512px;
        position: 752px, 56px;
        requirement: "REQ-NS-001";
        template: "TPL-SEDATION-INDEX";
        source: "SEDATION_INDEX";
        color: Theme.Colors.ScoreDigits;
    }"#,
            &format!(
                r#"    Image {{
        id: acme-logo;
        width: {width};
        height: {height};
        position: 752px, 56px;
        source: {source};
    }}"#
            ),
        )
    }

    fn compile_with_image(source: &str) -> TrustScResult<String> {
        let standard = monitor_text_package();
        let display = display_text_package();
        let images = [sample_image_package()];
        compile_medui_source_to_rust(
            source,
            CompileOptions::new(1280, 720),
            TextPackages::with_displays(&standard, &[&display]),
            ImagePackages::new(&images),
        )
    }

    #[test]
    fn compiles_an_image_at_its_intrinsic_size_with_an_automatic_bounds_golden() {
        let generated = compile_with_image(&image_medui("144px", "48px", r#"img("LOGO-TEST")"#))
            .expect("image screen should compile");

        assert!(generated.contains(
            r#"::trustsc::CompiledNodeKind::Image(::trustsc::ImageSpec { image_id: "LOGO-TEST" })"#
        ));
        assert!(generated.contains("bounds: ::trustsc::Rect { x: 752, y: 56, width: 144, height: 48 }"));
        // Positioned image -> automatic Bounds golden reference.
        assert!(generated.contains(r#"node_id: "acme-logo""#));
    }

    #[test]
    fn rejects_an_image_whose_declared_size_differs_from_the_package() {
        let error = compile_with_image(&image_medui("144px", "40px", r#"img("LOGO-TEST")"#))
            .expect_err("size mismatch must fail");
        assert!(
            error.to_string().contains(
                "declares 144x40 but image package LOGO-TEST is 144x48; images render at intrinsic size only"
            ),
            "{error}"
        );
    }

    #[test]
    fn rejects_an_unknown_image_id_and_malformed_img_references() {
        let error = compile_with_image(&image_medui("144px", "48px", r#"img("LOGO-NOPE")"#))
            .expect_err("unknown image id must fail");
        assert!(
            error.to_string().contains("unknown image package LOGO-NOPE"),
            "{error}"
        );

        let error = compile_with_image(&image_medui("144px", "48px", r#""LOGO-TEST""#))
            .expect_err("plain quoted source must fail for Image");
        assert!(error.to_string().contains("img("), "{error}");
    }

    #[test]
    fn rejects_colorhash_on_an_image() {
        let source = image_medui("144px", "48px", r#"img("LOGO-TEST")"#).replace(
            "    Image {",
            "    @safety_critical(cv_check: [Bounds, ColorHash])
    Image {",
        );
        let error = compile_with_image(&source).expect_err("ColorHash on Image must fail");
        assert!(
            error.to_string().contains("cannot use the ColorHash CV check"),
            "{error}"
        );
    }

    const INTERACTIVE_MEDUI: &str = r#"
Screen InteractivePanel {
    layout: Vertical { spacing: 8px; padding: 16px; }

    Button {
        id: ack-button;
        width: 240px;
        height: 64px;
        label: t("STR-ACK");
        color: Theme.Colors.PrimaryAction;
        source: "ACK_BUTTON";
        requirement: "REQ-NS-004";
    }

    TextInput {
        id: patient-id-input;
        width: 512px;
        height: 48px;
        position: 16px, 200px;
        source: "PATIENT_ID";
        max_length: 16;
        charset: AsciiText;
        color: Theme.Colors.Title;
    }
}
"#;

    fn compile_interactive(source: &str) -> TrustScResult<String> {
        compile_medui_source_to_rust(
            source,
            CompileOptions::new(800, 480),
            TextPackages::standard_only(&interactive_text_package()),
            ImagePackages::none(),
        )
    }

    #[test]
    fn emits_button_and_text_input_kinds_with_golden_references() {
        let generated =
            compile_interactive(INTERACTIVE_MEDUI).expect("interactive screen should compile");

        assert!(generated.contains(
            r#"::trustsc::CompiledNodeKind::Button(::trustsc::ButtonSpec { text_key: "STR-ACK", color_token: "Theme.Colors.PrimaryAction", source: "ACK_BUTTON", requirement_id: Some("REQ-NS-004") })"#
        ));
        assert!(generated.contains(
            r#"::trustsc::CompiledNodeKind::TextInput(::trustsc::TextInputSpec { source: "PATIENT_ID", max_length: 16, glyph_set_id: "SET-ASCII-TEXT", color_token: "Theme.Colors.Title", requirement_id: None })"#
        ));
        // The positioned TextInput gets the automatic ADR-014 Bounds golden reference pinning
        // box and tint but never content (dynamic, NumericDisplay precedent).
        assert!(generated.contains(r#"node_id: "patient-id-input""#));
        assert!(generated.contains(
            "bounds: ::trustsc::Rect { x: 16, y: 200, width: 512, height: 48 }"
        ));
        let golden_section = generated
            .split("golden_references: &[")
            .nth(1)
            .expect("golden section exists");
        assert!(golden_section.contains(r#"color_token: Some("Theme.Colors.Title")"#));
        assert!(!golden_section.contains(r#"text_key: Some("STR-ACK")"#)); // button is not safety/positioned
    }

    #[test]
    fn text_input_charset_defaults_to_ascii_text() {
        let source = INTERACTIVE_MEDUI.replace("        charset: AsciiText;\n", "");
        let generated = compile_interactive(&source).expect("default charset should compile");
        assert!(generated.contains(r#"glyph_set_id: "SET-ASCII-TEXT""#));
    }

    #[test]
    fn rejects_on_press_on_interactive_widgets() {
        let source = INTERACTIVE_MEDUI.replace(
            "        source: \"ACK_BUTTON\";\n",
            "        source: \"ACK_BUTTON\";\n        on_press: NoOp;\n",
        );
        let error = compile_interactive(&source).expect_err("on_press on Button must fail");
        assert_eq!(
            error.to_string(),
            "Button ack-button must not declare `on_press` — framework-governed system events belong to CriticalButton (ADR-015)"
        );

        let source = INTERACTIVE_MEDUI.replace(
            "        source: \"PATIENT_ID\";\n",
            "        source: \"PATIENT_ID\";\n        on_press: TriggerHalt;\n",
        );
        let error = compile_interactive(&source).expect_err("on_press on TextInput must fail");
        assert!(
            error.to_string().starts_with("TextInput patient-id-input must not declare `on_press`"),
            "{error}"
        );
    }

    #[test]
    fn rejects_unknown_charsets_and_invalid_max_length() {
        let source = INTERACTIVE_MEDUI.replace("charset: AsciiText;", "charset: Klingon;");
        let error = compile_interactive(&source).expect_err("unknown charset must fail");
        assert!(
            error.to_string().contains("unsupported charset `Klingon`"),
            "{error}"
        );
        assert!(error.to_string().contains("approved charsets are: AsciiText"), "{error}");

        let source = INTERACTIVE_MEDUI.replace("max_length: 16;", "max_length: 0;");
        let error = compile_interactive(&source).expect_err("zero max_length must fail");
        assert!(
            error.to_string().contains("max_length must be a positive integer"),
            "{error}"
        );

        let source = INTERACTIVE_MEDUI.replace("        max_length: 16;\n", "");
        let error = compile_interactive(&source).expect_err("missing max_length must fail");
        assert_eq!(
            error.to_string(),
            "TextInput patient-id-input must declare `max_length`"
        );
    }

    #[test]
    fn rejects_a_text_input_budget_exceeding_its_pinned_box() {
        // 50 occurrences of the widest glyph ('W', advance 12) require 600px > 512px available.
        let source = INTERACTIVE_MEDUI.replace("max_length: 16;", "max_length: 50;");
        let error = compile_interactive(&source).expect_err("over-budget max_length must fail");
        assert_eq!(
            error.to_string(),
            "TextInput patient-id-input does not fit its bounds: max_length 50 of the widest 'W' glyph requires width=600 height=16, available width=512 height=48"
        );
    }

    #[test]
    fn rejects_a_button_without_a_source() {
        let source = INTERACTIVE_MEDUI.replace("        source: \"ACK_BUTTON\";\n", "");
        let error = compile_interactive(&source).expect_err("Button without source must fail");
        assert_eq!(error.to_string(), "Button ack-button must declare `source`");
    }

    /// Standard-package fixture for interactive screens: the ACK button label in en-US and a
    /// same-width fr-FR, plus the printable-ASCII text glyph set ('A' at 8px advance and the
    /// widest glyph 'W' at 12px) the TextInput budget measures against.
    fn interactive_text_package() -> TextPackage {
        let glyph = |glyph_id: u32, width: u16, advance_x: i32| AtlasGlyph {
            atlas_index: 0,
            glyph_id,
            x: 0,
            y: 0,
            width,
            height: 16,
            bearing_x: 0,
            bearing_y: 0,
            advance_x,
        };
        let string = |id: &str, locale: &str, value: &str| ApprovedString {
            id: id.to_string(),
            locale: locale.to_string(),
            value: value.to_string(),
            direction: TextDirection::LeftToRight,
        };
        let run = |id: &str, source: &str, locale: &str, glyph_count: usize| CompiledTextRun {
            id: id.to_string(),
            source_string_id: source.to_string(),
            locale: locale.to_string(),
            bidi_level: 0,
            glyphs: (0..glyph_count)
                .map(|index| CompiledGlyph {
                    atlas_index: 0,
                    glyph_id: 1,
                    x: index as i32 * 8,
                    y: 0,
                    advance_x: 8,
                })
                .collect(),
        };

        sealed(TextPackage {
            fonts: vec![FontAsset {
                family: "Approved Sans".to_string(),
                source_path: "fonts/approved.ttf".to_string(),
                sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .to_string(),
                face_index: 0,
                pixel_height: 16,
                locales: vec!["en-US".to_string(), "fr-FR".to_string()],
            }],
            approved_strings: vec![
                string("STR-ACK", "en-US", "ACK"),
                string("STR-ACK", "fr-FR", "ACQ"),
            ],
            atlases: vec![TextureAtlas {
                width: 4,
                height: 4,
                pixels: vec![1; 16],
            }],
            atlas_glyphs: vec![glyph(1, 8, 8), glyph(50, 8, 8), glyph(51, 12, 12)],
            runs: vec![
                run("RUN-ACK-EN", "STR-ACK", "en-US", 3),
                run("RUN-ACK-FR", "STR-ACK", "fr-FR", 3),
            ],
            numeric_glyph_sets: vec![NumericGlyphSet {
                id: ASCII_TEXT_GLYPH_SET_ID.to_string(),
                locale: "en-US".to_string(),
                entries: vec![
                    trustsc_text_schema::NumericGlyphEntry {
                        character: 'A',
                        glyph_id: 50,
                        atlas_index: 0,
                        advance_x: 8,
                    },
                    trustsc_text_schema::NumericGlyphEntry {
                        character: 'W',
                        glyph_id: 51,
                        atlas_index: 0,
                        advance_x: 12,
                    },
                ],
            }],
            numeric_templates: vec![],
            evidence: DeterminismEvidence {
                package_sha256:
                    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                        .to_string(),
                toolchain_id: "rust-1.87.0".to_string(),
                unicode_version: "15.1.0".to_string(),
                build_recipe_sha256:
                    "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210"
                        .to_string(),
            },
        })
    }

    /// Standard-package fixture for monitor screens: title and status strings in en-US and a
    /// wider fr-FR, plus the clock glyph set (digits, '-', ':', space) at 8px advances.
    fn monitor_text_package() -> TextPackage {
        let mut atlas_glyphs = vec![
            // Glyph 1: the generic 8x16 text glyph every run reuses.
            AtlasGlyph {
                atlas_index: 0,
                glyph_id: 1,
                x: 0,
                y: 0,
                width: 8,
                height: 16,
                bearing_x: 0,
                bearing_y: 0,
                advance_x: 8,
            },
        ];
        // Glyphs 30..42: digits 0-9, '-', ':' (8x16); glyph 43: space (zero-size, advance 8).
        for glyph_id in 30..=42u32 {
            atlas_glyphs.push(AtlasGlyph {
                atlas_index: 0,
                glyph_id,
                x: 0,
                y: 0,
                width: 8,
                height: 16,
                bearing_x: 0,
                bearing_y: 0,
                advance_x: 8,
            });
        }
        atlas_glyphs.push(AtlasGlyph {
            atlas_index: 0,
            glyph_id: 43,
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            bearing_x: 0,
            bearing_y: 0,
            advance_x: 8,
        });

        let string = |id: &str, locale: &str, value: &str| ApprovedString {
            id: id.to_string(),
            locale: locale.to_string(),
            value: value.to_string(),
            direction: TextDirection::LeftToRight,
        };
        let run = |id: &str, source: &str, locale: &str, glyph_count: usize| CompiledTextRun {
            id: id.to_string(),
            source_string_id: source.to_string(),
            locale: locale.to_string(),
            bidi_level: 0,
            glyphs: (0..glyph_count)
                .map(|index| CompiledGlyph {
                    atlas_index: 0,
                    glyph_id: 1,
                    x: index as i32 * 8,
                    y: 0,
                    advance_x: 8,
                })
                .collect(),
        };

        let mut entries = Vec::new();
        for (offset, character) in "0123456789-:".chars().enumerate() {
            entries.push(trustsc_text_schema::NumericGlyphEntry {
                character,
                glyph_id: 30 + offset as u32,
                atlas_index: 0,
                advance_x: 8,
            });
        }
        entries.push(trustsc_text_schema::NumericGlyphEntry {
            character: ' ',
            glyph_id: 43,
            atlas_index: 0,
            advance_x: 8,
        });

        sealed(TextPackage {
            fonts: vec![FontAsset {
                family: "Approved Sans".to_string(),
                source_path: "fonts/approved.ttf".to_string(),
                sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .to_string(),
                face_index: 0,
                pixel_height: 16,
                locales: vec!["en-US".to_string(), "fr-FR".to_string()],
            }],
            approved_strings: vec![
                string("STR-NS-TITLE", "en-US", "AB"),
                string("STR-NS-TITLE", "fr-FR", "ABC"),
                string("STR-NS-NOMINAL", "en-US", "N"),
                string("STR-NS-NOMINAL", "fr-FR", "N"),
                string("STR-NS-ALERT", "en-US", "A"),
                string("STR-NS-ALERT", "fr-FR", "AL"),
                string("STR-NS-FAULT", "en-US", "F"),
                string("STR-NS-FAULT", "fr-FR", "FD"),
            ],
            atlases: vec![TextureAtlas {
                width: 4,
                height: 4,
                pixels: vec![1; 16],
            }],
            atlas_glyphs,
            runs: vec![
                run("RUN-NS-TITLE-EN", "STR-NS-TITLE", "en-US", 2),
                run("RUN-NS-TITLE-FR", "STR-NS-TITLE", "fr-FR", 3),
                run("RUN-NS-NOMINAL-EN", "STR-NS-NOMINAL", "en-US", 1),
                run("RUN-NS-NOMINAL-FR", "STR-NS-NOMINAL", "fr-FR", 1),
                run("RUN-NS-ALERT-EN", "STR-NS-ALERT", "en-US", 1),
                run("RUN-NS-ALERT-FR", "STR-NS-ALERT", "fr-FR", 2),
                run("RUN-NS-FAULT-EN", "STR-NS-FAULT", "en-US", 1),
                run("RUN-NS-FAULT-FR", "STR-NS-FAULT", "fr-FR", 2),
            ],
            numeric_glyph_sets: vec![NumericGlyphSet {
                id: CLOCK_GLYPH_SET_ID.to_string(),
                locale: "en-US".to_string(),
                entries,
            }],
            numeric_templates: vec![],
            evidence: DeterminismEvidence {
                package_sha256:
                    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                        .to_string(),
                toolchain_id: "rust-1.87.0".to_string(),
                unicode_version: "15.1.0".to_string(),
                build_recipe_sha256:
                    "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210"
                        .to_string(),
            },
        })
    }

    /// Display-package fixture: 48px digits (26px advances) and the affixless sedation template.
    fn display_text_package() -> TextPackage {
        let mut atlas_glyphs = Vec::new();
        let mut entries = Vec::new();
        for (offset, character) in "0123456789".chars().enumerate() {
            let glyph_id = 100 + offset as u32;
            atlas_glyphs.push(AtlasGlyph {
                atlas_index: 0,
                glyph_id,
                x: 0,
                y: 0,
                width: 24,
                height: 48,
                bearing_x: 0,
                bearing_y: 0,
                advance_x: 26,
            });
            entries.push(trustsc_text_schema::NumericGlyphEntry {
                character,
                glyph_id,
                atlas_index: 0,
                advance_x: 26,
            });
        }

        sealed(TextPackage {
            fonts: vec![FontAsset {
                family: "Approved Sans".to_string(),
                source_path: "fonts/approved.ttf".to_string(),
                sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .to_string(),
                face_index: 0,
                pixel_height: 48,
                locales: vec!["en-US".to_string()],
            }],
            approved_strings: vec![ApprovedString {
                id: "STR-DISPLAY-DIGITS".to_string(),
                locale: "en-US".to_string(),
                value: "0123456789".to_string(),
                direction: TextDirection::LeftToRight,
            }],
            atlases: vec![TextureAtlas {
                width: 4,
                height: 4,
                pixels: vec![1; 16],
            }],
            atlas_glyphs,
            runs: vec![CompiledTextRun {
                id: "RUN-DISPLAY-DIGITS".to_string(),
                source_string_id: "STR-DISPLAY-DIGITS".to_string(),
                locale: "en-US".to_string(),
                bidi_level: 0,
                glyphs: vec![CompiledGlyph {
                    atlas_index: 0,
                    glyph_id: 100,
                    x: 0,
                    y: 0,
                    advance_x: 26,
                }],
            }],
            numeric_glyph_sets: vec![NumericGlyphSet {
                id: "SET-DISPLAY-DIGITS-48".to_string(),
                locale: "en-US".to_string(),
                entries,
            }],
            numeric_templates: vec![trustsc_text_schema::NumericTemplate {
                id: "TPL-SEDATION-INDEX".to_string(),
                locale: "en-US".to_string(),
                prefix_run_id: None,
                suffix_run_id: None,
                glyph_set_id: "SET-DISPLAY-DIGITS-48".to_string(),
                max_chars: 2,
                allow_negative: false,
            }],
            evidence: DeterminismEvidence {
                package_sha256:
                    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                        .to_string(),
                toolchain_id: "rust-1.87.0".to_string(),
                unicode_version: "15.1.0".to_string(),
                build_recipe_sha256:
                    "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210"
                        .to_string(),
            },
        })
    }

    fn hex(digest: [u8; 32]) -> String {
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// A fixture package whose evidence records its content, as a baker's does.
    fn sealed(mut package: TextPackage) -> TextPackage {
        let digest = package.content_sha256().expect("unambiguous fixture");
        package.evidence.package_sha256 = hex(digest);
        package
    }

    #[test]
    fn refuses_to_approve_a_package_whose_content_is_not_what_its_evidence_records() {
        let mut stale = sample_text_package();
        stale.atlas_glyphs[0].advance_x += 1;
        let error = compile_medui_source_to_rust(
            "Screen Probe {\n    layout: Vertical { spacing: 0px; padding: 0px; }\n    Label {\n        id: title;\n        width: Fill;\n        height: 80px;\n        text: t(\"STR-HELLO-WORLD\");\n        color: Theme.Colors.Title;\n    }\n}\n",
            CompileOptions::new(800, 480),
            TextPackages::standard_only(&stale),
            ImagePackages::none(),
        )
        .expect_err("stale evidence");
        assert!(error.to_string().contains("does not match its package_sha256"), "{error}");
    }

    fn sample_text_package() -> TextPackage {
        sealed(TextPackage {
            fonts: vec![FontAsset {
                family: "Approved Sans".to_string(),
                source_path: "fonts/approved.ttf".to_string(),
                sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .to_string(),
                face_index: 0,
                pixel_height: 16,
                locales: vec!["en-US".to_string(), "fr-FR".to_string()],
            }],
            approved_strings: vec![
                ApprovedString {
                    id: "STR-HELLO-WORLD".to_string(),
                    locale: "en-US".to_string(),
                    value: "Hello World!".to_string(),
                    direction: TextDirection::LeftToRight,
                },
                ApprovedString {
                    id: "STR-HELLO-WORLD".to_string(),
                    locale: "fr-FR".to_string(),
                    value: "Bonjour monde!".to_string(),
                    direction: TextDirection::LeftToRight,
                },
            ],
            atlases: vec![TextureAtlas {
                width: 4,
                height: 4,
                pixels: vec![1; 16],
            }],
            atlas_glyphs: vec![
                AtlasGlyph {
                    atlas_index: 0,
                    glyph_id: 1,
                    x: 0,
                    y: 0,
                    width: 56,
                    height: 16,
                    bearing_x: 0,
                    bearing_y: 0,
                    advance_x: 56,
                },
                AtlasGlyph {
                    atlas_index: 0,
                    glyph_id: 2,
                    x: 0,
                    y: 0,
                    width: 96,
                    height: 16,
                    bearing_x: 0,
                    bearing_y: 0,
                    advance_x: 96,
                },
            ],
            runs: vec![
                CompiledTextRun {
                    id: "RUN-HELLO-EN".to_string(),
                    source_string_id: "STR-HELLO-WORLD".to_string(),
                    locale: "en-US".to_string(),
                    bidi_level: 0,
                    glyphs: vec![CompiledGlyph {
                        atlas_index: 0,
                        glyph_id: 1,
                        x: 0,
                        y: 0,
                        advance_x: 56,
                    }],
                },
                CompiledTextRun {
                    id: "RUN-HELLO-FR".to_string(),
                    source_string_id: "STR-HELLO-WORLD".to_string(),
                    locale: "fr-FR".to_string(),
                    bidi_level: 0,
                    glyphs: vec![CompiledGlyph {
                        atlas_index: 0,
                        glyph_id: 2,
                        x: 0,
                        y: 0,
                        advance_x: 96,
                    }],
                },
            ],
            numeric_glyph_sets: vec![],
            numeric_templates: vec![],
            evidence: DeterminismEvidence {
                package_sha256:
                    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                        .to_string(),
                toolchain_id: "rust-1.87.0".to_string(),
                unicode_version: "15.1.0".to_string(),
                build_recipe_sha256:
                    "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210"
                        .to_string(),
            },
        })
    }

    const HELLO_WORLD_MEDUI: &str =
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/hello_world/hello_world.medui"));
    const NEUROSENSE_MEDUI: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/class_c_monitor/neurosense.medui"
    ));

    #[test]
    fn source_bytes_distinguish_encoding_failures_and_position_them() {
        assert_eq!(
            parse_medui_bytes(HELLO_WORLD_MEDUI.as_bytes()),
            parse_medui_source(HELLO_WORLD_MEDUI)
        );
        for (source, line, column) in [
            (b"\xff".as_slice(), 1, 1),
            (b"// valid UTF-8: \xc3\xa9\r\n\n\xe2\x82".as_slice(), 3, 1),
            // Two bytes of `é` count as two columns.
            (b"// \xc3\xa9 \xff".as_slice(), 1, 7),
        ] {
            let diagnostics =
                parse_medui_bytes(source).expect_err("invalid UTF-8 must fail before parsing");
            assert_eq!(diagnostics[0].code, code::SOURCE_NOT_UTF8);
            assert_eq!(diagnostics[0].line, Some(line));
            assert_eq!(diagnostics[0].column, Some(column));
        }
    }

    #[test]
    fn authored_ids_are_unique_across_rows_and_root_components_at_parse_time() {
        let leaf = |id| {
            format!(
                "Label {{\nid: {id};\nwidth: 10px;\nheight: 10px;\ntext: t(\"STR-X\");\ncolor: Theme.Colors.Title;\n}}\n"
            )
        };
        let row = |id, child| format!("Row {{\nid: {id};\nheight: 10px;\n{} }}\n", leaf(child));
        for body in [
            format!("{}{}", row("row-a", "shared"), row("row-b", "shared")),
            format!("{}{}", leaf("shared"), row("row", "shared")),
            format!("{}{}", row("shared", "child-a"), row("shared", "child-b")),
        ] {
            let source = screen_with(&body);
            let error = parse_medui_source(&source)
                .expect_err("duplicate authored id must fail during parsing");
            let second = source
                .lines()
                .enumerate()
                .filter(|(_, line)| line.trim() == "id: shared;")
                .nth(1)
                .unwrap()
                .0
                + 1;
            assert_eq!(error[0].code, code::DUPLICATE_NODE_ID);
            assert_eq!(error[0].line, Some(second as u32));
            assert_eq!(error[0].column, Some(5));
        }
    }

    #[test]
    fn a_container_id_written_after_its_children_is_the_later_declaration() {
        let leaf = "Label {\nid: shared;\nwidth: 10px;\nheight: 10px;\ntext: t(\"STR-X\");\ncolor: Theme.Colors.Title;\n}\n";
        let source = screen_with(&format!("Row {{\nheight: 10px;\n{leaf}id: shared;\n}}\n"));
        let last_id_line = source
            .lines()
            .enumerate()
            .filter(|(_, line)| *line == "id: shared;")
            .last()
            .unwrap()
            .0
            + 1;
        let errors = parse_medui_source(&source).expect_err("the row and child ids collide");
        assert_eq!(errors[0].code, code::DUPLICATE_NODE_ID);
        assert_eq!(errors[0].line, Some(last_id_line as u32));
    }

    /// A valid value of `domain`, chosen so that only the repetition can be refused.
    fn sample(domain: PropDomain) -> &'static str {
        match domain {
            PropDomain::Identifier => "name",
            PropDomain::DimensionPx { .. } => "10px",
            PropDomain::Position => "0px, 0px",
            PropDomain::PositiveInteger | PropDomain::MaxLength => "2",
            PropDomain::QuotedSource
            | PropDomain::StreamSource
            | PropDomain::TemplateId
            | PropDomain::RequirementId { .. } => "\"S\"",
            PropDomain::TextKey => "t(\"STR-A\")",
            PropDomain::TextKeyList => "[t(\"STR-A\")]",
            PropDomain::ColorToken => "Theme.Colors.Title",
            PropDomain::ColorTokenList => "[Theme.Colors.Title]",
            PropDomain::ImageRef => "img(\"A\")",
            PropDomain::SystemEvent => "NoOp",
            PropDomain::ClockFormat => "TimeSeconds",
            PropDomain::Charset => "AsciiText",
            PropDomain::NamedValue { members } => members[0],
        }
    }

    /// Every field of every component and container, from the tables the parser consults: written
    /// twice, whether the two values are equal or not, the second is refused at its key.
    #[test]
    fn every_repeated_field_is_refused_at_the_repetition() {
        for schema in container_schemas().iter().chain(widget_catalog()) {
            for property in schema.properties {
                let line = format!("        {}: {};\n", property.key, sample(property.domain));
                // Adjacent, and with another field between the two.
                let other = if property.key == "id" { "height: 10px" } else { "id: other" };
                for (between, at) in [(String::new(), 5), (format!("        {other};\n"), 6)] {
                    let source = screen_with(&format!("{} {{\n{line}{between}{line}}}\n", schema.kind_name));
                    let error = parse_medui_source(&source).expect_err(&source).remove(0);
                    assert_eq!(
                        (error.code, error.line, error.column),
                        (code::UNEXPECTED_TOKEN, Some(at), Some(9)),
                        "{source}"
                    );
                }
            }
        }
    }

    #[test]
    fn parse_medui_source_is_deterministic_for_example_screens() {
        for source in [HELLO_WORLD_MEDUI, NEUROSENSE_MEDUI] {
            let first = parse_medui_source(source).expect("example screen should parse");
            let second = parse_medui_source(source).expect("example screen should parse");
            assert_eq!(first, second);
        }
    }

    /// Wraps `body` in the smallest screen that reaches component parsing.
    fn screen_with(body: &str) -> String {
        format!(
            "Screen Broken {{\n\
             layout: Vertical {{ spacing: 8px; padding: 0px; }}\n\
             {body}\n\
             }}\n"
        )
    }

    #[test]
    fn parse_time_diagnostics_carry_their_registered_code() {
        // The code is assigned where the condition is detected, so this table pins raise site to
        // identity. It is the regression guard for the message-matching classifier this replaced:
        // rewording any message below must not change the code it reports.
        let cases: &[(&str, &str, &str)] = &[
            (
                "unknown component",
                "Bogus {\nid: x;\n}",
                code::UNKNOWN_COMPONENT,
            ),
            (
                "unknown field",
                "CriticalButton {\nbogus_prop: 1;\n}",
                code::UNKNOWN_FIELD,
            ),
            (
                "missing field",
                "CriticalButton {\nid: x;\n}",
                code::MISSING_FIELD,
            ),
            (
                "nested row",
                "Row {\nid: outer;\nheight: 80px;\nRow {\nid: inner;\nheight: 40px;\n}\n}",
                code::NESTED_ROW,
            ),
            (
                "safety annotation on a Row",
                "@safety_critical(cv_check: [Bounds])\nRow {\nid: outer;\nheight: 80px;\n}",
                code::FORBIDDEN_CONSTRUCT,
            ),
            (
                "unknown CV check",
                "@safety_critical(cv_check: [Bogus])\nLabel {\nid: x;\n}",
                code::UNKNOWN_CV_CHECK,
            ),
            (
                "identifier with a space",
                "Label {\nid: not an id;\n}",
                code::UNEXPECTED_TOKEN,
            ),
        ];

        for (what, body, expected) in cases {
            let source = screen_with(body);
            let diagnostics =
                parse_medui_source(&source).expect_err(&format!("{what} should not parse"));
            assert_eq!(diagnostics.len(), 1, "{what}");
            assert_eq!(
                diagnostics[0].code, *expected,
                "{what}: message was {:?}",
                diagnostics[0].message
            );
        }
    }

    #[test]
    fn compile_time_errors_carry_their_registered_code() {
        // `MEDUI-E014` and `MEDUI-E030` are raised after parsing, so they are reached through a
        // full compile rather than `parse_medui_source`. Going through the string-returning entry
        // point also covers the single-diagnostic path that must not flatten the identity.
        let duplicate = POSITIONED_MEDUI.replace(
            "        id: sedation-index;",
            "        id: topbar-background;",
        );
        assert_eq!(
            compile_positioned(&duplicate)
                .expect_err("duplicate node id must fail")
                .code(),
            Some(code::DUPLICATE_NODE_ID)
        );

        let unknown_token = POSITIONED_MEDUI.replace(
            "            color: Theme.Colors.Title;",
            "            color: Theme.Colors.Titel;",
        );
        assert_eq!(
            compile_positioned(&unknown_token)
                .expect_err("unknown theme color token must fail")
                .code(),
            Some(code::UNKNOWN_COLOR_TOKEN)
        );
    }

    #[test]
    fn every_raise_site_declares_a_code() {
        // The needle is assembled at runtime so this assertion does not match itself in the
        // source text it scans.
        let needle = concat!("ValidationError", "::new(");
        let occurrences = include_str!("lib.rs").matches(needle).count();
        assert_eq!(
            occurrences, 0,
            "an untagged raise site would report the `code::UNEXPECTED_TOKEN` fallback instead of \
             its own identity; raise it through `coded(code::…, …)` instead"
        );
    }

    #[test]
    fn diagnostics_carry_the_source_line_for_broken_inputs() {
        // Every case below is a pure syntax error caught by `parse_screen` itself, where a line
        // number is always embedded in the message. Semantic errors caught later by
        // `compile_screen` (unknown color token, overlap, text budget) currently carry no line —
        // see `diagnostic_has_no_line_for_compile_time_only_errors` below, which documents that
        // honestly rather than asserting a line number `from_validation_error` cannot invent.
        let cases: &[(&str, u32)] = &[
            (
                "Screen Broken {\n\
                 layout: Vertical { spacing: 8px; padding: 0px; }\n\
                 Bogus {\n\
                 id: x;\n\
                 }\n\
                 }\n",
                3,
            ),
            (
                "Screen Broken {\n\
                 layout: Circular { spacing: 8px; padding: 0px; }\n\
                 CriticalButton {\n\
                 id: x;\n\
                 }\n\
                 }\n",
                2,
            ),
            (
                "Screen Broken {\n\
                 layout: Vertical { spacing: 8px; padding: 0px; }\n\
                 CriticalButton {\n\
                 bogus_prop: 1;\n\
                 }\n\
                 }\n",
                4,
            ),
        ];

        for (source, expected_line) in cases {
            let diagnostics = parse_medui_source(source).expect_err("input should not parse");
            assert_eq!(diagnostics.len(), 1);
            assert_eq!(
                diagnostics[0].line,
                Some(*expected_line),
                "message was: {}",
                diagnostics[0].message
            );
            assert_eq!(diagnostics[0].severity, Severity::Error);
        }
    }

    #[test]
    fn lone_quote_returns_a_positioned_diagnostic_instead_of_panicking() {
        let error = parse_quoted(Span { line: 7, column: 1 }, "requirement", "\"")
            .expect_err("a lone quote is not a delimited string");
        let diagnostic = Diagnostic::from_validation_error(&error);

        assert_eq!(diagnostic.code, code::UNEXPECTED_TOKEN);
        assert_eq!(diagnostic.line, Some(7));
        assert!(diagnostic.message.contains("quoted string"));
    }

    #[test]
    fn compile_time_errors_point_at_the_offending_token() {
        let source = "Screen Broken {\n\
             layout: Vertical { spacing: 8px; padding: 0px; }\n\
             CriticalButton {\n\
             id: broken-button;\n\
             requirement: \"REQ-BROKEN-001\";\n\
             width: Fill;\n\
             height: 80px;\n\
             label: t(\"STR-HELLO-WORLD\");\n\
             color: Theme.Colors.NotARealToken;\n\
             on_press: NoOp;\n\
             }\n\
             }\n";
        let error = compile_medui_source_to_rust(
            source,
            CompileOptions::new(800, 480),
            TextPackages::standard_only(&sample_text_package()),
            ImagePackages::none(),
        )
        .expect_err("unknown color token should not compile");
        let diagnostic = Diagnostic::from_validation_error(&error);
        assert_eq!(
            (diagnostic.line, diagnostic.column),
            (Some(9), Some(8)),
            "message was: {}",
            diagnostic.message
        );
    }

    #[test]
    fn compound_values_report_the_invalid_part_not_the_start_of_the_value() {
        for (component, line, token) in [
            ("Label", "position: 10px, bad;", "bad"),
            ("StatusIndicator", "states: [t(\"OK\"), invalid];", "invalid"),
        ] {
            let source = screen_with(&format!("{component} {{\nid: a;\n{line}\n}}\n"));
            let diagnostic = parse_medui_source(&source)
                .expect_err("the second part is invalid")
                .remove(0);
            assert_eq!(
                diagnostic.column,
                Some(line.find(token).unwrap() as u32 + 1),
                "{}",
                diagnostic.message
            );
        }
        let source = "Screen S {\nlayout: Vertical { spacing: 0px; padding: 0px; }\nsurface: 10px, bad;\n}\n";
        let diagnostic = parse_medui_source(source)
            .expect_err("the surface height is invalid")
            .remove(0);
        assert_eq!((diagnostic.line, diagnostic.column), (Some(3), Some(16)));
    }

    #[test]
    fn an_unknown_numeric_template_points_at_the_template_value() {
        let display = display_text_package();
        let displays = [&display];
        let source = screen_with(
            "NumericDisplay {\nid: n;\nwidth: 100px;\nheight: 100px;\nrequirement: \"R\";\ntemplate: \"TPL-NOPE\";\nsource: \"S\";\ncolor: Theme.Colors.Title;\n}\n",
        );
        let diagnostic = compile_medui_source(
            &source,
            &CompileOptions::new(800, 480),
            TextPackages::with_displays(&sample_text_package(), &displays),
            ImagePackages::none(),
        )
        .expect_err("unknown template")
        .remove(0);
        let line = source
            .lines()
            .position(|line| line.starts_with("template:"))
            .unwrap() as u32
            + 1;
        assert_eq!(
            (diagnostic.line, diagnostic.column),
            (Some(line), Some(11)),
            "{}",
            diagnostic.message
        );
    }

    /// Parses and compiles one component body, returning the first diagnostic's code.
    fn first_code(body: &str) -> &'static str {
        let display = display_text_package();
        let displays = [&display];
        compile_medui_source(
            &screen_with(body),
            &CompileOptions::new(800, 480),
            TextPackages::with_displays(&sample_text_package(), &displays),
            ImagePackages::none(),
        )
        .expect_err("body should not compile")[0]
            .code
    }

    #[test]
    fn each_registered_code_has_a_raise_site() {
        let label = |text: &str, color: &str, rest: &str| {
            format!("Label {{\nid: a;\nwidth: 340px;\nheight: 48px;\ntext: {text};\ncolor: {color};\n{rest}}}\n")
        };
        let hello = "t(\"STR-HELLO-WORLD\")";
        let title = "Theme.Colors.Title";
        let clock = |format: &str| {
            format!("Clock {{\nid: c;\nwidth: 340px;\nheight: 48px;\nformat: {format};\n}}\n")
        };
        for (body, expected) in [
            (label("\"Product\"", title, ""), code::HARDCODED_STRING),
            (label(hello, "Theme.Color.Title", ""), code::FIELD_VALUE_KIND),
            (
                label(hello, title, "").replace("340px", "\"340px\""),
                code::FIELD_VALUE_KIND,
            ),
            (clock("HH_MM"), code::NAMED_VALUE_OUTSIDE_SET),
            (clock("\"TimeSeconds\""), code::FIELD_VALUE_KIND),
            (
                "Image {\nid: i;\nwidth: 8px;\nheight: 8px;\nsource: img(\"MISSING\");\n}\n".to_string(),
                code::UNKNOWN_RESOURCE_ID,
            ),
            (
                "NumericDisplay {\nid: n;\nwidth: 100px;\nheight: 100px;\nrequirement: \"R\";\ntemplate: \"TPL-NOPE\";\nsource: \"S\";\ncolor: Theme.Colors.Title;\n}\n".to_string(),
                code::UNKNOWN_RESOURCE_ID,
            ),
            (
                "TextInput {\nid: t;\nwidth: 340px;\nheight: 48px;\nsource: \"S\";\nmax_length: 4;\ncharset: Klingon;\ncolor: Theme.Colors.Title;\n}\n".to_string(),
                code::CHARSET_ESCAPE,
            ),
            (
                label(hello, title, "position: 0px, 0px;\n").replace("340px", "Fill"),
                code::POSITION_REQUIRES_FIXED_SIZE,
            ),
        ] {
            assert_eq!(first_code(&body), expected, "{body}");
        }
    }

    #[test]
    fn a_key_absent_from_an_approved_locale_is_e032() {
        let mut package = sample_text_package();
        package.fonts[0].locales.push("zz-ZZ".to_string());
        let diagnostic = compile_medui_source(
            &screen_with("Label {\nid: a;\nwidth: 340px;\nheight: 48px;\ntext: t(\"STR-HELLO-WORLD\");\ncolor: Theme.Colors.Title;\n}\n"),
            &CompileOptions::new(800, 480),
            TextPackages::standard_only(&package),
            ImagePackages::none(),
        )
        .expect_err("zz-ZZ has no string")
        .remove(0);
        assert_eq!(diagnostic.code, code::TEXT_KEY_MISSING_LOCALE);
        assert!(diagnostic.message.contains("zz-ZZ"), "{}", diagnostic.message);
    }

    #[test]
    fn a_safety_critical_annotation_promotes_requirement_to_mandatory() {
        let package = interactive_text_package();
        let compile = |source: &str| {
            compile_medui_source(
                source,
                &CompileOptions::new(800, 480),
                TextPackages::standard_only(&package),
                ImagePackages::none(),
            )
        };
        let annotation = "@safety_critical(cv_check: [Bounds])\n";
        for (kind_line, source) in [
            ("Button {", INTERACTIVE_MEDUI),
            ("TextInput {", INTERACTIVE_MEDUI),
        ] {
            let plain = source
                .lines()
                .filter(|line| !line.trim_start().starts_with("requirement:"))
                .filter(|line| !line.trim_start().starts_with("@safety_critical"))
                .collect::<Vec<_>>()
                .join("\n");
            compile(&plain).expect("an unannotated node needs no requirement");
            let annotated = plain.replacen(kind_line, &format!("{annotation}{kind_line}"), 1);
            let diagnostic = compile(&annotated)
                .expect_err("an annotated node needs a requirement")
                .remove(0);
            assert_eq!(diagnostic.code, code::SAFETY_CRITICAL_WITHOUT_REQUIREMENT);
            let (index, line) = annotated
                .lines()
                .enumerate()
                .find(|(_, line)| line.contains("@safety_critical"))
                .unwrap();
            assert_eq!(
                (diagnostic.line, diagnostic.column),
                (
                    Some(index as u32 + 1),
                    Some(line.find('@').unwrap() as u32 + 1)
                )
            );
            let traced = annotated.replacen(
                kind_line,
                &format!("{kind_line}\nrequirement: \"REQ-1\";"),
                1,
            );
            compile(&traced).expect("an annotated node with a requirement compiles");
        }

        let critical = screen_with(&format!(
            "{annotation}CriticalButton {{\nid: c;\nwidth: 10px;\nheight: 10px;\nlabel: t(\"K\");\ncolor: Theme.Colors.Title;\non_press: NoOp;\n}}\n"
        ));
        assert_eq!(
            compile(&critical).expect_err("missing field")[0].code,
            code::MISSING_FIELD
        );
    }

    #[test]
    fn a_blank_mandatory_requirement_in_a_built_ast_does_not_compile() {
        let mut screen = parse_medui_source(&screen_with(
            "CriticalButton {\nid: c;\nrequirement: \"R\";\nwidth: 340px;\nheight: 48px;\nlabel: t(\"STR-HELLO-WORLD\");\ncolor: Theme.Colors.Title;\non_press: NoOp;\n}\n",
        ))
        .expect("source should parse");
        let ScreenItem::Component(node) = &mut screen.items[0] else {
            panic!("expected a component");
        };
        let NodeKind::CriticalButton { requirement_id, .. } = &mut node.kind else {
            panic!("expected a CriticalButton");
        };
        *requirement_id = "  ".to_string();
        let diagnostics = compile_screen_definition(
            screen,
            &CompileOptions::new(800, 480),
            TextPackages::standard_only(&sample_text_package()),
            ImagePackages::none(),
        )
        .expect_err("a blank requirement is no traceability identifier");
        assert_eq!(diagnostics[0].code, code::MISSING_FIELD);
    }

    /// `tests/golden/*.rs.txt` was captured from the compiler before it was split into phases.
    #[test]
    fn splitting_into_phases_left_the_example_output_byte_identical() {
        let standard = trustsc::default_standard_text_package().expect("standard package");
        let displays = trustsc::default_display_text_packages().expect("display packages");
        let displays = displays.iter().collect::<Vec<_>>();
        let images = trustsc::default_image_packages().expect("image packages");
        for (source, (width, height), golden) in [
            (
                HELLO_WORLD_MEDUI,
                (800, 480),
                include_str!("../tests/golden/hello_world.rs.txt"),
            ),
            (
                NEUROSENSE_MEDUI,
                (1920, 1080),
                include_str!("../tests/golden/neurosense.rs.txt"),
            ),
        ] {
            let generated = compile_medui_source_to_rust(
                source,
                CompileOptions::new(width, height),
                TextPackages::with_displays(&standard, &displays),
                ImagePackages::new(&images),
            )
            .expect("example screen should compile");
            assert_eq!(generated, golden);
        }
    }

    #[test]
    fn two_independent_semantic_errors_are_both_reported_in_source_order() {
        let source = screen_with(
            "Label {\nid: a;\nwidth: 10px;\nheight: 10px;\ntext: t(\"STR-NOPE\");\ncolor: Theme.Colors.Nope;\n}\n",
        );
        let diagnostics = compile_medui_source(
            &source,
            &CompileOptions::new(800, 480),
            TextPackages::standard_only(&sample_text_package()),
            ImagePackages::none(),
        )
        .expect_err("two unresolved names");
        assert_eq!(
            diagnostics.iter().map(|d| d.code).collect::<Vec<_>>(),
            [code::UNKNOWN_TEXT_KEY, code::UNKNOWN_COLOR_TOKEN]
        );
    }

    #[test]
    fn safety_runs_on_a_screen_whose_names_do_not_resolve() {
        let screen = parse(
            screen_with(
                "@safety_critical(cv_check: [Bounds])\nButton {\nid: a;\nwidth: 10px;\nheight: 10px;\nlabel: t(\"NOPE\");\ncolor: Theme.Colors.Nope;\nsource: \"S\";\n}\n",
            )
            .as_bytes(),
        )
        .expect("source should parse");
        assert!(!analyze(&screen, &SemanticInputs::default()).is_empty());
        let safety = validate_safety(&screen);
        assert_eq!(safety.len(), 1);
        assert_eq!(safety[0].code, code::SAFETY_CRITICAL_WITHOUT_REQUIREMENT);
    }

    #[test]
    fn layout_without_a_surface_reports_only_what_needs_none() {
        let screen = |body: &str| parse_medui_source(&screen_with(body)).expect("should parse");
        let wide = screen("Label {\nid: a;\nwidth: 900px;\nheight: 10px;\ntext: t(\"K\");\ncolor: Theme.Colors.Title;\n}\n");
        let outcome = resolve_layout(&wide, None);
        assert!(outcome.diagnostics.is_empty() && outcome.screen.is_none());
        assert_eq!(
            resolve_layout(&wide, Some((100, 100))).diagnostics[0].code,
            code::SURFACE_EXCEEDED
        );
        assert_eq!(
            resolve_layout(&wide, Some((0, 100))).diagnostics[0].code,
            local_code::SURFACE_CONFIGURATION
        );
        let mut twice = screen("Label {\nid: a;\nwidth: 9px;\nheight: 9px;\ntext: t(\"K\");\ncolor: Theme.Colors.Title;\n}\n");
        let copy = twice.items[0].clone();
        twice.items.push(copy);
        assert_eq!(
            resolve_layout(&twice, None).diagnostics[0].code,
            code::DUPLICATE_NODE_ID
        );
        let codes = resolve_layout(&twice, Some((100, 10)))
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code)
            .collect::<Vec<_>>();
        assert!(codes.contains(&code::SURFACE_EXCEEDED), "{codes:?}");
        assert!(codes.contains(&code::DUPLICATE_NODE_ID), "{codes:?}");
        let mut horizontal = screen("Row {\nid: r;\nheight: 9px;\nLabel {\nid: a;\nwidth: 9px;\nheight: 9px;\ntext: t(\"K\");\ncolor: Theme.Colors.Title;\n}\n}\n");
        horizontal.layout.kind = LayoutKind::Horizontal;
        assert_eq!(
            resolve_layout(&horizontal, None).diagnostics[0].code,
            code::FORBIDDEN_CONSTRUCT
        );
        let fill = screen("Label {\nid: a;\nwidth: Fill;\nheight: 10px;\nposition: 0px, 0px;\ntext: t(\"K\");\ncolor: Theme.Colors.Title;\n}\n");
        assert_eq!(
            resolve_layout(&fill, None).diagnostics[0].code,
            code::POSITION_REQUIRES_FIXED_SIZE
        );
    }

    #[test]
    fn a_field_another_component_defines_is_unknown_here() {
        let diagnostic = parse_medui_source(&screen_with(
            "Clock {\nid: c;\nwidth: 9px;\nheight: 9px;\nformat: TimeSeconds;\ncolor: Theme.Colors.Title;\n}\n",
        ))
        .expect_err("Clock has no color")
        .remove(0);
        assert_eq!(diagnostic.code, code::UNKNOWN_FIELD);
    }

    #[test]
    fn columns_are_utf8_byte_offsets_not_scalar_counts() {
        // `é` is one scalar and two bytes, so the second token starts at byte column 19.
        let source = screen_with("Label {\nid: title;\n  width: \"é\" 100px;\n}\n");
        let diagnostics = parse_medui_source(&source).expect_err("a second token must fail");
        let line = source.lines().nth(diagnostics[0].line.unwrap() as usize - 1).unwrap();
        assert_eq!(line, "  width: \"é\" 100px;");
        assert_eq!(diagnostics[0].code, code::UNEXPECTED_TOKEN);
        assert_eq!(diagnostics[0].column, Some(line.find("100px").unwrap() as u32 + 1));
        assert_eq!(diagnostics[0].column, Some(15));
    }

    #[test]
    fn layout_phase_diagnostics_carry_line_and_column() {
        let compile = |body: &str| {
            compile_medui_source(
                &screen_with(body),
                &CompileOptions::new(800, 480),
                TextPackages::standard_only(&sample_text_package()),
                ImagePackages::none(),
            )
            .expect_err("screen should not compile")
            .remove(0)
        };
        let label = |extra: &str, key: &str| {
            format!(
                "Label {{\nid: a;\n{extra}text: t(\"{key}\");\ncolor: Theme.Colors.Title;\n}}\n"
            )
        };
        let fixed = "width: 340px;\nheight: 48px;\n";
        for (body, expected_code, needle, token) in [
            (label(fixed, "STR-NOPE"), code::UNKNOWN_TEXT_KEY, "text:", "t("),
            (
                label("width: 4px;\nheight: 4px;\n", "STR-HELLO-WORLD"),
                code::TEXT_BUDGET_EXCEEDED,
                "text:",
                "t(",
            ),
            (
                label("width: 900px;\nheight: 48px;\n", "STR-HELLO-WORLD"),
                code::SURFACE_EXCEEDED,
                "width:",
                "900px",
            ),
            (
                format!(
                    "{}{}",
                    label(&format!("{fixed}position: 8px, 8px;\n"), "STR-HELLO-WORLD"),
                    label(&format!("{fixed}position: 9px, 9px;\n"), "STR-HELLO-WORLD")
                        .replace("id: a;", "id: b;"),
                ),
                code::LAYOUT_OVERFLOW,
                "position: 8px",
                "position",
            ),
        ] {
            let source = screen_with(&body);
            let (index, line) = source
                .lines()
                .enumerate()
                .find(|(_, line)| line.starts_with(needle))
                .expect("the offending line should exist");
            let diagnostic = compile(&body);
            assert_eq!(diagnostic.code, expected_code, "{}", diagnostic.message);
            assert_eq!(
                (diagnostic.line, diagnostic.column),
                (
                    Some(index as u32 + 1),
                    Some(line.find(token).unwrap() as u32 + 1)
                ),
                "{}",
                diagnostic.message
            );
        }
    }

    #[test]
    fn compile_screen_definition_rejects_empty_cv_check_list() {
        // The parser can never produce this shape (`@safety_critical(cv_check: [])` is a parse
        // error), but a directly-built AST (e.g. MedUI Studio's compile API) can — and it would
        // serialize to a `.medui` file that fails to re-parse if compilation accepted it.
        let screen = ScreenDefinition {
            id: "EmptyChecks".to_string(),
            layout: LayoutDefinition {
                kind: LayoutKind::Vertical,
                spacing: 8,
                padding: 0,
            },
            declared_surface: Some((800, 480)),
            items: vec![ScreenItem::Component(NodeDefinition {
                id: "title".to_string(),
                width: Dimension::Px(340),
                height: Dimension::Px(48),
                position: Some((16, 8)),
                kind: NodeKind::Label {
                    text_key: "STR-HELLO-WORLD".to_string(),
                    color_token: "Theme.Colors.Title".to_string(),
                },
                safety_critical: Some(SafetyCriticalDefinition { cv_checks: vec![] }),
                spans: Default::default(),
            })],
            spans: Default::default(),
        };
        let diagnostics = compile_screen_definition(
            screen,
            &CompileOptions::new(800, 480),
            TextPackages::standard_only(&sample_text_package()),
            ImagePackages::none(),
        )
        .expect_err("an empty cv_check list should not compile");
        assert!(
            diagnostics[0].message.contains("at least one CV check"),
            "message was: {}",
            diagnostics[0].message
        );
        assert!(
            diagnostics[0].message.contains("title"),
            "message should name the offending node, was: {}",
            diagnostics[0].message
        );
    }

    #[test]
    fn compile_medui_source_to_rust_matches_compile_then_emit_for_example_screens() {
        let standard_package =
            trustsc::default_standard_text_package().expect("standard package should build");
        let display_packages =
            trustsc::default_display_text_packages().expect("display packages should build");
        let display_refs = display_packages.iter().collect::<Vec<_>>();
        let image_packages =
            trustsc::default_image_packages().expect("image packages should build");

        for (source, width, height) in
            [(HELLO_WORLD_MEDUI, 800, 480), (NEUROSENSE_MEDUI, 1920, 1080)]
        {
            let options = CompileOptions::new(width, height);
            let text_packages = TextPackages::with_displays(&standard_package, &display_refs);
            let image_packages = ImagePackages::new(&image_packages);

            let via_to_rust =
                compile_medui_source_to_rust(source, options, text_packages, image_packages)
                    .expect("example screen should compile to rust");
            let via_compile_then_emit = {
                let compiled = compile_medui_source(source, &options, text_packages, image_packages)
                    .expect("example screen should compile");
                emit_rust_module(&compiled, options.crate_path)
            };

            assert_eq!(via_to_rust, via_compile_then_emit);
        }
    }

    #[test]
    fn compile_medui_source_yields_known_bounds_and_golden_references_for_neurosense() {
        let standard_package =
            trustsc::default_standard_text_package().expect("standard package should build");
        let display_packages =
            trustsc::default_display_text_packages().expect("display packages should build");
        let display_refs = display_packages.iter().collect::<Vec<_>>();
        let image_packages =
            trustsc::default_image_packages().expect("image packages should build");

        let compiled = compile_medui_source(
            NEUROSENSE_MEDUI,
            &CompileOptions::new(1920, 1080),
            TextPackages::with_displays(&standard_package, &display_refs),
            ImagePackages::new(&image_packages),
        )
        .expect("neurosense should compile");

        let find_node = |id: &str| {
            compiled
                .nodes
                .iter()
                .find(|node| node.id == id)
                .unwrap_or_else(|| panic!("expected a compiled node named `{id}`"))
        };
        let find_golden = |id: &str| {
            compiled
                .golden_references
                .iter()
                .find(|golden| golden.node_id == id)
                .unwrap_or_else(|| panic!("expected a golden reference for `{id}`"))
        };

        let device_title = find_node("device-title");
        assert_eq!(device_title.bounds, RectSpec { x: 16, y: 8, width: 340, height: 48 });

        let sedation_index = find_node("sedation-index");
        assert_eq!(
            sedation_index.bounds,
            RectSpec { x: 1392, y: 80, width: 512, height: 512 }
        );

        let device_title_golden = find_golden("device-title");
        assert_eq!(device_title_golden.text_key.as_deref(), Some("STR-NS-TITLE"));
        assert_eq!(device_title_golden.color_token.as_deref(), Some("Theme.Colors.Title"));
        assert_eq!(device_title_golden.cv_checks, vec![CvCheckKind::Bounds]);

        let sedation_index_golden = find_golden("sedation-index");
        assert_eq!(sedation_index_golden.bounds, sedation_index.bounds);
        assert_eq!(sedation_index_golden.text_key, None);
        assert_eq!(
            sedation_index_golden.color_token.as_deref(),
            Some("Theme.Colors.ScoreDigits")
        );
        assert_eq!(
            sedation_index_golden.cv_checks,
            vec![CvCheckKind::Bounds, CvCheckKind::ColorHash]
        );
    }

    #[test]
    fn compile_medui_source_reports_a_line_number_for_syntax_errors() {
        let source = "Screen Broken {\n\
             layout: Circular { spacing: 8px; padding: 0px; }\n\
             CriticalButton {\n\
             id: x;\n\
             }\n\
             }\n";
        let diagnostics = compile_medui_source(
            source,
            &CompileOptions::new(800, 480),
            TextPackages::standard_only(&sample_text_package()),
            ImagePackages::none(),
        )
        .expect_err("malformed layout should not compile");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].line, Some(2));
    }

    /// One screen exercising every `NodeKind` variant except `Panel` (compiler-synthesized only,
    /// see `serialize::node_kind_name`), both `Dimension` variants, positioned and flow nodes, a
    /// `Row` with `background:`, and a `@safety_critical` node.
    fn round_trip_matrix_screen() -> ScreenDefinition {
        ScreenDefinition {
            id: "RoundTrip".to_string(),
            layout: LayoutDefinition {
                kind: LayoutKind::Vertical,
                spacing: 8,
                padding: 0,
            },
            declared_surface: Some((800, 480)),
            items: vec![
                ScreenItem::Container(ContainerDefinition {
                    id: "topbar".to_string(),
                    kind: ContainerKind::Row { spacing: 4 },
                    height: Dimension::Px(64),
                    background: Some("Theme.Colors.TopbarBackground".to_string()),
                    safety_critical: None,
                    children: vec![ScreenItem::Component(NodeDefinition {
                        id: "topbar-label".to_string(),
                        width: Dimension::Px(340),
                        height: Dimension::Px(48),
                        position: Some((16, 8)),
                        kind: NodeKind::Label {
                            text_key: "STR-A".to_string(),
                            color_token: "Theme.Colors.Title".to_string(),
                        },
                        safety_critical: None,
                        spans: Default::default(),
                    })],
                    spans: Default::default(),
                }),
                ScreenItem::Component(NodeDefinition {
                    id: "critical-button".to_string(),
                    width: Dimension::Fill,
                    height: Dimension::Px(48),
                    position: None,
                    kind: NodeKind::CriticalButton {
                        requirement_id: "REQ-1".to_string(),
                        label_text_key: "STR-B".to_string(),
                        color_token: "Theme.Colors.PrimaryAction".to_string(),
                        on_press: SystemEvent::NoOp,
                    },
                    safety_critical: Some(SafetyCriticalDefinition {
                        cv_checks: vec![CvCheckKind::Bounds, CvCheckKind::ColorHash],
                    }),
                    spans: Default::default(),
                }),
                ScreenItem::Component(NodeDefinition {
                    id: "viewport".to_string(),
                    width: Dimension::Fill,
                    height: Dimension::Px(200),
                    position: None,
                    kind: NodeKind::VulkanViewport {
                        stream_source: "STREAM-1".to_string(),
                    },
                    safety_critical: None,
                    spans: Default::default(),
                }),
                ScreenItem::Component(NodeDefinition {
                    id: "signal-trace".to_string(),
                    width: Dimension::Px(100),
                    height: Dimension::Px(50),
                    position: Some((10, 20)),
                    kind: NodeKind::SignalTrace {
                        stream_source: "STREAM-2".to_string(),
                        color_token: "Theme.Colors.Nominal".to_string(),
                    },
                    safety_critical: None,
                    spans: Default::default(),
                }),
                ScreenItem::Component(NodeDefinition {
                    id: "clock".to_string(),
                    width: Dimension::Px(80),
                    height: Dimension::Px(24),
                    position: Some((10, 90)),
                    kind: NodeKind::Clock {
                        format: ClockFormat::TimeSeconds,
                    },
                    safety_critical: None,
                    spans: Default::default(),
                }),
                ScreenItem::Component(NodeDefinition {
                    id: "numeric-display".to_string(),
                    width: Dimension::Px(200),
                    height: Dimension::Px(60),
                    position: Some((10, 130)),
                    kind: NodeKind::NumericDisplay {
                        requirement_id: "REQ-2".to_string(),
                        template_id: "TPL-1".to_string(),
                        source: "SRC-1".to_string(),
                        color_token: "Theme.Colors.ScoreDigits".to_string(),
                    },
                    safety_critical: None,
                    spans: Default::default(),
                }),
                ScreenItem::Component(NodeDefinition {
                    id: "status-indicator".to_string(),
                    width: Dimension::Px(150),
                    height: Dimension::Px(40),
                    position: Some((10, 200)),
                    kind: NodeKind::StatusIndicator {
                        requirement_id: "REQ-3".to_string(),
                        source: "SRC-2".to_string(),
                        state_text_keys: vec!["STR-C".to_string(), "STR-D".to_string()],
                        color_tokens: vec![
                            "Theme.Colors.Neutral".to_string(),
                            "Theme.Colors.Alert".to_string(),
                        ],
                    },
                    safety_critical: None,
                    spans: Default::default(),
                }),
                ScreenItem::Component(NodeDefinition {
                    id: "logo".to_string(),
                    width: Dimension::Px(64),
                    height: Dimension::Px(64),
                    position: Some((10, 250)),
                    kind: NodeKind::Image {
                        image_id: "IMG-1".to_string(),
                    },
                    safety_critical: None,
                    spans: Default::default(),
                }),
                ScreenItem::Component(NodeDefinition {
                    id: "flow-button".to_string(),
                    width: Dimension::Fill,
                    height: Dimension::Px(56),
                    position: None,
                    kind: NodeKind::Button {
                        label_text_key: "STR-E".to_string(),
                        color_token: "Theme.Colors.PrimaryAction".to_string(),
                        source: "SRC-3".to_string(),
                        requirement_id: Some("REQ-4".to_string()),
                    },
                    safety_critical: None,
                    spans: Default::default(),
                }),
                ScreenItem::Component(NodeDefinition {
                    id: "positioned-button".to_string(),
                    width: Dimension::Px(60),
                    height: Dimension::Px(60),
                    position: Some((10, 320)),
                    kind: NodeKind::Button {
                        label_text_key: "STR-F".to_string(),
                        color_token: "Theme.Colors.PrimaryAction".to_string(),
                        source: "SRC-4".to_string(),
                        requirement_id: None,
                    },
                    safety_critical: None,
                    spans: Default::default(),
                }),
                ScreenItem::Component(NodeDefinition {
                    id: "positioned-text-input".to_string(),
                    width: Dimension::Px(300),
                    height: Dimension::Px(40),
                    position: Some((10, 400)),
                    kind: NodeKind::TextInput {
                        source: "SRC-5".to_string(),
                        max_length: 16,
                        glyph_set_id: ASCII_TEXT_GLYPH_SET_ID.to_string(),
                        color_token: "Theme.Colors.Title".to_string(),
                        requirement_id: Some("REQ-5".to_string()),
                    },
                    safety_critical: None,
                    spans: Default::default(),
                }),
                ScreenItem::Component(NodeDefinition {
                    id: "flow-text-input".to_string(),
                    width: Dimension::Fill,
                    height: Dimension::Px(40),
                    position: None,
                    kind: NodeKind::TextInput {
                        source: "SRC-6".to_string(),
                        max_length: 8,
                        glyph_set_id: ASCII_TEXT_GLYPH_SET_ID.to_string(),
                        color_token: "Theme.Colors.Title".to_string(),
                        requirement_id: None,
                    },
                    safety_critical: None,
                    spans: Default::default(),
                }),
            ],
            spans: Default::default(),
        }
    }

    #[test]
    fn serialize_then_parse_round_trips_every_node_kind() {
        let screen = round_trip_matrix_screen();
        let serialized = serialize_screen(&screen);
        let reparsed = parse_medui_source(&serialized)
            .unwrap_or_else(|diagnostics| panic!("serialized screen should reparse: {diagnostics:?}"));
        assert_eq!(reparsed, screen);
    }

    #[test]
    fn golden_examples_round_trip_and_stay_semantically_identical() {
        let standard_package =
            trustsc::default_standard_text_package().expect("standard package should build");
        let display_packages =
            trustsc::default_display_text_packages().expect("display packages should build");
        let display_refs = display_packages.iter().collect::<Vec<_>>();
        let image_packages =
            trustsc::default_image_packages().expect("image packages should build");

        for (source, width, height) in
            [(HELLO_WORLD_MEDUI, 800, 480), (NEUROSENSE_MEDUI, 1920, 1080)]
        {
            let options = CompileOptions::new(width, height);
            let text_packages = TextPackages::with_displays(&standard_package, &display_refs);
            let image_packages = ImagePackages::new(&image_packages);

            let original_ast =
                parse_medui_source(source).expect("example screen should parse");
            let serialized = serialize_screen(&original_ast);
            let reparsed_ast = parse_medui_source(&serialized)
                .unwrap_or_else(|diagnostics| panic!("serialized example should reparse: {diagnostics:?}"));
            assert_eq!(reparsed_ast, original_ast);

            let original_generated =
                compile_medui_source_to_rust(source, options, text_packages, image_packages)
                    .expect("original example should compile");
            let serialized_generated = compile_medui_source_to_rust(
                &serialized,
                options,
                text_packages,
                image_packages,
            )
            .expect("serialized example should compile");
            assert_eq!(original_generated, serialized_generated);
        }
    }

    /// Forces a compile error if a new `ComponentKind` variant is ever added without adding a
    /// matching `widget_catalog()` entry (the whole point of this being a `match`, not a lookup).
    fn component_kind_name(kind: ComponentKind) -> &'static str {
        match kind {
            ComponentKind::CriticalButton => "CriticalButton",
            ComponentKind::VulkanViewport => "VulkanViewport",
            ComponentKind::SignalTrace => "SignalTrace",
            ComponentKind::Label => "Label",
            ComponentKind::Clock => "Clock",
            ComponentKind::NumericDisplay => "NumericDisplay",
            ComponentKind::StatusIndicator => "StatusIndicator",
            ComponentKind::Image => "Image",
            ComponentKind::Button => "Button",
            ComponentKind::TextInput => "TextInput",
        }
    }

    const ALL_COMPONENT_KINDS: &[ComponentKind] = &[
        ComponentKind::CriticalButton,
        ComponentKind::VulkanViewport,
        ComponentKind::SignalTrace,
        ComponentKind::Label,
        ComponentKind::Clock,
        ComponentKind::NumericDisplay,
        ComponentKind::StatusIndicator,
        ComponentKind::Image,
        ComponentKind::Button,
        ComponentKind::TextInput,
    ];

    #[test]
    fn widget_catalog_has_an_entry_for_every_component_kind() {
        let catalog = widget_catalog();
        for &kind in ALL_COMPONENT_KINDS {
            let name = component_kind_name(kind);
            assert!(
                catalog.iter().any(|schema| schema.kind_name == name),
                "missing widget_catalog() entry for {name}"
            );
        }
    }

    fn sample_property_value(domain: PropDomain) -> String {
        match domain {
            PropDomain::Identifier => "sample-id".to_string(),
            PropDomain::DimensionPx { .. } => "10px".to_string(),
            PropDomain::Position => "0px, 0px".to_string(),
            PropDomain::TextKey => "t(\"STR-HELLO-WORLD\")".to_string(),
            PropDomain::TextKeyList => "[t(\"STR-HELLO-WORLD\")]".to_string(),
            PropDomain::ColorToken => "Theme.Colors.PrimaryAction".to_string(),
            PropDomain::ColorTokenList => "[Theme.Colors.PrimaryAction]".to_string(),
            PropDomain::QuotedSource => "\"SAMPLE_SOURCE\"".to_string(),
            PropDomain::StreamSource => "\"SAMPLE_STREAM\"".to_string(),
            PropDomain::TemplateId => "\"TPL-SAMPLE\"".to_string(),
            PropDomain::ImageRef => "img(\"IMG-SAMPLE\")".to_string(),
            PropDomain::SystemEvent => "NoOp".to_string(),
            PropDomain::ClockFormat => "TimeSeconds".to_string(),
            PropDomain::Charset => "AsciiText".to_string(),
            PropDomain::MaxLength => "8".to_string(),
            PropDomain::RequirementId { .. } => "\"REQ-SAMPLE\"".to_string(),
            PropDomain::NamedValue { members } => members[0].to_string(),
            PropDomain::PositiveInteger => "2".to_string(),
        }
    }

    #[test]
    fn widget_catalog_required_properties_are_accepted_by_the_parser() {
        for schema in widget_catalog() {
            let mut body = String::new();
            for prop in schema.properties.iter().filter(|prop| prop.required) {
                body.push_str(&format!(
                    "        {}: {};\n",
                    prop.key,
                    sample_property_value(prop.domain)
                ));
            }
            let source = format!(
                "Screen Sample {{\n    layout: Vertical {{ spacing: 0px; padding: 0px; }}\n    {} {{\n{body}    }}\n}}\n",
                schema.kind_name
            );
            parse_medui_source(&source).unwrap_or_else(|diagnostics| {
                panic!(
                    "minimal {} generated from its catalog schema should parse: {diagnostics:?}\nsource:\n{source}",
                    schema.kind_name
                )
            });
        }
    }

    #[test]
    fn enumerate_text_keys_reports_known_ids_with_plausible_widths() {
        let package =
            trustsc::default_standard_text_package().expect("standard package should build");
        let entries = enumerate_text_keys(&package);
        let hello_world = entries
            .iter()
            .find(|info| info.string_id == "STR-HELLO-WORLD")
            .expect("STR-HELLO-WORLD should be enumerated");
        assert!(!hello_world.entries.is_empty());
        for locale_entry in &hello_world.entries {
            assert!(
                locale_entry.width_px > 0,
                "locale {} should have a nonzero measured width",
                locale_entry.locale
            );
            assert!(!locale_entry.value.is_empty());
        }
    }

    #[test]
    fn compile_medui_source_to_rust_joins_multiple_diagnostic_messages() {
        // `compile_medui_source_to_rust` is the legacy single-`ValidationError` API; it must
        // never panic or silently drop diagnostics when translating `Vec<Diagnostic>` down to
        // one message, even if a future multi-error parser starts returning more than one.
        let error = compile_medui_source_to_rust(
            "not a screen at all",
            CompileOptions::new(800, 480),
            TextPackages::standard_only(&sample_text_package()),
            ImagePackages::none(),
        )
        .expect_err("garbage input should not compile");
        assert!(!error.to_string().is_empty());
    }

    #[test]
    #[should_panic(expected = "cannot serialize a Panel node")]
    fn serialize_screen_panics_on_externally_constructed_panel_node() {
        let screen = ScreenDefinition {
            id: "Broken".to_string(),
            layout: LayoutDefinition {
                kind: LayoutKind::Vertical,
                spacing: 0,
                padding: 0,
            },
            declared_surface: None,
            items: vec![ScreenItem::Component(NodeDefinition {
                id: "panel".to_string(),
                width: Dimension::Px(10),
                height: Dimension::Px(10),
                position: None,
                kind: NodeKind::Panel {
                    color_token: "Theme.Colors.Neutral".to_string(),
                },
                safety_critical: None,
                spans: Default::default(),
            })],
            spans: Default::default(),
        };
        serialize_screen(&screen);
    }

    #[test]
    #[should_panic(expected = "cannot serialize TextInput")]
    fn serialize_screen_panics_on_a_text_input_with_an_unapproved_glyph_set() {
        let screen = ScreenDefinition {
            id: "Broken".to_string(),
            layout: LayoutDefinition {
                kind: LayoutKind::Vertical,
                spacing: 0,
                padding: 0,
            },
            declared_surface: None,
            items: vec![ScreenItem::Component(NodeDefinition {
                id: "text-input".to_string(),
                width: Dimension::Px(200),
                height: Dimension::Px(40),
                position: None,
                kind: NodeKind::TextInput {
                    source: "SRC".to_string(),
                    max_length: 8,
                    glyph_set_id: "SET-NOT-APPROVED".to_string(),
                    color_token: "Theme.Colors.Title".to_string(),
                    requirement_id: None,
                },
                safety_critical: None,
                spans: Default::default(),
            })],
            spans: Default::default(),
        };
        serialize_screen(&screen);
    }
}
