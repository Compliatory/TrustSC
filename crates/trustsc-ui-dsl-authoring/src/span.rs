//! Source positions carried beside the AST so every diagnostic can name a line and a column.
//!
//! Positions are provenance, not meaning: two screens that differ only in layout of the source
//! text are the same screen, so [`SourceSpans`] compares equal to any other [`SourceSpans`].
//! An AST built by a tool rather than parsed has none, and its diagnostics report no position.

/// A 1-based line and 1-based UTF-8 byte column in the original, untrimmed source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Span {
    pub line: u32,
    pub column: u32,
}

/// Positions of one `key: value;` field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldSpan {
    pub name: String,
    pub key: Span,
    pub value: Span,
    /// One entry per element of a bracketed list value, in source order; empty otherwise.
    pub elements: Vec<Span>,
}

/// Positions of one construct: a screen, a container or a component.
#[derive(Clone, Debug, Default)]
pub struct SourceSpans {
    /// The `Screen`, container or component keyword.
    pub keyword: Option<Span>,
    /// The `@safety_critical` annotation, when the construct carries one.
    pub annotation: Option<Span>,
    /// One entry per `cv_check` member of that annotation, in source order.
    pub cv_checks: Vec<Span>,
    pub fields: Vec<FieldSpan>,
}

impl SourceSpans {
    /// The effective declaration of a field: a repeated field's last value wins.
    pub fn field(&self, name: &str) -> Option<&FieldSpan> {
        self.fields.iter().rev().find(|field| field.name == name)
    }

    pub(crate) fn key(&self, name: &str) -> Option<Span> {
        self.field(name).map(|field| field.key).or(self.keyword)
    }

    pub(crate) fn value(&self, name: &str) -> Option<Span> {
        self.field(name).map(|field| field.value).or(self.keyword)
    }

    pub(crate) fn element(&self, name: &str, index: usize) -> Option<Span> {
        self.field(name)
            .and_then(|field| field.elements.get(index).copied())
            .or_else(|| self.value(name))
    }
}

impl PartialEq for SourceSpans {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for SourceSpans {}
