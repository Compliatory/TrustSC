//! Palette enumeration APIs: everything a GUI (MedUI Studio, ADR-022) needs to populate governed
//! dropdowns — widget shapes, approved text keys with per-locale measured widths, numeric
//! templates, and baked images — instead of accepting free-typed values the compiler would later
//! reject far from the editing surface. Colors need no enumeration API here: a GUI reads
//! `trustsc_ui::THEME_COLORS` directly for token names and RGBA swatches.

use trustsc_image_schema::ImagePackage;
use trustsc_text_schema::TextPackage;

use crate::{ALIGNMENTS, DISTRIBUTIONS, VERTICAL_ALIGNMENTS};

/// The accepted shape of a widget property value. Mirrors the parser's own grammar
/// (`parse_dimension`, `parse_position`, `parse_text_key`, …) so a GUI can render the right
/// control (a color-token dropdown, a `t("key")` picker, a plain text field) without duplicating
/// parsing logic.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PropDomain {
    Identifier,
    DimensionPx { fill_allowed: bool },
    Position,
    TextKey,
    TextKeyList,
    ColorToken,
    ColorTokenList,
    QuotedSource,
    StreamSource,
    TemplateId,
    ImageRef,
    SystemEvent,
    ClockFormat,
    Charset,
    MaxLength,
    RequirementId { optional: bool },
    /// One bare name out of a closed set.
    NamedValue { members: &'static [&'static str] },
    PositiveInteger,
}

impl PropDomain {
    /// The name of the domain in the generated grammar, one of [`crate::FIELD_DOMAINS`].
    pub fn name(self) -> &'static str {
        match self {
            Self::Identifier => "Identifier",
            Self::DimensionPx { fill_allowed: true } => "Size",
            Self::DimensionPx { fill_allowed: false } => "Pixels",
            Self::Position => "Point",
            Self::TextKey => "TextKey",
            Self::TextKeyList => "TextKeyList",
            Self::ColorToken => "ColorToken",
            Self::ColorTokenList => "ColorTokenList",
            Self::QuotedSource
            | Self::StreamSource
            | Self::TemplateId
            | Self::RequirementId { .. } => "String",
            Self::ImageRef => "ImageRef",
            Self::SystemEvent => "SystemEventName",
            Self::ClockFormat => "ClockFormatName",
            Self::Charset => "CharsetName",
            Self::MaxLength => "CharacterCount",
            Self::PositiveInteger => "Number",
            Self::NamedValue { members } if members == DISTRIBUTE_NAMES => "DistributeName",
            Self::NamedValue { members } if members == VALIGN_NAMES => "VerticalAlignName",
            Self::NamedValue { .. } => "AlignName",
        }
    }
}

/// Where a dictionary entry comes from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Contract {
    Pinned,
    LocalExtension,
}

