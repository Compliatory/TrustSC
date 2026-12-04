//! The semantics phase: every name a screen uses must resolve against what the product baked.

use std::collections::BTreeSet;

use crate::{
    Diagnostic, NodeDefinition, NodeKind, ScreenDefinition, ScreenItem, SourceSpans, Span, code,
    diagnostic::coded_at, local_code, sort_diagnostics,
};

/// The keys one approved locale provides.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SemanticTextPackage {
    pub locale: String,
    pub keys: BTreeSet<String>,
}

/// Exactly what a shared contract case can supply to [`analyze`]; nothing else is consulted.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SemanticInputs {
    /// Approved colour tokens, spelled `Theme.Colors.<Token>`.
    pub theme_tokens: Vec<String>,
    /// One entry per approved locale.
    pub text_packages: Vec<SemanticTextPackage>,
    /// Numeric template ids, once per package that defines them.
    pub templates: Vec<String>,
    pub image_ids: Vec<String>,
}

/// Reports every unresolved token, text key, template and image, ordered by position. Named values
/// from closed sets (`on_press`, `format`) cannot be represented in a [`ScreenDefinition`] unless
/// they are members, so the parser reports those.
pub fn analyze(screen: &ScreenDefinition, inputs: &SemanticInputs) -> Vec<Diagnostic> {
    let mut analysis = Analysis {
        inputs,
        errors: Vec::new(),
    };
    screen.items.iter().for_each(|item| analysis.item(item));
    sort_diagnostics(analysis.errors)
}

struct Analysis<'a> {
    inputs: &'a SemanticInputs,
    errors: Vec<Diagnostic>,
}

impl Analysis<'_> {
    fn report(&mut self, span: Option<Span>, code: &'static str, message: String) {
        self.errors
            .push(Diagnostic::from_validation_error(&coded_at(span, code, message)));
    }

    fn color(&mut self, node_id: &str, token: &str, span: Option<Span>) {
        if !self.inputs.theme_tokens.iter().any(|known| known == token) {
            let approved = self.inputs.theme_tokens.join(", ");
            self.report(span, code::UNKNOWN_COLOR_TOKEN, format!(
                "component {node_id} references unknown theme color token `{token}`; approved tokens are: {approved}"
            ));
        }
    }

    fn text(&mut self, node_id: &str, key: &str, span: Option<Span>) {
        let packages = &self.inputs.text_packages;
        if !packages.iter().any(|package| package.keys.contains(key)) {
            self.report(span, code::UNKNOWN_TEXT_KEY, format!(
                "text key {key} for component {node_id} does not exist in the approved text package"
            ));
        } else if let Some(missing) = packages.iter().find(|package| !package.keys.contains(key)) {
            let locale = missing.locale.clone();
            self.report(span, code::TEXT_KEY_MISSING_LOCALE, format!(
                "text key {key} for component {node_id} has no approved string for locale {locale}"
            ));
        }
    }

    fn item(&mut self, item: &ScreenItem) {
        match item {
            ScreenItem::Component(node) => self.node(node),
            ScreenItem::Container(container) => {
                if let Some(token) = &container.background {
                    self.color(
                        &format!("{}-background", container.id),
                        token,
                        container.spans.value("background"),
                    );
                }
                container.children.iter().for_each(|child| self.item(child));
            }
        }
    }

    fn node(&mut self, node: &NodeDefinition) {
        let id = &node.id;
        let spans: &SourceSpans = &node.spans;
        match &node.kind {
            NodeKind::CriticalButton {
                label_text_key,
                color_token,
                ..
            }
            | NodeKind::Button {
                label_text_key,
                color_token,
                ..
            } => {
                self.text(id, label_text_key, spans.value("label"));
                self.color(id, color_token, spans.value("color"));
            }
            NodeKind::Label {
                text_key,
                color_token,
            } => {
                self.text(id, text_key, spans.value("text"));
                self.color(id, color_token, spans.value("color"));
            }
            NodeKind::StatusIndicator {
                state_text_keys,
                color_tokens,
                ..
            } => {
                for (index, key) in state_text_keys.iter().enumerate() {
                    self.text(id, key, spans.element("states", index));
                }
                for (index, token) in color_tokens.iter().enumerate() {
                    self.color(id, token, spans.element("colors", index));
                }
            }
            NodeKind::NumericDisplay {
                template_id,
                color_token,
                ..
            } => {
                let matches = self
                    .inputs
                    .templates
                    .iter()
                    .filter(|known| *known == template_id)
                    .count();
                if matches == 0 {
                    self.report(spans.value("template"), code::UNKNOWN_RESOURCE_ID, format!(
                        "NumericDisplay {id} references unknown template {template_id}"
                    ));
                } else if matches > 1 {
                    self.report(spans.value("template"), local_code::AMBIGUOUS_TEMPLATE, format!(
                        "NumericDisplay {id} template {template_id} is ambiguous across display packages"
                    ));
                }
                self.color(id, color_token, spans.value("color"));
            }
            NodeKind::Image { image_id } => {
                if !self.inputs.image_ids.iter().any(|known| known == image_id) {
                    self.report(spans.value("source"), code::UNKNOWN_RESOURCE_ID, format!(
                        "Image {id} references unknown image package {image_id}"
                    ));
                }
            }
            NodeKind::SignalTrace { color_token, .. }
            | NodeKind::TextInput { color_token, .. }
            | NodeKind::Panel { color_token } => self.color(id, color_token, spans.value("color")),
            NodeKind::Clock { .. } | NodeKind::VulkanViewport { .. } => {}
        }
    }
}
