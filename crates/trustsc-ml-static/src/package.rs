//! The borrowed form of `trustsc_ml_schema::ModelPackage`: every field `const`-constructible, so
//! generated code declares a package as a `static`, weights included.

use crate::{Dtype, ModelContent, ModelError, content_sha256, validate};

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

    /// The digest of the content as it is now, in the form `package_sha256` records. Allocates
    /// nothing.
    pub fn content_sha256(&self) -> [u8; 32] {
        content_sha256(ModelContent {
            model_id: self.model_id,
            dtype: self.dtype,
            input_length: self.input_length,
            input_channels: self.input_channels,
            classes: self.classes,
            labels: self.labels.iter().copied(),
            layers: self.layers.iter().copied(),
            tensors: self.tensors.iter().copied(),
            golden_vectors: self.golden_vectors.iter().copied(),
            toolchain_id: self.evidence.toolchain_id,
            build_recipe_sha256: self.evidence.build_recipe_sha256,
            weights_source_sha256: self.evidence.weights_source_sha256,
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
