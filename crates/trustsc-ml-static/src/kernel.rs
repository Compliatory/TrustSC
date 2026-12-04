//! The kernels: plain, strictly ordered scalar loops (ADR-017 §3). No SIMD, no FMA, no heap.

use crate::{ModelError, StaticLayer};

/// The exponential `Sigmoid` and `Softmax` evaluate; `core` provides none.
pub type Exp = fn(f32) -> f32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prediction<const MAX_OUT: usize> {
    pub class: u8,
    pub scores: [f32; MAX_OUT],
    pub score_len: usize,
}

impl<const MAX_OUT: usize> Prediction<MAX_OUT> {
    pub fn scores(&self) -> &[f32] {
        &self.scores[..self.score_len]
    }
}

/// Activation tensor shape flowing between layers in a forward pass, recomputed
/// here independently of the validators' shape traces.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Shape {
    Sequence { channels: usize, length: usize },
    Flat { features: usize },
}

impl Shape {
    fn element_count(self) -> usize {
        match self {
            Shape::Sequence { channels, length } => channels * length,
            Shape::Flat { features } => features,
        }
    }
}

/// One forward pass through `layers`, using two fixed-size ping-pong scratch buffers on the
/// stack. `tensor` resolves the ids the layers name. The package must have been validated.
pub fn forward<'p, const MAX_UNITS: usize, const MAX_OUT: usize>(
    input_channels: u16,
    input_length: u16,
    classes: u16,
    layers: impl Iterator<Item = StaticLayer<'p>>,
    tensor: impl Fn(&str) -> Option<&'p [f32]>,
    exp: Exp,
    input: &[f32],
) -> Result<Prediction<MAX_OUT>, ModelError> {
    let expected = usize::from(input_length) * usize::from(input_channels);
    if input.len() != expected {
        return Err(ModelError::InputLength {
            expected,
            actual: input.len(),
        });
    }
    check_capacity::<MAX_UNITS>(expected)?;
    let classes = usize::from(classes);
    if classes > MAX_OUT {
        return Err(ModelError::TooManyClasses {
            classes,
            max_out: MAX_OUT,
        });
    }

    let mut buf_a = [0f32; MAX_UNITS];
    let mut buf_b = [0f32; MAX_UNITS];
    buf_a[..input.len()].copy_from_slice(input);

    let mut shape = Shape::Sequence {
        channels: usize::from(input_channels),
        length: usize::from(input_length),
    };
    let mut use_a = true;

    for layer in layers {
        let len = shape.element_count();
        let new_shape = if use_a {
            let (src, dst) = (&buf_a, &mut buf_b);
            apply_layer(layer, &tensor, exp, &src[..len], dst, shape)?
        } else {
            let (src, dst) = (&buf_b, &mut buf_a);
            apply_layer(layer, &tensor, exp, &src[..len], dst, shape)?
        };
        shape = new_shape;
        use_a = !use_a;
    }

    let final_buf = if use_a { &buf_a } else { &buf_b };
    if classes == 0 {
        return Err(ModelError::InvalidPackage("model has zero output classes"));
    }
    let mut scores = [0f32; MAX_OUT];
    scores[..classes].copy_from_slice(&final_buf[..classes]);

    let mut best_index = 0usize;
    let mut best_value = scores[0];
    for (index, &value) in scores.iter().enumerate().take(classes).skip(1) {
        if value > best_value {
            best_value = value;
            best_index = index;
        }
    }
    let class = u8::try_from(best_index).map_err(|_| {
    ModelError::InvalidPackage(
        "predicted class index does not fit in u8 (models must declare at most 256 output classes)",
    )
    })?;

    Ok(Prediction {
        class,
        scores,
        score_len: classes,
    })
}

