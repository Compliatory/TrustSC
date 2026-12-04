//! The borrowed form of `trustsc_ml_schema::ModelPackage`: every field `const`-constructible, so
//! generated code declares a package as a `static`, weights included.

use crate::{Dtype, ModelError, validate};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StaticTensor<'a> {
    pub id: &'a str,
    pub shape: &'a [u32],
    pub data: &'a [f32],
}

/// One layer, naming its tensors by id.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StaticLayer<'a> {
    Conv1D {
        weights_id: &'a str,
        bias_id: &'a str,
        in_channels: u16,
        out_channels: u16,
        kernel: u16,
        stride: u16,
        padding: u16,
    },
    MaxPool1D {
        window: u16,
        stride: u16,
    },
    AvgPool1D {
        window: u16,
        stride: u16,
    },
    Flatten,
    Dense {
        weights_id: &'a str,
        bias_id: &'a str,
        in_features: u32,
        out_features: u32,
    },
    Relu,
    Sigmoid,
    Softmax,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StaticGoldenVector<'a> {
    pub input: &'a [f32],
    pub expected: &'a [f32],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StaticDeterminismEvidence<'a> {
    pub package_sha256: &'a str,
    pub toolchain_id: &'a str,
    pub build_recipe_sha256: &'a str,
    pub weights_source_sha256: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StaticModelPackage<'a> {
    pub model_id: &'a str,
    pub dtype: Dtype,
    pub input_length: u16,
    pub input_channels: u16,
    pub classes: u16,
    pub labels: &'a [&'a str],
    pub layers: &'a [StaticLayer<'a>],
    pub tensors: &'a [StaticTensor<'a>],
    pub golden_vectors: &'a [StaticGoldenVector<'a>],
    pub evidence: StaticDeterminismEvidence<'a>,
}

impl<'a> StaticModelPackage<'a> {
    /// Applies every rule of the heap package's `validate()`, without allocating.
    pub fn validate(&'a self) -> Result<ValidatedModelPackage<'a>, ModelError> {
        let max_layer_units = validate::package(self)?;
        Ok(ValidatedModelPackage {
            package: self,
            max_layer_units,
        })
    }

    pub fn find_tensor(&self, id: &str) -> Option<&StaticTensor<'a>> {
        self.tensors.iter().find(|tensor| tensor.id == id)
    }

    pub fn input_sample_count(&self) -> usize {
        usize::from(self.input_length) * usize::from(self.input_channels)
    }
}

/// A package that passed [`StaticModelPackage::validate`]; the only thing a classifier accepts.
#[derive(Clone, Copy, Debug)]
pub struct ValidatedModelPackage<'a> {
    package: &'a StaticModelPackage<'a>,
    max_layer_units: usize,
}

impl<'a> ValidatedModelPackage<'a> {
    pub fn package(&self) -> &'a StaticModelPackage<'a> {
        self.package
    }

    /// The widest activation, which a classifier's `MAX_UNITS` must hold.
    pub fn max_layer_units(&self) -> usize {
        self.max_layer_units
    }
}
