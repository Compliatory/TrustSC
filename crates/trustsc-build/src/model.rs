//! Build-script helper embedding a committed ML model package
//! (`generated/models/<id>/package.json`, ADR-017) as generated Rust source — the "weights are
//! data" mechanism: swapping which `package.json` a `ModelPackage::new(..).compile()` call
//! points at (Hugging Face demonstrator vs. a manufacturer's own clinically-qualified
//! production weights) changes no application code, the same doctrine `MeduiScreen`
//! applies to `.medui` files and the facade's own `build.rs` applies to the standard text/image
//! packages. The application does state which package it approves (`trustsc::ModelApproval`),
//! in its own source; this build step deliberately does not generate that value from the file it
//! embeds.
//!
//! ```no_run
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     trustsc_build::ModelPackage::new("../../generated/models/eeg-demo/package.json").compile()
//! }
//! ```
//!
//! Pair this with `trustsc::include_model!()` in the crate's `src/` to bring the generated
//! `medui_model` module into scope, exposing `medui_model::model() -> trustsc::ModelPackage`.

use std::fmt::Write as _;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use crate::DynError;

/// Builder for compiling one committed model `package.json` into the generated Rust module
/// consumed by `trustsc::include_model!()`.
pub struct ModelPackage {
    package_json: PathBuf,
}

impl ModelPackage {
    /// `package_json` is resolved relative to `CARGO_MANIFEST_DIR` of the calling build script.
    pub fn new(package_json: impl AsRef<Path>) -> Self {
        Self {
            package_json: package_json.as_ref().to_path_buf(),
        }
    }

    /// Parses and re-emits the committed model package as `$OUT_DIR/trustsc_ml_model.rs`, and
    /// emits `cargo:rerun-if-changed` for the source file. Does not re-validate or re-bake —
    /// that already happened when `tools/trustsc-ml-baker` produced (and CI verified) the
    /// committed `package.json`; this step only transcribes it into static Rust data.
    pub fn compile(self) -> Result<(), DynError> {
        self.write("trustsc_ml_model.rs", render_model_package)
    }

    /// Writes `$OUT_DIR/trustsc_ml_model_static.rs`, declaring
    /// `pub static MODEL: trustsc_ml_static::StaticModelPackage` with its weights and golden
    /// vectors as static arrays, for a target with no allocator (ADR-017, ADR-024). The including
    /// crate depends on `trustsc-ml-static` and brings the file in with
    /// `include!(concat!(env!("OUT_DIR"), "/trustsc_ml_model_static.rs"));`.
    pub fn emit_static(self) -> Result<(), DynError> {
        self.write("trustsc_ml_model_static.rs", render_static_model_package)
    }

    fn write(
        &self,
        file_name: &str,
        render: fn(&ModelPackageDocument) -> String,
    ) -> Result<(), DynError> {
        let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
        let package_path = manifest_dir.join(&self.package_json);
        let out_dir = PathBuf::from(env::var("OUT_DIR")?);
        let generated_path = out_dir.join(file_name);

        println!("cargo:rerun-if-changed={}", package_path.display());

        let document_text = fs::read_to_string(&package_path).map_err(|error| {
            format!(
                "failed to read model package {}: {error}",
                package_path.display()
            )
        })?;
        let document = parse(&document_text, &package_path.display().to_string())?;
        let rendered = render(&document);

        fs::create_dir_all(&out_dir)?;
        fs::write(&generated_path, rendered).map_err(|error| {
            format!(
                "failed to write generated model module {}: {error}",
                generated_path.display()
            )
        })?;

        Ok(())
    }
}

/// Parses a model package document, or
/// rejects a non-`F32` dtype (ADR-017 §5). `source_label` is only used for error messages, so
/// this half of the pipeline is fully testable without touching the filesystem or environment.
fn parse(document_text: &str, source_label: &str) -> Result<ModelPackageDocument, DynError> {
    let document: ModelPackageDocument = serde_json::from_str(document_text)
        .map_err(|error| format!("failed to parse model package {source_label}: {error}"))?;
    if document.dtype != "F32" {
        return Err(format!(
            "model package {source_label} declares dtype {:?}; only F32 is supported in v1 (ADR-017 \u{a7}5)",
            document.dtype
        )
        .into());
    }
    Ok(document)
}

