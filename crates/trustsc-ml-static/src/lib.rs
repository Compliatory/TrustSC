//! The model path for targets with no allocator at all (ADR-017, ADR-024): a package borrowed
//! from static data, its validation, and the inference kernels.
//!
//! Nothing here links `alloc`. The arithmetic in [`forward`] is the one the heap-backed
//! `trustsc-ml-runtime` calls too, so the two paths cannot drift apart.

#![no_std]
#![forbid(unsafe_code)]

mod approval;
mod classifier;
mod digest;
mod kernel;
mod package;
mod validate;

use core::fmt;

pub use approval::ModelApproval;
pub use classifier::StaticClassifier1D;
pub use digest::{ModelContent, content_sha256, digest_matches};
pub use kernel::{Exp, Prediction, forward};
pub use package::{
    StaticDeterminismEvidence, StaticGoldenVector, StaticLayer, StaticModelPackage, StaticTensor,
    ValidatedModelPackage,
};

/// v1 supports `f32` tensors only (ADR-017 §5); the variant exists so a future quantized
/// dtype can be added without breaking the schema shape.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Dtype {
    F32,
}

/// Every way this crate can fail. Carries no heap data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ModelError {
    /// A package or layer-chain rule is broken; the text names it.
    InvalidPackage(&'static str),
    /// A layer references a tensor the package does not hold.
    UnknownTensor,
    InputLength { expected: usize, actual: usize },
    /// An activation does not fit in `MAX_UNITS`.
    CapacityExceeded { units: usize, max_units: usize },
    /// The output classes do not fit in `MAX_OUT`.
    TooManyClasses { classes: usize, max_out: usize },
    /// The content does not have the digest its evidence records (ADR-017, amendment of #169).
    DigestMismatch,
    /// The package is intact but is not the one the application approved (ADR-017, amendment of
    /// #182).
    NotApproved,
    /// The golden-vector self-test diverged (ADR-017 §4).
    SelfTestFailed { vector: usize, class: usize },
}

impl fmt::Display for ModelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidPackage(rule) => formatter.write_str(rule),
            Self::UnknownTensor => formatter.write_str("layer references an unknown tensor"),
            Self::InputLength { expected, actual } => write!(
                formatter,
                "predict input length {actual} does not match input_spec sample count {expected}"
            ),
            Self::CapacityExceeded { units, max_units } => write!(
                formatter,
                "activation buffer capacity exceeded ({units} units, MAX_UNITS is {max_units})"
            ),
            Self::TooManyClasses { classes, max_out } => write!(
                formatter,
                "model has {classes} output classes but MAX_OUT is {max_out}"
            ),
            Self::DigestMismatch => formatter.write_str(
                "model package content does not match its recorded package_sha256",
            ),
            Self::NotApproved => {
                formatter.write_str("model package is not the one the application approved")
            }
            Self::SelfTestFailed { vector, class } => write!(
                formatter,
                "golden vector {vector} failed self-test: runtime output for class {class} \
                 diverges from the baked expectation (ADR-017 \u{a7}4 fail-closed determinism check)"
            ),
        }
    }
}

