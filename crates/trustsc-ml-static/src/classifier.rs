use crate::{Exp, ModelError, Prediction, ValidatedModelPackage, forward};

/// Allocation-free inference over a validated static package. `MAX_UNITS` bounds the widest
/// activation (the two scratch buffers live on the stack), `MAX_OUT` the class count.
///
/// `exp` is the exponential used by `Sigmoid` and `Softmax`: `core` has none, so the platform
/// supplies it (`f32::exp` where `std` exists, the target's libm otherwise). The golden-vector
/// self-test in [`new`](Self::new) runs through the same function.
#[derive(Clone, Copy, Debug)]
pub struct StaticClassifier1D<'a, const MAX_UNITS: usize, const MAX_OUT: usize> {
    package: ValidatedModelPackage<'a>,
    exp: Exp,
}

impl<'a, const MAX_UNITS: usize, const MAX_OUT: usize> StaticClassifier1D<'a, MAX_UNITS, MAX_OUT> {
    /// Checks the capacities, then recomputes the content digest and refuses a package that does
    /// not have the one its evidence records, then re-runs every golden vector and fails closed
    /// on the first output whose bits differ (ADR-017 §4). Both checks are made here only: a
    /// change to the package's memory afterwards is not detected.
    pub fn new(package: ValidatedModelPackage<'a>, exp: Exp) -> Result<Self, ModelError> {
        let units = package.max_layer_units();
        if units > MAX_UNITS {
            return Err(ModelError::CapacityExceeded {
                units,
                max_units: MAX_UNITS,
            });
        }
        let classes = usize::from(package.package().classes);
        if classes > MAX_OUT {
            return Err(ModelError::TooManyClasses {
                classes,
                max_out: MAX_OUT,
            });
        }

        let content = package.package();
        if !content.evidence.matches(&content.content_sha256()) {
            return Err(ModelError::DigestMismatch);
        }

        let classifier = Self { package, exp };
        for (index, vector) in package.package().golden_vectors.iter().enumerate() {
            let prediction = classifier.predict(vector.input)?;
            for (class, expected) in vector.expected.iter().enumerate() {
                if prediction.scores[class].to_bits() != expected.to_bits() {
                    return Err(ModelError::SelfTestFailed {
                        vector: index,
                        class,
                    });
                }
            }
        }
        Ok(classifier)
    }

    /// Runs one forward pass over `input`, whose length must be the input sample count.
    pub fn predict(&self, input: &[f32]) -> Result<Prediction<MAX_OUT>, ModelError> {
        let package = self.package.package();
        forward::<MAX_UNITS, MAX_OUT>(
            package.input_channels,
            package.input_length,
            package.classes,
            package.layers.iter().copied(),
            |id| package.find_tensor(id).map(|tensor| tensor.data),
            self.exp,
            input,
        )
    }
}
