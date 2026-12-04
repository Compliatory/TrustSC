#![forbid(unsafe_code)]

//! Zero-allocation, device-side inference engine (ADR-017). `Classifier1D` consumes an
//! immutable `trustsc_ml_schema::ModelPackage` and evaluates it with plain, strictly-ordered
//! scalar loops — no SIMD, no `f32::mul_add`/FMA, no heap allocation in [`Classifier1D::predict`].
//! This is the entire "SOUP-free" inference stack: no ONNX Runtime, no PyTorch, just the
//! arithmetic a Dense/Conv1D/pooling/activation network needs, written and reviewed as
//! ordinary Rust under design control.
//!
//! The kernels themselves live in `trustsc-ml-static`, so a target with no allocator runs the
//! same arithmetic through [`StaticClassifier1D`].

use trustsc_core::{TrustScResult, Validates, ValidationError};
use trustsc_ml_schema::{Layer, ModelPackage};
pub use trustsc_ml_schema::{MODEL_DIGEST_MISMATCH, MODEL_NOT_APPROVED};
use trustsc_ml_static::forward;
pub use trustsc_ml_static::{
    Exp, ModelApproval, ModelError, Prediction, StaticClassifier1D, StaticModelPackage, ValidatedModelPackage,
};

/// Borrows an immutable, validated [`ModelPackage`] and runs bounded, allocation-free
/// inference. `MAX_UNITS` bounds the widest intermediate activation (see
/// [`ModelPackage::max_layer_units`]); `MAX_OUT` bounds the output class count.
#[derive(Debug)]
pub struct Classifier1D<'a, const MAX_UNITS: usize, const MAX_OUT: usize> {
    package: &'a ModelPackage,
}

impl<'a, const MAX_UNITS: usize, const MAX_OUT: usize> Classifier1D<'a, MAX_UNITS, MAX_OUT> {
    /// Validates the package, checks every intermediate activation and the output class count
    /// fit within `MAX_UNITS`/`MAX_OUT`, recomputes the content digest and refuses a package
    /// that does not have the recorded one ([`MODEL_DIGEST_MISMATCH`]) or whose content is not the
    /// one `approved` names ([`MODEL_NOT_APPROVED`]), then re-runs every baked
    /// golden vector and fails closed (returns an error) if the runtime's bit-exact output
    /// diverges from the host-recorded expectation (ADR-017 §4). This is the ML analogue of
    /// `TextRuntime::new()` validating a text package once at startup.
    ///
    /// This is the only constructor. The classifier borrows the package, so safe code cannot
    /// change it while the classifier lives; corruption of its memory is not detected.
    pub fn new(package: &'a ModelPackage, approved: ModelApproval) -> TrustScResult<Self> {
        package.validate()?;

        let required_units = package.max_layer_units()?;
        if required_units > MAX_UNITS {
            return Err(ValidationError::new(format!(
                "model {} requires an activation buffer of {required_units} units but MAX_UNITS is {MAX_UNITS}",
                package.model_id
            )));
        }
        let classes = usize::from(package.output_spec.classes);
        if classes > MAX_OUT {
            return Err(ValidationError::new(format!(
                "model {} has {classes} output classes but MAX_OUT is {MAX_OUT}",
                package.model_id
            )));
        }

        package.verify_approved(approved)?;

        let runtime = Self { package };
        runtime.run_golden_self_test()?;
        Ok(runtime)
    }

    fn run_golden_self_test(&self) -> TrustScResult<()> {
        for (index, vector) in self.package.golden_vectors.iter().enumerate() {
            let prediction = self.predict(&vector.input)?;
            for (class, expected) in vector.expected.iter().enumerate() {
                if prediction.scores[class].to_bits() != expected.to_bits() {
                    return Err(ValidationError::new(format!(
                        "golden vector {index} failed self-test: runtime output for class {class} \
                         diverges from the baked expectation (ADR-017 \u{a7}4 fail-closed determinism check)"
                    )));
                }
            }
        }
        Ok(())
    }