impl Contract {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pinned => "pinned",
            Self::LocalExtension => "local-extension",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PropSchema {
    pub key: &'static str,
    /// One line on what the field says.
    pub summary: &'static str,
    pub required: bool,
    pub domain: PropDomain,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WidgetSchema {
    pub kind_name: &'static str,
    pub description: &'static str,
    /// Whether the pinned MedUI dictionary defines this component (ADR-025).
    pub contract: Contract,
    /// Whether `@safety_critical(cv_check: [...])` may annotate this kind at all. `Image` is
    /// still `true` here — it is `Bounds`-eligible, only `ColorHash` is rejected on it
    /// (`compile_screen`'s Image arm), and this single flag does not model per-check rejection.
    pub safety_critical_eligible: bool,
    pub properties: &'static [PropSchema],
}

/// The spellings of a closed set, in the order of the parser's table.
const fn names<T, const N: usize>(table: &[(&'static str, T)]) -> [&'static str; N] {
    let mut names = [""; N];
    let mut index = 0;
    while index < N {
        names[index] = table[index].0;
        index += 1;
    }
    names
}

pub(crate) const ALIGN_NAMES: [&str; ALIGNMENTS.len()] = names(ALIGNMENTS);
pub(crate) const DISTRIBUTE_NAMES: [&str; DISTRIBUTIONS.len()] = names(DISTRIBUTIONS);
pub(crate) const VALIGN_NAMES: [&str; VERTICAL_ALIGNMENTS.len()] = names(VERTICAL_ALIGNMENTS);

const ID_PROP: PropSchema = PropSchema {
    key: "id",
    summary: "The node id, unique in the compiled screen.",
    required: true,
    domain: PropDomain::Identifier,
};
const WIDTH_PROP: PropSchema = PropSchema {
    key: "width",
    summary: "The width of the box.",
    required: true,
    domain: PropDomain::DimensionPx { fill_allowed: true },
};
const HEIGHT_PROP: PropSchema = PropSchema {
    key: "height",
    summary: "The height of the box.",
    required: true,
    domain: PropDomain::DimensionPx { fill_allowed: true },
};
const POSITION_PROP: PropSchema = PropSchema {
    key: "position",
    summary: "Absolute screen coordinates; takes the node out of flow.",
    required: false,
    domain: PropDomain::Position,
};

const SPACING_PROP: PropSchema = PropSchema {
    key: "spacing",
    summary: "The gap between neighbouring children.",
    required: false,
    domain: PropDomain::DimensionPx { fill_allowed: false },
};
const BACKGROUND_PROP: PropSchema = PropSchema {
    key: "background",
    summary: "The token of a panel drawn under the children.",
    required: false,
    domain: PropDomain::ColorToken,
};
const CONTAINER_REQUIREMENT_PROP: PropSchema = PropSchema {
    key: "requirement",
    summary: "The requirement the node traces to.",
    required: false,
    domain: PropDomain::RequirementId { optional: true },
};
const ALIGN_PROP: PropSchema = PropSchema {
    key: "align",
    summary: "Horizontal placement of the content in the space offered.",
    required: false,
    domain: PropDomain::NamedValue { members: &ALIGN_NAMES },
};

static ROW_PROPS: &[PropSchema] = &[ID_PROP, HEIGHT_PROP, SPACING_PROP, BACKGROUND_PROP];

static COLUMN_PROPS: &[PropSchema] = &[
    ID_PROP,
    WIDTH_PROP,
    HEIGHT_PROP,
    SPACING_PROP,
    BACKGROUND_PROP,
    ALIGN_PROP,
    PropSchema {
        key: "distribute",
        summary: "Placement of the free vertical space.",
        required: false,
        domain: PropDomain::NamedValue { members: &DISTRIBUTE_NAMES },
    },
    CONTAINER_REQUIREMENT_PROP,
];

static GRID_PROPS: &[PropSchema] = &[
    ID_PROP,
    WIDTH_PROP,
    HEIGHT_PROP,
    PropSchema { key: "columns", summary: "The number of equal columns.", required: true, domain: PropDomain::PositiveInteger },
    SPACING_PROP,
    BACKGROUND_PROP,
    ALIGN_PROP,
    CONTAINER_REQUIREMENT_PROP,
];

static OVERLAY_PROPS: &[PropSchema] = &[
    ID_PROP,
    WIDTH_PROP,
    HEIGHT_PROP,
    BACKGROUND_PROP,
    ALIGN_PROP,
    PropSchema {
        key: "valign",
        summary: "Vertical placement of the children.",
        required: false,
        domain: PropDomain::NamedValue { members: &VALIGN_NAMES },
    },
    CONTAINER_REQUIREMENT_PROP,
];

const ROW_SCHEMA: WidgetSchema = WidgetSchema {
    kind_name: "Row",
    description: "A horizontal container resolved at compile time.",
    contract: Contract::Pinned,
    safety_critical_eligible: false,
    properties: ROW_PROPS,
};
const COLUMN_SCHEMA: WidgetSchema = WidgetSchema {
    kind_name: "Column",
    description: "A vertical container resolved at compile time (local extension, ADR-029).",
    contract: Contract::LocalExtension,
    safety_critical_eligible: true,
    properties: COLUMN_PROPS,
};
const GRID_SCHEMA: WidgetSchema = WidgetSchema {
    kind_name: "Grid",
    description: "A container of equal cells filled row by row (local extension, ADR-029).",
    contract: Contract::LocalExtension,
    safety_critical_eligible: true,
    properties: GRID_PROPS,
};
const OVERLAY_SCHEMA: WidgetSchema = WidgetSchema {
    kind_name: "Overlay",
    description: "A container whose children are painted over one another (local extension, ADR-029).",
    contract: Contract::LocalExtension,
    safety_critical_eligible: true,
    properties: OVERLAY_PROPS,
};

static CONTAINER_SCHEMAS: &[WidgetSchema] =
    &[ROW_SCHEMA, COLUMN_SCHEMA, GRID_SCHEMA, OVERLAY_SCHEMA];

/// The `Row` container's fields. It is the one container [`widget_catalog`] does not list.
pub fn row_schema() -> &'static WidgetSchema {
    &CONTAINER_SCHEMAS[0]
}

/// The fields of every container, `Row` first.
pub(crate) fn container_schemas() -> &'static [WidgetSchema] {
    CONTAINER_SCHEMAS
}

static CRITICAL_BUTTON_PROPS: &[PropSchema] = &[
    ID_PROP,
    WIDTH_PROP,
    HEIGHT_PROP,
    POSITION_PROP,
    PropSchema { key: "requirement", summary: "The requirement the node traces to.", required: true, domain: PropDomain::RequirementId { optional: false } },
    PropSchema { key: "label", summary: "The approved text of the caption.", required: true, domain: PropDomain::TextKey },
    PropSchema { key: "color", summary: "The theme token the component is drawn with.", required: true, domain: PropDomain::ColorToken },
    PropSchema { key: "on_press", summary: "The system event a press raises.", required: true, domain: PropDomain::SystemEvent },
];

static VULKAN_VIEWPORT_PROPS: &[PropSchema] = &[
    ID_PROP,
    WIDTH_PROP,
    HEIGHT_PROP,
    POSITION_PROP,
    PropSchema { key: "stream_source", summary: "The name of the realtime stream shown.", required: true, domain: PropDomain::StreamSource },
];

static SIGNAL_TRACE_PROPS: &[PropSchema] = &[
    ID_PROP,
    WIDTH_PROP,
    HEIGHT_PROP,
    POSITION_PROP,
    PropSchema { key: "stream_source", summary: "The name of the realtime stream shown.", required: true, domain: PropDomain::StreamSource },
    PropSchema { key: "color", summary: "The theme token the component is drawn with.", required: true, domain: PropDomain::ColorToken },
];

static LABEL_PROPS: &[PropSchema] = &[
    ID_PROP,
    WIDTH_PROP,
    HEIGHT_PROP,
    POSITION_PROP,
    PropSchema { key: "text", summary: "The approved text shown.", required: true, domain: PropDomain::TextKey },
    PropSchema { key: "color", summary: "The theme token the component is drawn with.", required: true, domain: PropDomain::ColorToken },
];

static CLOCK_PROPS: &[PropSchema] = &[
    ID_PROP,
    WIDTH_PROP,
    HEIGHT_PROP,
    POSITION_PROP,
    PropSchema { key: "format", summary: "The wall-clock format.", required: true, domain: PropDomain::ClockFormat },
];

static NUMERIC_DISPLAY_PROPS: &[PropSchema] = &[
    ID_PROP,
    WIDTH_PROP,
    HEIGHT_PROP,
    POSITION_PROP,
    PropSchema { key: "requirement", summary: "The requirement the node traces to.", required: true, domain: PropDomain::RequirementId { optional: false } },
    PropSchema { key: "template", summary: "The id of an approved numeric template.", required: true, domain: PropDomain::TemplateId },
    PropSchema { key: "source", summary: "The name of the data or event source.", required: true, domain: PropDomain::QuotedSource },
    PropSchema { key: "color", summary: "The theme token the component is drawn with.", required: true, domain: PropDomain::ColorToken },
];

static STATUS_INDICATOR_PROPS: &[PropSchema] = &[
    ID_PROP,
    WIDTH_PROP,
    HEIGHT_PROP,
    POSITION_PROP,
    PropSchema { key: "requirement", summary: "The requirement the node traces to.", required: true, domain: PropDomain::RequirementId { optional: false } },
    PropSchema { key: "source", summary: "The name of the data or event source.", required: true, domain: PropDomain::QuotedSource },
    PropSchema { key: "states", summary: "The approved text of each state, selected by index.", required: true, domain: PropDomain::TextKeyList },
    PropSchema { key: "colors", summary: "One theme token per state.", required: false, domain: PropDomain::ColorTokenList },
];

static IMAGE_PROPS: &[PropSchema] = &[
    ID_PROP,
    WIDTH_PROP,
    HEIGHT_PROP,
    POSITION_PROP,
    PropSchema { key: "source", summary: "The approved image shown.", required: true, domain: PropDomain::ImageRef },
];

static BUTTON_PROPS: &[PropSchema] = &[
    ID_PROP,
    WIDTH_PROP,
    HEIGHT_PROP,
    POSITION_PROP,
    PropSchema { key: "requirement", summary: "The requirement the node traces to.", required: false, domain: PropDomain::RequirementId { optional: true } },
    PropSchema { key: "label", summary: "The approved text of the caption.", required: true, domain: PropDomain::TextKey },
    PropSchema { key: "color", summary: "The theme token the component is drawn with.", required: true, domain: PropDomain::ColorToken },
    PropSchema { key: "source", summary: "The name of the data or event source.", required: true, domain: PropDomain::QuotedSource },
];

static TEXT_INPUT_PROPS: &[PropSchema] = &[
    ID_PROP,
    WIDTH_PROP,
    HEIGHT_PROP,
    POSITION_PROP,
    PropSchema { key: "requirement", summary: "The requirement the node traces to.", required: false, domain: PropDomain::RequirementId { optional: true } },
    PropSchema { key: "source", summary: "The name of the data or event source.", required: true, domain: PropDomain::QuotedSource },
    PropSchema { key: "max_length", summary: "The longest entry, in characters.", required: true, domain: PropDomain::MaxLength },
    PropSchema { key: "charset", summary: "The approved characters an entry may hold.", required: false, domain: PropDomain::Charset },
    PropSchema { key: "color", summary: "The theme token the component is drawn with.", required: true, domain: PropDomain::ColorToken },
];

static WIDGET_CATALOG: &[WidgetSchema] = &[
    WidgetSchema {
        kind_name: "CriticalButton",
        description: "A framework-governed button raising a predefined SystemEvent (ADR-015).",
        contract: Contract::Pinned,
        safety_critical_eligible: true,
        properties: CRITICAL_BUTTON_PROPS,
    },
    WidgetSchema {
        kind_name: "VulkanViewport",
        description: "A reserved region for direct 3D/spectral imaging output.",
        contract: Contract::Pinned,
        safety_critical_eligible: true,
        properties: VULKAN_VIEWPORT_PROPS,
    },
    WidgetSchema {
        kind_name: "SignalTrace",
        description: "A scrolling 2D amplitude trace for a single-channel physiological signal (ADR-018).",
        contract: Contract::Pinned,
        safety_critical_eligible: true,
        properties: SIGNAL_TRACE_PROPS,
    },
    WidgetSchema {
        kind_name: "Label",
        description: "Static approved text with no interaction and no requirement.",
        contract: Contract::Pinned,
        safety_critical_eligible: true,
        properties: LABEL_PROPS,
    },
    WidgetSchema {
        kind_name: "Clock",
        description: "Wall-clock date/time fed by the platform adapter.",
        contract: Contract::Pinned,
        safety_critical_eligible: true,
        properties: CLOCK_PROPS,
    },
    WidgetSchema {
        kind_name: "NumericDisplay",
        description: "A live numeric value bound to an approved NumericTemplate and a realtime data source.",
        contract: Contract::Pinned,
        safety_critical_eligible: true,
        properties: NUMERIC_DISPLAY_PROPS,
    },
    WidgetSchema {
        kind_name: "StatusIndicator",
        description: "An enumerated device-state display selected by index at runtime.",
        contract: Contract::Pinned,
        safety_critical_eligible: true,
        properties: STATUS_INDICATOR_PROPS,
    },
    WidgetSchema {
        kind_name: "Image",
        description: "A governed raster image rendered at its baked intrinsic size only (ADR-014).",
        contract: Contract::Pinned,
        safety_critical_eligible: true,
        properties: IMAGE_PROPS,
    },
    WidgetSchema {
        kind_name: "Button",
        description: "An application-semantic interactive button delivering a ButtonPressed{source} event (ADR-015).",
        contract: Contract::Pinned,
        safety_critical_eligible: true,
        properties: BUTTON_PROPS,
    },
    WidgetSchema {
        kind_name: "TextInput",
        description: "An operator-editable, controlled-component text field over a baked approved charset (ADR-015).",
        contract: Contract::Pinned,
        safety_critical_eligible: true,
        properties: TEXT_INPUT_PROPS,
    },
    COLUMN_SCHEMA,
    GRID_SCHEMA,
    OVERLAY_SCHEMA,
];

/// The governed widget catalog: one entry per `.medui` component kind except `Row`
/// ([`row_schema`]): the leaf components in the order `docs/dsl/component-dictionary.md`
/// documents them, then the `Column`, `Grid` and `Overlay` containers. The parser decides which
/// fields exist from these tables.
pub fn widget_catalog() -> &'static [WidgetSchema] {
    WIDGET_CATALOG
}

/// One approved text key's value and measured pixel bounds in every locale it is approved for —
/// lets a GUI show a per-locale text-budget overrun before ever invoking the compiler.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocaleEntry {
    pub locale: String,
    pub value: String,
    pub width_px: u32,
    pub height_px: u32,
    /// Lines the baked run occupies, at least 1.
    pub lines: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextKeyInfo {
    pub string_id: String,
    pub entries: Vec<LocaleEntry>,
}

/// Enumerates every approved string id in `package`, each with its resolved value and measured
/// ink bounds in every locale the package declares a compiled run for.
pub fn enumerate_text_keys(package: &TextPackage) -> Vec<TextKeyInfo> {
    let mut string_ids: Vec<&str> = package
        .approved_strings
        .iter()
        .map(|approved| approved.id.as_str())
        .collect();
    string_ids.sort_unstable();
    string_ids.dedup();

    string_ids
        .into_iter()
        .map(|string_id| {
            let mut entries = Vec::new();
            for locale in package.locales() {
                let Some(approved) = package.find_approved_string(string_id, &locale) else {
                    continue;
                };
                let Some(run) = package.find_run_for_string(string_id, &locale) else {
                    continue;
                };
                let Ok(measure) = package.measure_run(run) else {
                    continue;
                };
                entries.push(LocaleEntry {
                    locale,
                    value: approved.value.clone(),
                    width_px: measure.width,
                    height_px: measure.height,
                    lines: measure.lines,
                });
            }
            TextKeyInfo {
                string_id: string_id.to_string(),
                entries,
            }
        })
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NumericTemplateInfo {
    pub id: String,
    pub locale: String,
    pub max_chars: u8,
    pub glyph_set_id: String,
}

/// Enumerates every `NumericTemplate` a `NumericDisplay` widget's `template:` property may
/// reference, so a GUI can offer a closed dropdown instead of a free-typed template id.
pub fn enumerate_numeric_templates(package: &TextPackage) -> Vec<NumericTemplateInfo> {
    package
        .numeric_templates
        .iter()
        .map(|template| NumericTemplateInfo {
            id: template.id.clone(),
            locale: template.locale.clone(),
            max_chars: template.max_chars,
            glyph_set_id: template.glyph_set_id.clone(),
        })
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImageInfo {
    pub id: String,
    pub width: u32,
    pub height: u32,
}

/// Enumerates every baked image an `Image` widget's `source: img("...")` property may reference.
/// Intrinsic size is load-bearing: the compiler requires a declared `Image` node's `width`/
/// `height` to equal it exactly (`crates/trustsc-ui/src/lib.rs`), so the palette must pre-size
/// image drops rather than let a GUI guess dimensions.
pub fn enumerate_images(images: &[ImagePackage]) -> Vec<ImageInfo> {
    images
        .iter()
        .map(|package| ImageInfo {
            id: package.id.clone(),
            width: package.width,
            height: package.height,
        })
        .collect()
}