/// What the tests exercise: both halves of [`ModelPackage::compile`] without the filesystem.
#[cfg(test)]
fn parse_and_render(document_text: &str, source_label: &str) -> Result<String, DynError> {
    Ok(render_model_package(&parse(document_text, source_label)?))
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelPackageDocument {
    model_id: String,
    dtype: String,
    input_spec: InputSpecDocument,
    output_spec: OutputSpecDocument,
    layers: Vec<LayerDocument>,
    tensors: Vec<TensorDocument>,
    golden_vectors: Vec<GoldenVectorDocument>,
    evidence: EvidenceDocument,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InputSpecDocument {
    length: u16,
    channels: u16,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OutputSpecDocument {
    classes: u16,
    labels: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum LayerDocument {
    Conv1d {
        weights_id: String,
        bias_id: String,
        in_channels: u16,
        out_channels: u16,
        kernel: u16,
        stride: u16,
        padding: u16,
    },
    MaxPool1d {
        window: u16,
        stride: u16,
    },
    AvgPool1d {
        window: u16,
        stride: u16,
    },
    Flatten,
    Dense {
        weights_id: String,
        bias_id: String,
        in_features: u32,
        out_features: u32,
    },
    Relu,
    Sigmoid,
    Softmax,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TensorDocument {
    id: String,
    shape: Vec<u32>,
    data: Vec<f32>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GoldenVectorDocument {
    input: Vec<f32>,
    expected: Vec<f32>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EvidenceDocument {
    package_sha256: String,
    toolchain_id: String,
    build_recipe_sha256: String,
    weights_source_sha256: String,
}

fn render_model_package(document: &ModelPackageDocument) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "pub fn model() -> ::trustsc::ModelPackage {{");
    let _ = writeln!(out, "    ::trustsc::ModelPackage {{");
    let _ = writeln!(out, "        model_id: {},", rust_string(&document.model_id));
    let _ = writeln!(out, "        dtype: ::trustsc::MlDtype::F32,");
    let _ = writeln!(
        out,
        "        input_spec: ::trustsc::MlInputSpec {{ length: {}, channels: {} }},",
        document.input_spec.length, document.input_spec.channels
    );
    let _ = writeln!(
        out,
        "        output_spec: ::trustsc::MlOutputSpec {{ classes: {}, labels: vec![{}] }},",
        document.output_spec.classes,
        render_string_vec(&document.output_spec.labels),
    );
    let _ = writeln!(out, "        layers: vec![");
    for layer in &document.layers {
        let _ = writeln!(out, "            {},", render_layer(layer));
    }
    let _ = writeln!(out, "        ],");
    let _ = writeln!(out, "        tensors: vec![");
    for tensor in &document.tensors {
        let _ = writeln!(
            out,
            "            ::trustsc::MlTensor {{ id: {}, shape: vec![{}], data: vec![{}] }},",
            rust_string(&tensor.id),
            render_u32_vec(&tensor.shape),
            render_f32_vec(&tensor.data),
        );
    }
    let _ = writeln!(out, "        ],");
    let _ = writeln!(out, "        golden_vectors: vec![");
    for golden in &document.golden_vectors {
        let _ = writeln!(
            out,
            "            ::trustsc::MlGoldenVector {{ input: vec![{}], expected: vec![{}] }},",
            render_f32_vec(&golden.input),
            render_f32_vec(&golden.expected),
        );
    }
    let _ = writeln!(out, "        ],");
    let _ = writeln!(
        out,
        "        evidence: ::trustsc::MlDeterminismEvidence {{ package_sha256: {}, toolchain_id: {}, build_recipe_sha256: {}, weights_source_sha256: {} }},",
        rust_string(&document.evidence.package_sha256),
        rust_string(&document.evidence.toolchain_id),
        rust_string(&document.evidence.build_recipe_sha256),
        rust_string(&document.evidence.weights_source_sha256),
    );
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out, "}}");
    out
}

fn render_layer(layer: &LayerDocument) -> String {
    match layer {
        LayerDocument::Conv1d {
            weights_id,
            bias_id,
            in_channels,
            out_channels,
            kernel,
            stride,
            padding,
        } => format!(
            "::trustsc::MlLayer::Conv1D {{ weights_id: {}, bias_id: {}, in_channels: {in_channels}, out_channels: {out_channels}, kernel: {kernel}, stride: {stride}, padding: {padding} }}",
            rust_string(weights_id),
            rust_string(bias_id),
        ),
        LayerDocument::MaxPool1d { window, stride } => {
            format!("::trustsc::MlLayer::MaxPool1D {{ window: {window}, stride: {stride} }}")
        }
        LayerDocument::AvgPool1d { window, stride } => {
            format!("::trustsc::MlLayer::AvgPool1D {{ window: {window}, stride: {stride} }}")
        }
        LayerDocument::Flatten => "::trustsc::MlLayer::Flatten".to_string(),
        LayerDocument::Dense {
            weights_id,
            bias_id,
            in_features,
            out_features,
        } => format!(
            "::trustsc::MlLayer::Dense {{ weights_id: {}, bias_id: {}, in_features: {in_features}, out_features: {out_features} }}",
            rust_string(weights_id),
            rust_string(bias_id),
        ),
        LayerDocument::Relu => "::trustsc::MlLayer::Relu".to_string(),
        LayerDocument::Sigmoid => "::trustsc::MlLayer::Sigmoid".to_string(),
        LayerDocument::Softmax => "::trustsc::MlLayer::Softmax".to_string(),
    }
}

fn render_static_model_package(document: &ModelPackageDocument) -> String {
    const PATH: &str = "::trustsc_ml_static";
    let mut out = String::new();
    for (index, tensor) in document.tensors.iter().enumerate() {
        write_f32_array(&mut out, &format!("MODEL_TENSOR_{index}"), &tensor.data);
    }
    for (index, golden) in document.golden_vectors.iter().enumerate() {
        write_f32_array(&mut out, &format!("MODEL_GOLDEN_INPUT_{index}"), &golden.input);
        write_f32_array(
            &mut out,
            &format!("MODEL_GOLDEN_EXPECTED_{index}"),
            &golden.expected,
        );
    }

    let _ = writeln!(
        out,
        "pub static MODEL: {PATH}::StaticModelPackage<'static> = {PATH}::StaticModelPackage {{"
    );
    let _ = writeln!(out, "    model_id: {:?},", document.model_id);
    let _ = writeln!(out, "    dtype: {PATH}::Dtype::F32,");
    let _ = writeln!(out, "    input_length: {},", document.input_spec.length);
    let _ = writeln!(out, "    input_channels: {},", document.input_spec.channels);
    let _ = writeln!(out, "    classes: {},", document.output_spec.classes);
    let _ = writeln!(out, "    labels: &{:?},", document.output_spec.labels);
    let _ = writeln!(out, "    layers: &[");
    for layer in &document.layers {
        let _ = writeln!(out, "        {},", render_static_layer(layer));
    }
    let _ = writeln!(out, "    ],\n    tensors: &[");
    for (index, tensor) in document.tensors.iter().enumerate() {
        let _ = writeln!(
            out,
            "        {PATH}::StaticTensor {{ id: {:?}, shape: &{:?}, data: &MODEL_TENSOR_{index} }},",
            tensor.id, tensor.shape
        );
    }
    let _ = writeln!(out, "    ],\n    golden_vectors: &[");
    for index in 0..document.golden_vectors.len() {
        let _ = writeln!(
            out,
            "        {PATH}::StaticGoldenVector {{ input: &MODEL_GOLDEN_INPUT_{index}, expected: &MODEL_GOLDEN_EXPECTED_{index} }},"
        );
    }
    let evidence = &document.evidence;
    let _ = writeln!(
        out,
        "    ],\n    evidence: {PATH}::StaticDeterminismEvidence {{ package_sha256: {:?}, toolchain_id: {:?}, build_recipe_sha256: {:?}, weights_source_sha256: {:?} }},\n}};",
        evidence.package_sha256,
        evidence.toolchain_id,
        evidence.build_recipe_sha256,
        evidence.weights_source_sha256,
    );
    out
}

fn write_f32_array(out: &mut String, name: &str, values: &[f32]) {
    let _ = writeln!(
        out,
        "static {name}: [f32; {}] = [{}];",
        values.len(),
        render_f32_vec(values)
    );
}

fn render_static_layer(layer: &LayerDocument) -> String {
    const PATH: &str = "::trustsc_ml_static::StaticLayer";
    match layer {
        LayerDocument::Conv1d {
            weights_id,
            bias_id,
            in_channels,
            out_channels,
            kernel,
            stride,
            padding,
        } => format!(
            "{PATH}::Conv1D {{ weights_id: {weights_id:?}, bias_id: {bias_id:?}, in_channels: {in_channels}, out_channels: {out_channels}, kernel: {kernel}, stride: {stride}, padding: {padding} }}"
        ),
        LayerDocument::MaxPool1d { window, stride } => {
            format!("{PATH}::MaxPool1D {{ window: {window}, stride: {stride} }}")
        }
        LayerDocument::AvgPool1d { window, stride } => {
            format!("{PATH}::AvgPool1D {{ window: {window}, stride: {stride} }}")
        }
        LayerDocument::Flatten => format!("{PATH}::Flatten"),
        LayerDocument::Dense {
            weights_id,
            bias_id,
            in_features,
            out_features,
        } => format!(
            "{PATH}::Dense {{ weights_id: {weights_id:?}, bias_id: {bias_id:?}, in_features: {in_features}, out_features: {out_features} }}"
        ),
        LayerDocument::Relu => format!("{PATH}::Relu"),
        LayerDocument::Sigmoid => format!("{PATH}::Sigmoid"),
        LayerDocument::Softmax => format!("{PATH}::Softmax"),
    }
}

fn render_string_vec(values: &[String]) -> String {
    values
        .iter()
        .map(|value| format!("{value:?}.to_string()"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn render_u32_vec(values: &[u32]) -> String {
    values
        .iter()
        .map(|value| format!("{value}u32"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Renders each value as `f32::from_bits(<u32>)` rather than a literal float token: `{:?}`
/// formatting produces `inf`/`NaN`, which aren't valid Rust float literals, and even for finite
/// values a decimal round-trip isn't guaranteed to reproduce the exact bit pattern (a NaN's
/// payload bits in particular). Bit-exact encoding is what the "byte-exact evidence -> generated
/// Rust" goal (ADR-017) actually requires.
fn render_f32_vec(values: &[f32]) -> String {
    values
        .iter()
        .map(|value| format!("f32::from_bits({}u32)", value.to_bits()))
        .collect::<Vec<_>>()
        .join(", ")
}

fn rust_string(value: &str) -> String {
    format!("{value:?}.to_string()")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parses and renders the real committed evidence (`generated/models/eeg-demo/package.json`,
    /// baked and CI-verified by `tools/trustsc-ml-baker`) exactly as `compile()` does, proving the
    /// parse-then-render half of the pipeline works end-to-end against the artifact this
    /// repository actually ships — not just a hand-built fixture. `compile()` itself is not unit
    /// tested (it reads `CARGO_MANIFEST_DIR`/`OUT_DIR` the way a real build script does); its
    /// contract is exercised by an application's `build.rs` instead, mirroring `MeduiScreen`.
    #[test]
    fn renders_the_committed_eeg_demo_package_into_valid_looking_rust_source() {
        let package_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../generated/models/eeg-demo/package.json");
        let document_text =
            fs::read_to_string(&package_path).expect("committed eeg-demo package.json should exist");

        let rendered = parse_and_render(&document_text, "eeg-demo/package.json")
            .expect("committed package.json should parse and render");
        assert!(rendered.contains("pub fn model() -> ::trustsc::ModelPackage {"));
        assert!(rendered.contains("\"EEG-DOA-LINEAR\".to_string()"));
        assert!(rendered.contains("::trustsc::MlLayer::Flatten"));
        assert!(rendered.contains("::trustsc::MlLayer::Dense {"));
        assert!(rendered.contains("::trustsc::MlLayer::Softmax"));
        assert!(rendered.contains("::trustsc::MlTensor {"));

        let document: ModelPackageDocument =
            serde_json::from_str(&document_text).expect("committed package.json should parse");
        assert_eq!(
            rendered.matches("::trustsc::MlGoldenVector {").count(),
            document.golden_vectors.len()
        );
    }

    #[test]
    fn rejects_a_non_f32_dtype_document() {
        let document_text = r#"{
            "model_id": "BAD",
            "dtype": "BF16",
            "input_spec": { "length": 1, "channels": 1 },
            "output_spec": { "classes": 1, "labels": ["A"] },
            "layers": [{ "kind": "flatten" }],
            "tensors": [],
            "golden_vectors": [],
            "evidence": {
                "package_sha256": "00",
                "toolchain_id": "rust-1.87.0",
                "build_recipe_sha256": "00",
                "weights_source_sha256": "00"
            }
        }"#;

        let error = parse_and_render(document_text, "bad-dtype.json")
            .expect_err("BF16 dtype must be rejected");
        assert!(error.to_string().contains("F32"));
    }

    #[test]
    fn rejects_malformed_json() {
        let error =
            parse_and_render("not json", "malformed.json").expect_err("malformed JSON must be rejected");
        assert!(error.to_string().contains("failed to parse"));
    }

    #[test]
    fn render_f32_vec_is_bit_exact_for_non_finite_values() {
        let values = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1.5f32];
        let rendered = render_f32_vec(&values);

        // `{:?}` would emit "NaN"/"inf"/"-inf", none of which are valid Rust float literals.
        assert!(!rendered.contains("NaN"));
        assert!(!rendered.contains("inf"));

        for value in values {
            assert!(rendered.contains(&format!("f32::from_bits({}u32)", value.to_bits())));
        }
    }

    #[test]
    fn static_source_declares_weights_by_bit_pattern() {
        let package_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../generated/models/eeg-demo/package.json");
        let document_text = fs::read_to_string(&package_path).expect("committed package");
        let document = parse(&document_text, "eeg-demo/package.json").expect("parse");
        let rendered = render_static_model_package(&document);

        assert!(rendered.contains("pub static MODEL: ::trustsc_ml_static::StaticModelPackage"));
        assert!(rendered.contains("static MODEL_TENSOR_0: [f32; 3] = [f32::from_bits("));
        assert!(!rendered.contains("vec!") && !rendered.contains("to_string"));
        let weight = document.tensors[0].data[0].to_bits();
        assert!(rendered.contains(&format!("f32::from_bits({weight}u32)")));
    }
}