    /// Runs one forward pass over `input` (length must equal `input_spec.sample_count()`).
    /// Uses two fixed-size ping-pong scratch buffers on the stack — no heap allocation.
    pub fn predict(&self, input: &[f32]) -> TrustScResult<Prediction<MAX_OUT>> {
        let expected_len = self.package.input_spec.sample_count();
        if input.len() != expected_len {
            return Err(ValidationError::new(format!(
                "predict input length {} does not match input_spec sample count {expected_len}",
                input.len()
            )));
        }
        let package = self.package;
        let layers = package.layers.iter().map(Layer::as_static);
        forward::<MAX_UNITS, MAX_OUT>(
            package.input_spec.channels,
            package.input_spec.length,
            package.output_spec.classes,
            layers,
            |id| package.find_tensor(id).map(|tensor| tensor.data.as_slice()),
            f32::exp,
            input,
        )
        .map_err(|error| ValidationError::new(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trustsc_ml_schema::{DeterminismEvidence, Dtype, GoldenVector, InputSpec, OutputSpec, Tensor};

    fn sha(seed: u8) -> String {
        (0..64)
            .map(|i| char::from_digit(u32::from((seed + i as u8) % 16), 16).unwrap())
            .collect()
    }

    fn evidence() -> DeterminismEvidence {
        DeterminismEvidence {
            package_sha256: sha(0),
            toolchain_id: "rust-1.87.0".to_string(),
            build_recipe_sha256: sha(1),
            weights_source_sha256: sha(2),
        }
    }

    /// Records the digest of the package's own content.
    fn seal(package: &mut ModelPackage) {
        package.evidence.package_sha256 = package
            .content_sha256()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
    }

    /// Approves whatever the fixture holds, for the tests about the other checks. An application
    /// writes the digest into its source instead.
    fn itself(package: &ModelPackage) -> ModelApproval {
        ModelApproval {
            sha256: package.content_sha256(),
        }
    }

    /// Dense(4->2) + Softmax classifier with weights chosen so class 1 wins whenever the sum
    /// of the four inputs is positive: hand-computable expected values for the golden test.
    fn mlp_package() -> ModelPackage {
        let mut package = ModelPackage {
            model_id: "TEST-MLP".to_string(),
            dtype: Dtype::F32,
            input_spec: InputSpec {
                length: 4,
                channels: 1,
            },
            output_spec: OutputSpec {
                classes: 2,
                labels: vec!["NORMAL".to_string(), "ARRHYTHMIA".to_string()],
            },
            layers: vec![
                Layer::Flatten,
                Layer::Dense {
                    weights_id: "dense.weight".to_string(),
                    bias_id: "dense.bias".to_string(),
                    in_features: 4,
                    out_features: 2,
                },
                Layer::Softmax,
            ],
            tensors: vec![
                Tensor {
                    id: "dense.weight".to_string(),
                    shape: vec![2, 4],
                    // class 0 (NORMAL) row is all-zero, class 1 (ARRHYTHMIA) row sums inputs.
                    data: vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
                },
                Tensor {
                    id: "dense.bias".to_string(),
                    shape: vec![2],
                    data: vec![0.0, 0.0],
                },
            ],
            golden_vectors: vec![],
            evidence: evidence(),
        };

        // Golden vector: input all zero -> logits [0, 0] -> softmax [0.5, 0.5].
        package.golden_vectors.push(GoldenVector {
            input: vec![0.0, 0.0, 0.0, 0.0],
            expected: vec![0.5, 0.5],
        });
        seal(&mut package);

        package
    }

    #[test]
    fn constructs_and_predicts_with_bit_exact_golden_self_test() {
        let package = mlp_package();
        let runtime = Classifier1D::<8, 4>::new(&package, itself(&package)).expect("golden self-test should pass");

        let prediction = runtime
            .predict(&[1.0, 1.0, 1.0, 1.0])
            .expect("predict should succeed");
        assert_eq!(prediction.class, 1); // ARRHYTHMIA: logits [0, 4] -> softmax favors class 1
        assert!(prediction.scores()[1] > prediction.scores()[0]);
    }

    #[test]
    fn rejects_wrong_input_length() {
        let package = mlp_package();
        let runtime = Classifier1D::<8, 4>::new(&package, itself(&package)).unwrap();
        let error = runtime.predict(&[0.0, 0.0]).expect_err("wrong length");
        assert!(error.to_string().contains("does not match"));
    }

    #[test]
    fn rejects_max_units_too_small() {
        let package = mlp_package();
        let error = Classifier1D::<2, 4>::new(&package, itself(&package)).expect_err("buffer too small");
        assert!(error.to_string().contains("MAX_UNITS"));
    }

    #[test]
    fn rejects_max_out_too_small() {
        let package = mlp_package();
        let error = Classifier1D::<8, 1>::new(&package, itself(&package)).expect_err("MAX_OUT too small");
        assert!(error.to_string().contains("MAX_OUT"));
    }

    #[test]
    fn fails_closed_when_golden_vector_diverges() {
        let mut package = mlp_package();
        package.golden_vectors[0].expected = vec![0.9, 0.1]; // wrong on purpose
        seal(&mut package);
        let error = Classifier1D::<8, 4>::new(&package, itself(&package)).expect_err("divergent golden vector");
        assert!(error.to_string().contains("fail-closed"));
    }

    #[test]
    fn refuses_content_that_does_not_have_the_recorded_digest() {
        let mut package = mlp_package();
        // A weight the all-zero golden input cannot observe.
        package.tensors[0].data[0] = 1.0;
        let error = Classifier1D::<8, 4>::new(&package, itself(&package)).expect_err("changed content");
        assert_eq!(error.code(), Some(MODEL_DIGEST_MISMATCH));
    }

    #[test]
    fn refuses_a_self_consistent_package_that_is_not_the_approved_one() {
        let approved = itself(&mlp_package());
        let mut other = mlp_package();
        // A weight the all-zero golden input cannot observe, resealed.
        other.tensors[0].data[0] = 1.0;
        seal(&mut other);
        let error = Classifier1D::<8, 4>::new(&other, approved).expect_err("substituted package");
        assert_eq!(error.code(), Some(MODEL_NOT_APPROVED));

        // Changed content under the old recorded digest stays reported as corruption.
        other.evidence = mlp_package().evidence;
        let error = Classifier1D::<8, 4>::new(&other, approved).expect_err("changed content");
        assert_eq!(error.code(), Some(MODEL_DIGEST_MISMATCH));
    }

    #[test]
    fn repeated_predict_calls_are_bit_exact() {
        let package = mlp_package();
        let runtime = Classifier1D::<8, 4>::new(&package, itself(&package)).unwrap();
        let a = runtime.predict(&[0.3, -0.1, 0.7, 0.2]).unwrap();
        let b = runtime.predict(&[0.3, -0.1, 0.7, 0.2]).unwrap();
        assert_eq!(a.scores[0].to_bits(), b.scores[0].to_bits());
        assert_eq!(a.scores[1].to_bits(), b.scores[1].to_bits());
    }

    #[test]
    fn conv1d_and_pooling_pipeline_matches_hand_computed_output() {
        // input length=8, channels=1; Conv1D(1->1,k=3,stride=1,padding=0) with kernel [1,1,1]
        // and bias 0 => a 3-point moving sum, output length 6.
        // MaxPool1D(window=2,stride=2) => output length 3.
        // Flatten -> Dense(3->2) identity-ish -> Softmax.
        let conv_weight = vec![1.0f32, 1.0, 1.0]; // [out=1][in=1][kernel=3]
        let input = vec![1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
        // moving sums (window 3): 6, 9, 12, 15, 18, 21
        // maxpool window=2 stride=2 over [6,9,12,15,18,21]: max(6,9)=9, max(12,15)=15, max(18,21)=21
        let expected_pool = [9.0f32, 15.0, 21.0];

        let mut package = ModelPackage {
            model_id: "TEST-CNN".to_string(),
            dtype: Dtype::F32,
            input_spec: InputSpec {
                length: 8,
                channels: 1,
            },
            output_spec: OutputSpec {
                classes: 2,
                labels: vec!["A".to_string(), "B".to_string()],
            },
            layers: vec![
                Layer::Conv1D {
                    weights_id: "conv.weight".to_string(),
                    bias_id: "conv.bias".to_string(),
                    in_channels: 1,
                    out_channels: 1,
                    kernel: 3,
                    stride: 1,
                    padding: 0,
                },
                Layer::MaxPool1D {
                    window: 2,
                    stride: 2,
                },
                Layer::Flatten,
                Layer::Dense {
                    weights_id: "dense.weight".to_string(),
                    bias_id: "dense.bias".to_string(),
                    in_features: 3,
                    out_features: 2,
                },
            ],
            tensors: vec![
                Tensor {
                    id: "conv.weight".to_string(),
                    shape: vec![1, 1, 3],
                    data: conv_weight,
                },
                Tensor {
                    id: "conv.bias".to_string(),
                    shape: vec![1],
                    data: vec![0.0],
                },
                Tensor {
                    id: "dense.weight".to_string(),
                    shape: vec![2, 3],
                    data: vec![1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
                },
                Tensor {
                    id: "dense.bias".to_string(),
                    shape: vec![2],
                    data: vec![0.0, 0.0],
                },
            ],
            golden_vectors: vec![],
            evidence: evidence(),
        };
        package.golden_vectors.push(GoldenVector {
            input: input.clone(),
            expected: vec![expected_pool[0], expected_pool[2]],
        });
        seal(&mut package);

        let runtime = Classifier1D::<8, 4>::new(&package, itself(&package)).expect("self-test should pass");
        let prediction = runtime.predict(&input).unwrap();
        assert_eq!(prediction.scores()[0], expected_pool[0]);
        assert_eq!(prediction.scores()[1], expected_pool[2]);
    }
}