fn apply_layer<'p, const MAX_UNITS: usize>(
    layer: StaticLayer<'p>,
    tensor: &impl Fn(&str) -> Option<&'p [f32]>,
    exp: Exp,
    src: &[f32],
    dst: &mut [f32; MAX_UNITS],
    shape: Shape,
) -> Result<Shape, ModelError> {
    match layer {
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
                return Err(ModelError::InvalidPackage("Conv1D layer requires a sequence activation"));
            };
            debug_assert_eq!(channels, usize::from(in_channels));

            let (in_channels, out_channels, kernel, stride, padding) = (
                usize::from(in_channels),
                usize::from(out_channels),
                usize::from(kernel),
                usize::from(stride),
                usize::from(padding),
            );
            let out_length = conv_output_length(length, kernel, stride, padding)
                .ok_or(ModelError::InvalidPackage("Conv1D output length is undefined"))?;
            let out_units = out_channels * out_length;
            check_capacity::<MAX_UNITS>(out_units)?;

            let weights = tensor(weights_id).ok_or(ModelError::UnknownTensor)?;
            let bias = tensor(bias_id).ok_or(ModelError::UnknownTensor)?;

            for oc in 0..out_channels {
                for t in 0..out_length {
                    let mut sum = bias[oc];
                    for ic in 0..in_channels {
                        for k in 0..kernel {
                            let pos = t * stride + k;
                            let value = if pos >= padding && pos - padding < length {
                                src[ic * length + (pos - padding)]
                            } else {
                                0.0
                            };
                            let weight_index = oc * (in_channels * kernel) + ic * kernel + k;
                            sum += weights[weight_index] * value;
                        }
                    }
                    dst[oc * out_length + t] = sum;
                }
            }

            Ok(Shape::Sequence {
                channels: out_channels,
                length: out_length,
            })
        }
        StaticLayer::MaxPool1D { window, stride } => {
            apply_pool(src, dst, shape, window, stride, PoolKind::Max)
        }
        StaticLayer::AvgPool1D { window, stride } => {
            apply_pool(src, dst, shape, window, stride, PoolKind::Avg)
        }
        StaticLayer::Flatten => {
            let Shape::Sequence { channels, length } = shape else {
                return Err(ModelError::InvalidPackage("Flatten requires a sequence activation"));
            };
            let features = channels * length;
            check_capacity::<MAX_UNITS>(features)?;
            dst[..features].copy_from_slice(&src[..features]);
            Ok(Shape::Flat { features })
        }
        StaticLayer::Dense {
            weights_id,
            bias_id,
            in_features,
            out_features,
        } => {
            let Shape::Flat { features } = shape else {
                return Err(ModelError::InvalidPackage("Dense layer requires a flat activation"));
            };
            debug_assert_eq!(features, in_features as usize);

            let (in_features, out_features) =
                (in_features as usize, out_features as usize);
            check_capacity::<MAX_UNITS>(out_features)?;

            let weights = tensor(weights_id).ok_or(ModelError::UnknownTensor)?;
            let bias = tensor(bias_id).ok_or(ModelError::UnknownTensor)?;

            for o in 0..out_features {
                let mut sum = bias[o];
                for i in 0..in_features {
                    sum += weights[o * in_features + i] * src[i];
                }
                dst[o] = sum;
            }

            Ok(Shape::Flat {
                features: out_features,
            })
        }
        StaticLayer::Relu => {
            let n = shape.element_count();
            for i in 0..n {
                dst[i] = src[i].max(0.0);
            }
            Ok(shape)
        }
        StaticLayer::Sigmoid => {
            // `exp` is the platform's (`f32::exp` resolves to the target's libm) — not guaranteed
            // bit-identical across host and device toolchains. The golden self-test in
            // a classifier's `new()` is the designed defense against that divergence
            // (ADR-017 §4): it fails closed if a target's libm disagrees with the
            // baked-in host expectation, rather than silently drifting.
            let n = shape.element_count();
            for i in 0..n {
                dst[i] = 1.0 / (1.0 + exp(-src[i]));
            }
            Ok(shape)
        }
        StaticLayer::Softmax => {
            let n = shape.element_count();
            let mut max_value = src[0];
            for &value in &src[1..n] {
                if value > max_value {
                    max_value = value;
                }
            }
            let mut sum = 0.0f32;
            for i in 0..n {
                let exp_value = exp(src[i] - max_value);
                dst[i] = exp_value;
                sum += exp_value;
            }
            for value in &mut dst[..n] {
                *value /= sum;
            }
            Ok(shape)
        }
    }
}

fn apply_pool<const MAX_UNITS: usize>(
    src: &[f32],
    dst: &mut [f32; MAX_UNITS],
    shape: Shape,
    window: u16,
    stride: u16,
    kind: PoolKind,
) -> Result<Shape, ModelError> {
    let Shape::Sequence { channels, length } = shape else {
        return Err(ModelError::InvalidPackage("pooling layer requires a sequence activation"));
    };
    let (window, stride) = (usize::from(window), usize::from(stride));
    let out_length = pool_output_length(length, window, stride)
        .ok_or(ModelError::InvalidPackage("pooling output length is undefined"))?;
    let out_units = channels * out_length;
    check_capacity::<MAX_UNITS>(out_units)?;

    for c in 0..channels {
        for t in 0..out_length {
            let start = c * length + t * stride;
            let window_slice = &src[start..start + window];
            dst[c * out_length + t] = match kind {
                PoolKind::Max => {
                    let mut max_value = window_slice[0];
                    for &value in &window_slice[1..] {
                        if value > max_value {
                            max_value = value;
                        }
                    }
                    max_value
                }
                PoolKind::Avg => {
                    let mut sum = 0.0f32;
                    for &value in window_slice {
                        sum += value;
                    }
                    sum / window as f32
                }
            };
        }
    }

    Ok(Shape::Sequence {
        channels,
        length: out_length,
    })
}

fn check_capacity<const MAX_UNITS: usize>(units: usize) -> Result<(), ModelError> {
    if units > MAX_UNITS {
        return Err(ModelError::CapacityExceeded {
            units,
            max_units: MAX_UNITS,
        });
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum PoolKind {
    Max,
    Avg,
}

fn conv_output_length(length: usize, kernel: usize, stride: usize, padding: usize) -> Option<usize> {
    if stride == 0 || kernel == 0 {
        return None;
    }
    let padded = length.checked_add(padding.checked_mul(2)?)?;
    if padded < kernel {
        return None;
    }
    Some((padded - kernel) / stride + 1)
}

fn pool_output_length(length: usize, window: usize, stride: usize) -> Option<usize> {
    if stride == 0 || window == 0 || length < window {
        return None;
    }
    Some((length - window) / stride + 1)
}