impl core::error::Error for ModelError {}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "0000000000000000000000000000000000000000000000000000000000000000";

    /// Conv1D (3-point moving sum), MaxPool1D, Flatten, Dense picking the outer two values.
    const CNN: StaticModelPackage<'static> = StaticModelPackage {
        model_id: "TEST-CNN",
        dtype: Dtype::F32,
        input_length: 8,
        input_channels: 1,
        classes: 2,
        labels: &["A", "B"],
        layers: &[
            StaticLayer::Conv1D {
                weights_id: "conv.weight",
                bias_id: "conv.bias",
                in_channels: 1,
                out_channels: 1,
                kernel: 3,
                stride: 1,
                padding: 0,
            },
            StaticLayer::MaxPool1D { window: 2, stride: 2 },
            StaticLayer::Flatten,
            StaticLayer::Dense {
                weights_id: "dense.weight",
                bias_id: "dense.bias",
                in_features: 3,
                out_features: 2,
            },
        ],
        tensors: &[
            StaticTensor { id: "conv.weight", shape: &[1, 1, 3], data: &[1.0, 1.0, 1.0] },
            StaticTensor { id: "conv.bias", shape: &[1], data: &[0.0] },
            StaticTensor {
                id: "dense.weight",
                shape: &[2, 3],
                data: &[1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
            },
            StaticTensor { id: "dense.bias", shape: &[2], data: &[0.0, 0.0] },
        ],
        golden_vectors: &[StaticGoldenVector {
            input: &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0],
            expected: &[9.0, 21.0],
        }],
        evidence: StaticDeterminismEvidence {
            package_sha256: SHA,
            toolchain_id: "test",
            build_recipe_sha256: SHA,
            weights_source_sha256: SHA,
        },
    };

    /// No layer here needs it.
    fn unused_exp(value: f32) -> f32 {
        value
    }

    #[test]
    fn a_convolutional_package_validates_and_passes_its_self_test() {
        let hex = hex_of(&CNN);
        let package = sealed(&hex);
        let validated = package.validate().expect("valid");
        assert_eq!(validated.max_layer_units(), 8);
        let classifier = StaticClassifier1D::<8, 2>::new(validated, itself(&package), unused_exp)
            .expect("self-test");
        let prediction = classifier.predict(CNN.golden_vectors[0].input).expect("predict");
        assert_eq!(prediction.scores(), &[9.0, 21.0]);
        assert_eq!(prediction.class, 1);
    }

    /// Approves whatever the fixture holds, for the tests about the other checks.
    fn itself(package: &StaticModelPackage<'_>) -> ModelApproval {
        ModelApproval {
            sha256: package.content_sha256(),
        }
    }

    fn hex_of(package: &StaticModelPackage<'_>) -> [u8; 64] {
        let mut hex = [0u8; 64];
        for (pair, byte) in hex.chunks_exact_mut(2).zip(package.content_sha256()) {
            pair[0] = b"0123456789abcdef"[usize::from(byte >> 4)];
            pair[1] = b"0123456789abcdef"[usize::from(byte & 15)];
        }
        hex
    }

    /// `CNN` recording the digest of its own content.
    fn sealed(hex: &[u8; 64]) -> StaticModelPackage<'_> {
        let mut package: StaticModelPackage<'_> = CNN;
        package.evidence.package_sha256 = core::str::from_utf8(hex).expect("hex");
        package
    }

    #[test]
    fn a_package_recording_another_digest_is_refused() {
        let validated = CNN.validate().expect("structurally valid");
        assert_eq!(
            StaticClassifier1D::<8, 2>::new(validated, itself(&CNN), unused_exp).err(),
            Some(ModelError::DigestMismatch)
        );
    }

    #[test]
    fn a_self_consistent_package_that_is_not_the_approved_one_is_refused() {
        let hex = hex_of(&CNN);
        let approved = itself(&sealed(&hex));
        let mut other = CNN;
        other.model_id = "TEST-CNO";
        let other_hex = hex_of(&other);
        other.evidence.package_sha256 = core::str::from_utf8(&other_hex).expect("hex");
        let validated = other.validate().expect("structurally valid");
        assert_eq!(
            StaticClassifier1D::<8, 2>::new(validated, approved, unused_exp).err(),
            Some(ModelError::NotApproved)
        );
    }

    /// Every field the digest covers, changed one at a time.
    #[test]
    fn the_digest_covers_every_field() {
        let reference = CNN.content_sha256();
        let mut evidence = CNN.evidence;
        evidence.toolchain_id = "other";
        let mut recipe = CNN.evidence;
        recipe.build_recipe_sha256 = "other";
        let mut source = CNN.evidence;
        source.weights_source_sha256 = "other";
        let mut layers = [CNN.layers[0], CNN.layers[1], CNN.layers[2], CNN.layers[3]];
        layers[1] = StaticLayer::AvgPool1D { window: 2, stride: 2 };
        for changed in [
            StaticModelPackage { model_id: "TEST-CNO", ..CNN },
            StaticModelPackage { input_length: 9, ..CNN },
            StaticModelPackage { input_channels: 2, ..CNN },
            StaticModelPackage { classes: 3, ..CNN },
            StaticModelPackage { labels: &["B", "A"], ..CNN },
            StaticModelPackage { layers: &layers, ..CNN },
            StaticModelPackage { tensors: &CNN.tensors[..3], ..CNN },
            StaticModelPackage { golden_vectors: &[], ..CNN },
            StaticModelPackage { evidence, ..CNN },
            StaticModelPackage { evidence: recipe, ..CNN },
            StaticModelPackage { evidence: source, ..CNN },
        ] {
            assert_ne!(changed.content_sha256(), reference);
        }
    }

    #[test]
    fn an_undeclared_tensor_is_refused() {
        let package = StaticModelPackage { tensors: &CNN.tensors[..3], ..CNN };
        assert_eq!(package.validate().err(), Some(ModelError::UnknownTensor));
    }
}
