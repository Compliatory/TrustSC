//! The model path for targets with no allocator at all (ADR-017, ADR-024): a package borrowed
//! from static data, its validation, and the inference kernels.
//!
//! Nothing here links `alloc`. The arithmetic in [`forward`] is the one the heap-backed
//! `trustsc-ml-runtime` calls too, so the two paths cannot drift apart.

#![no_std]
#![forbid(unsafe_code)]

mod classifier;
mod kernel;
mod package;
mod validate;

use core::fmt;

pub use classifier::StaticClassifier1D;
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
        let validated = CNN.validate().expect("valid");
        assert_eq!(validated.max_layer_units(), 8);
        let classifier = StaticClassifier1D::<8, 2>::new(validated, unused_exp).expect("self-test");
        let prediction = classifier.predict(CNN.golden_vectors[0].input).expect("predict");
        assert_eq!(prediction.scores(), &[9.0, 21.0]);
        assert_eq!(prediction.class, 1);
    }

    #[test]
    fn an_undeclared_tensor_is_refused() {
        let package = StaticModelPackage { tensors: &CNN.tensors[..3], ..CNN };
        assert_eq!(package.validate().err(), Some(ModelError::UnknownTensor));
    }
}
