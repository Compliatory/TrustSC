//! The one definition of `DeterminismEvidence::package_sha256` (ADR-017, amendment of #169): the
//! authoring compiler, the heap package and the static package all use it. Allocates nothing.

use sha2::{Digest, Sha256};

use crate::{Dtype, StaticDeterminismEvidence, StaticGoldenVector, StaticLayer, StaticTensor};

/// Everything the digest covers, borrowed from either package form. Every sequence is read once,
/// in package order. The evidence digest itself is the only field left out.
pub struct ModelContent<'a, B, L, T, G> {
    pub model_id: &'a str,
    pub dtype: Dtype,
    pub input_length: u16,
    pub input_channels: u16,
    pub classes: u16,
    pub labels: B,
    pub layers: L,
    pub tensors: T,
    pub golden_vectors: G,
    pub toolchain_id: &'a str,
    pub build_recipe_sha256: &'a str,
    pub weights_source_sha256: &'a str,
}

/// SHA-256 over a length-prefixed binary form: integers little-endian, every string and sequence
/// preceded by its length, every `f32` as its bit pattern. No two contents share an encoding.
pub fn content_sha256<'a, B, L, T, G>(content: ModelContent<'a, B, L, T, G>) -> [u8; 32]
where
    B: ExactSizeIterator<Item = &'a str>,
    L: ExactSizeIterator<Item = StaticLayer<'a>>,
    T: ExactSizeIterator<Item = StaticTensor<'a>>,
    G: ExactSizeIterator<Item = StaticGoldenVector<'a>>,
{
    let mut sha = Encoder(Sha256::new());
    sha.text("trustsc-model-package-1");
    sha.text(content.model_id);
    sha.byte(match content.dtype {
        Dtype::F32 => 0,
    });
    sha.u16(content.input_length);
    sha.u16(content.input_channels);
    sha.u16(content.classes);
    sha.length(content.labels.len());
    for label in content.labels {
        sha.text(label);
    }
    sha.length(content.layers.len());
    for layer in content.layers {
        sha.layer(layer);
    }
    sha.length(content.tensors.len());
    for StaticTensor { id, shape, data } in content.tensors {
        sha.text(id);
        sha.length(shape.len());
        for &dimension in shape {
            sha.u32(dimension);
        }
        sha.floats(data);
    }
    sha.length(content.golden_vectors.len());
    for StaticGoldenVector { input, expected } in content.golden_vectors {
        sha.floats(input);
        sha.floats(expected);
    }
    sha.text(content.toolchain_id);
    sha.text(content.build_recipe_sha256);
    sha.text(content.weights_source_sha256);
    sha.0.finalize().into()
}

/// Whether `hex`, the recorded form, is exactly `digest` in lowercase hexadecimal.
pub fn digest_matches(digest: &[u8; 32], hex: &str) -> bool {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    hex.len() == 64
        && digest
            .iter()
            .zip(hex.as_bytes().chunks_exact(2))
            .all(|(&byte, pair)| {
                pair == [HEX[usize::from(byte >> 4)], HEX[usize::from(byte & 15)]]
            })
}

impl<'a> StaticDeterminismEvidence<'a> {
    pub(crate) fn matches(&self, digest: &[u8; 32]) -> bool {
        digest_matches(digest, self.package_sha256)
    }
}

struct Encoder(Sha256);

impl Encoder {
    fn byte(&mut self, value: u8) {
        self.0.update([value]);
    }

    fn u16(&mut self, value: u16) {
        self.0.update(value.to_le_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.0.update(value.to_le_bytes());
    }

    fn length(&mut self, value: usize) {
        self.0.update((value as u64).to_le_bytes());
    }

    fn text(&mut self, value: &str) {
        self.length(value.len());
        self.0.update(value.as_bytes());
    }

    fn floats(&mut self, values: &[f32]) {
        self.length(values.len());
        for value in values {
            self.u32(value.to_bits());
        }
    }

    fn layer(&mut self, layer: StaticLayer<'_>) {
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
                self.byte(0);
                self.text(weights_id);
                self.text(bias_id);
                for value in [in_channels, out_channels, kernel, stride, padding] {
                    self.u16(value);
                }
            }
            StaticLayer::MaxPool1D { window, stride } => {
                self.byte(1);
                self.u16(window);
                self.u16(stride);
            }
            StaticLayer::AvgPool1D { window, stride } => {
                self.byte(2);
                self.u16(window);
                self.u16(stride);
            }
            StaticLayer::Flatten => self.byte(3),
            StaticLayer::Dense {
                weights_id,
                bias_id,
                in_features,
                out_features,
            } => {
                self.byte(4);
                self.text(weights_id);
                self.text(bias_id);
                self.u32(in_features);
                self.u32(out_features);
            }
            StaticLayer::Relu => self.byte(5),
            StaticLayer::Sigmoid => self.byte(6),
            StaticLayer::Softmax => self.byte(7),
        }
    }
}
