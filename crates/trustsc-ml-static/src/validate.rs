//! The rules of `ModelPackage::validate`, restated without allocation: uniqueness is checked by
//! comparing every pair, and the shape trace keeps only the current shape and the widest one.

use crate::{ModelError, StaticLayer, StaticModelPackage};

fn require(condition: bool, rule: &'static str) -> Result<(), ModelError> {
    if condition {
        Ok(())
    } else {
        Err(ModelError::InvalidPackage(rule))
    }
}

fn filled(value: &str) -> bool {
    !value.trim().is_empty()
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn unique<T>(items: &[T], key: impl Fn(&T) -> &str, rule: &'static str) -> Result<(), ModelError> {
    for (index, item) in items.iter().enumerate() {
        require(
            !items[..index].iter().any(|earlier| key(earlier) == key(item)),
            rule,
        )?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Shape {
    Sequence { channels: u32, length: u32 },
    Flat { features: u32 },
}

impl Shape {
    fn element_count(self) -> u64 {
        match self {
            Shape::Sequence { channels, length } => u64::from(channels) * u64::from(length),
            Shape::Flat { features } => u64::from(features),
        }
    }
}

/// Returns the widest activation, by element count.
pub(crate) fn package(package: &StaticModelPackage<'_>) -> Result<usize, ModelError> {
    require(filled(package.model_id), "model_id must not be empty")?;
    require(package.input_length > 0, "input_spec length must be positive")?;
    require(
        package.input_channels > 0,
        "input_spec channels must be positive",
    )?;
    require(package.classes > 0, "output_spec classes must be positive")?;
    require(
        package.labels.len() == usize::from(package.classes),
        "output_spec labels count must equal classes",
    )?;
    require(
        package.labels.iter().all(|label| filled(label)),
        "output_spec label must not be empty",
    )?;
    unique(package.labels, |label| label, "output_spec label ids must be unique")?;

    require(
        !package.layers.is_empty(),
        "model package must contain at least one layer",
    )?;
    require(
        !package.tensors.is_empty(),
        "model package must contain at least one tensor",
    )?;
    for tensor in package.tensors {
        require(filled(tensor.id), "tensor id must not be empty")?;
        require(!tensor.shape.is_empty(), "tensor shape must not be empty")?;
        require(
            tensor.shape.iter().all(|&dim| dim > 0),
            "tensor shape dimensions must be positive",
        )?;
        let expected = tensor
            .shape
            .iter()
            .try_fold(1usize, |acc, &dim| acc.checked_mul(dim as usize))
            .ok_or(ModelError::InvalidPackage("tensor shape overflows usize"))?;
        require(
            expected == tensor.data.len(),
            "tensor data length does not match the product of its shape",
        )?;
    }
    unique(package.tensors, |tensor| tensor.id, "tensor ids must be unique")?;

    let mut shape = Shape::Sequence {
        channels: u32::from(package.input_channels),
        length: u32::from(package.input_length),
    };
    let mut widest = shape.element_count();
    for layer in package.layers {
        shape = step_shape(package, shape, layer)?;
        widest = widest.max(shape.element_count());
    }
    let Shape::Flat { features } = shape else {
        return Err(ModelError::InvalidPackage(
            "model package's final layer must produce a flat activation",
        ));
    };
    require(
        features == u32::from(package.classes),
        "model package's final activation feature count does not match output_spec classes",
    )?;

    require(
        !package.golden_vectors.is_empty(),
        "model package must contain at least one golden vector (ADR-017 \u{a7}4)",
    )?;
    for vector in package.golden_vectors {
        require(
            vector.input.len() == package.input_sample_count(),
            "golden vector input length does not match input_spec",
        )?;
        require(
            vector.expected.len() == usize::from(package.classes),
            "golden vector expected length does not match output_spec classes",
        )?;
    }

    let evidence = &package.evidence;
    require(
        filled(evidence.toolchain_id),
        "toolchain_id must not be empty",
    )?;
    require(
        is_sha256(evidence.package_sha256)
            && is_sha256(evidence.build_recipe_sha256)
            && is_sha256(evidence.weights_source_sha256),
        "determinism evidence digests must be 64-character lowercase hexadecimal values",
    )?;

    usize::try_from(widest)
        .map_err(|_| ModelError::InvalidPackage("widest activation shape overflows usize"))
}

fn tensor_has_shape(
    package: &StaticModelPackage<'_>,
    id: &str,
    shape: &[u32],
    rule: &'static str,
) -> Result<(), ModelError> {
    let tensor = package.find_tensor(id).ok_or(ModelError::UnknownTensor)?;
    require(tensor.shape == shape, rule)
}

fn step_shape(
    package: &StaticModelPackage<'_>,
    shape: Shape,
    layer: &StaticLayer<'_>,
) -> Result<Shape, ModelError> {
    match *layer {
        StaticLayer::Conv1D {
            weights_id,
            bias_id,
            in_channels,
            out_channels,
            kernel,
            stride,
            padding,
        } => {
            let Shape::Sequence { channels, length } = shape else {
                return Err(ModelError::InvalidPackage(
                    "Conv1D layer requires a sequence activation (channels x length)",
                ));
            };
            require(
                channels == u32::from(in_channels),
                "Conv1D in_channels does not match the incoming activation channels",
            )?;
            tensor_has_shape(
                package,
                weights_id,
                &[u32::from(out_channels), u32::from(in_channels), u32::from(kernel)],
                "Conv1D weights tensor shape does not match [out_channels, in_channels, kernel]",
            )?;
            tensor_has_shape(
                package,
                bias_id,
                &[u32::from(out_channels)],
                "Conv1D bias tensor shape does not match [out_channels]",
            )?;
            let length = u32::from(padding)
                .checked_mul(2)
                .and_then(|twice| length.checked_add(twice))
                .filter(|_| stride > 0 && kernel > 0)
                .and_then(|padded| padded.checked_sub(u32::from(kernel)))
                .map(|span| span / u32::from(stride) + 1)
                .ok_or(ModelError::InvalidPackage(
                    "Conv1D output length is undefined for the given kernel/stride/padding",
                ))?;
            Ok(Shape::Sequence {
                channels: u32::from(out_channels),
                length,
            })
        }
        StaticLayer::MaxPool1D { window, stride } | StaticLayer::AvgPool1D { window, stride } => {
            let Shape::Sequence { channels, length } = shape else {
                return Err(ModelError::InvalidPackage(
                    "pooling layer requires a sequence activation (channels x length)",
                ));
            };
            let length = length
                .checked_sub(u32::from(window))
                .filter(|_| stride > 0 && window > 0)
                .map(|span| span / u32::from(stride) + 1)
                .ok_or(ModelError::InvalidPackage(
                    "pooling output length is undefined for the given window/stride",
                ))?;
            Ok(Shape::Sequence { channels, length })
        }
        StaticLayer::Flatten => {
            let Shape::Sequence { channels, length } = shape else {
                return Err(ModelError::InvalidPackage(
                    "Flatten requires a sequence activation (channels x length)",
                ));
            };
            let features = channels
                .checked_mul(length)
                .ok_or(ModelError::InvalidPackage("Flatten feature count overflows u32"))?;
            Ok(Shape::Flat { features })
        }
        StaticLayer::Dense {
            weights_id,
            bias_id,
            in_features,
            out_features,
        } => {
            let Shape::Flat { features } = shape else {
                return Err(ModelError::InvalidPackage(
                    "Dense layer requires a flat activation (call Flatten first)",
                ));
            };
            require(
                features == in_features,
                "Dense in_features does not match the incoming activation feature count",
            )?;
            tensor_has_shape(
                package,
                weights_id,
                &[out_features, in_features],
                "Dense weights tensor shape does not match [out_features, in_features]",
            )?;
            tensor_has_shape(
                package,
                bias_id,
                &[out_features],
                "Dense bias tensor shape does not match [out_features]",
            )?;
            Ok(Shape::Flat {
                features: out_features,
            })
        }
        StaticLayer::Relu | StaticLayer::Sigmoid | StaticLayer::Softmax => Ok(shape),
    }
}
