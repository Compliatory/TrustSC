//! The integer arithmetic of the rendered checks: rectangle containment, inflation, blend
//! feasibility, the blend itself and the raw-pixel digest of a region. Pure and allocation-free,
//! so that the shared `MEDUI-PROFILE-RENDERED` vectors and the product checks can run the same
//! functions. The claim of that profile in `medui-conformance.toml` rests on
//! `tests/shared_rendered_profile.rs` running the vectors over these functions; calling them from a
//! product check claims no support for it (ADR-026).

#![deny(clippy::float_arithmetic)]

use crate::FramePixels;
use crate::sha256::Sha256;

/// An integer rectangle; its right (`x + w`) and bottom (`y + h`) edges are exclusive.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RectI {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Why [`roi_digest`] refused a region.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RoiError {
    /// The region has a negative extent or is not wholly inside the frame's extent.
    OutsideFrame,
    /// The region is inside the frame's extent but the pixel buffer is too short to hold it.
    TruncatedFrame,
}

/// Whether `inner` lies wholly inside `outer`; touching an edge is inside. Only edges are
/// compared, with 64-bit sums, so an empty `inner` is judged by its position.
pub fn rect_contained_by(inner: RectI, outer: RectI) -> bool {
    let right = |r: RectI| i64::from(r.x) + i64::from(r.w);
    let bottom = |r: RectI| i64::from(r.y) + i64::from(r.h);
    inner.x >= outer.x
        && inner.y >= outer.y
        && right(inner) <= right(outer)
        && bottom(inner) <= bottom(outer)
}

/// `r` grown by `margin` on every side, `{x - m, y - m, w + 2m, h + 2m}`, computed in 64 bits and
/// saturated to `i32`. A negative margin shrinks the rectangle.
pub fn inflate(r: RectI, margin: i32) -> RectI {
    let m = i64::from(margin);
    let saturate = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    RectI {
        x: saturate(i64::from(r.x) - m),
        y: saturate(i64::from(r.y) - m),
        w: saturate(i64::from(r.w) + 2 * m),
        h: saturate(i64::from(r.h) + 2 * m),
    }
}

/// Whether `px` could be `tint` composited over `ground` at one coverage in `[0, 1]` shared by all
/// four channels, each channel being allowed to be off by one UNORM step per composite
/// (`composites == 0` is treated as 1).
///
/// Precondition: `ground` and `tint` are opaque. The coverage here is the effective one and is not
/// bounded by `tint`'s alpha, and differing alphas are interpolated, which [`blend`] does not do.
/// This is the predicate of MduX `couldBeBlend` and R03, whose inputs are opaque.
pub fn could_be_blend(px: [u8; 4], ground: [u8; 4], tint: [u8; 4], composites: u8) -> bool {
    let allowance = i64::from(composites.max(1));
    // The feasible coverage, a closed interval of rationals with positive denominators.
    let (mut low_num, mut low_den) = (0_i64, 1_i64);
    let (mut high_num, mut high_den) = (1_i64, 1_i64);

    for channel in 0..4 {
        let span = i64::from(tint[channel]) - i64::from(ground[channel]);
        let distance = i64::from(px[channel]) - i64::from(ground[channel]);
        if span == 0 {
            if distance.abs() > allowance {
                return false;
            }
            continue;
        }

        let (mut num_low, mut num_high) = (distance - allowance, distance + allowance);
        if span < 0 {
            (num_low, num_high) = (-num_high, -num_low);
        }
        let den = span.abs();
        if num_low * low_den > low_num * den {
            (low_num, low_den) = (num_low, den);
        }
        if num_high * high_den < high_num * den {
            (high_num, high_den) = (num_high, den);
        }
        if low_num * high_den > high_num * low_den {
            return false;
        }
    }
    true
}

/// The colour `tint` paints over `ground` at `coverage`, with `alpha = tint.a * coverage` over
/// 255 * 255 and each channel step rounded half away from zero. The output alpha is the ground's.
pub fn blend(ground: [u8; 4], tint: [u8; 4], coverage: u8) -> [u8; 4] {
    const FULL: i64 = 255 * 255;
    let alpha = i64::from(tint[3]) * i64::from(coverage);
    let mix = |from: u8, to: u8| {
        let scaled = (i64::from(to) - i64::from(from)) * alpha;
        let step = (scaled + scaled.signum() * (FULL / 2)) / FULL;
        (i64::from(from) + step) as u8
    };
    [
        mix(ground[0], tint[0]),
        mix(ground[1], tint[1]),
        mix(ground[2], tint[2]),
        ground[3],
    ]
}

/// SHA-256 of the region's pixels as tightly packed, row-major RGBA8. The frame must contain the
/// whole region. An empty region (`w == 0` or `h == 0`) positioned inside the frame hashes the
/// empty byte string.
pub fn roi_digest(frame: &FramePixels<'_>, roi: RectI) -> Result<[u8; 32], RoiError> {
    let right = i64::from(roi.x) + i64::from(roi.w);
    let bottom = i64::from(roi.y) + i64::from(roi.h);
    if roi.x < 0
        || roi.y < 0
        || roi.w < 0
        || roi.h < 0
        || right > i64::from(frame.width)
        || bottom > i64::from(frame.height)
    {
        return Err(RoiError::OutsideFrame);
    }

    let mut hasher = Sha256::new();
    if roi.w > 0 {
        // All four values are nonnegative here.
        let row_bytes = u64::from(roi.w.unsigned_abs()) * 4;
        for y in u64::from(roi.y.unsigned_abs())..bottom.unsigned_abs() {
            let start = y
                .checked_mul(u64::from(frame.width))
                .and_then(|v| v.checked_add(u64::from(roi.x.unsigned_abs())))
                .and_then(|v| v.checked_mul(4));
            let row = start
                .and_then(|start| Some(start..start.checked_add(row_bytes)?))
                .and_then(|r| Some(usize::try_from(r.start).ok()?..usize::try_from(r.end).ok()?))
                .and_then(|r| frame.rgba.get(r))
                .ok_or(RoiError::TruncatedFrame)?;
            hasher.update(row);
        }
    }
    Ok(hasher.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sha256_hex;
    use crate::sha256::to_hex;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> RectI {
        RectI { x, y, w, h }
    }

    #[test]
    fn containment_includes_touching_edges_and_does_not_overflow() {
        let outer = rect(2, 2, 4, 4);
        assert!(rect_contained_by(outer, outer));
        assert!(rect_contained_by(rect(4, 4, 2, 2), outer));
        assert!(!rect_contained_by(rect(1, 2, 4, 4), outer));
        assert!(!rect_contained_by(rect(2, 1, 4, 4), outer));
        assert!(!rect_contained_by(rect(3, 2, 4, 4), outer));
        assert!(!rect_contained_by(rect(2, 3, 4, 4), outer));
        assert!(!rect_contained_by(rect(i32::MAX, 0, i32::MAX, 1), rect(0, 0, 10, 10)));
    }

    #[test]
    fn inflate_grows_every_side_and_saturates() {
        assert_eq!(inflate(rect(2, 2, 4, 4), 1), rect(1, 1, 6, 6));
        assert_eq!(
            inflate(rect(i32::MIN, i32::MIN + 1, i32::MAX, i32::MAX - 1), 5),
            rect(i32::MIN, i32::MIN, i32::MAX, i32::MAX)
        );
        assert_eq!(
            inflate(rect(i32::MAX, i32::MAX, 0, 0), i32::MIN),
            rect(i32::MAX, i32::MAX, i32::MIN, i32::MIN)
        );
    }

    #[test]
    fn zero_span_channels_must_stay_within_the_allowance() {
        let (ground, tint) = ([10, 10, 10, 255], [200, 10, 10, 255]);
        assert!(could_be_blend([100, 11, 9, 255], ground, tint, 1));
        assert!(!could_be_blend([100, 12, 10, 255], ground, tint, 1));
        assert!(!could_be_blend([100, 10, 8, 255], ground, tint, 1));
        assert!(could_be_blend([100, 12, 8, 255], ground, tint, 2));
        assert!(!could_be_blend([100, 10, 10, 253], ground, tint, 1));
    }

    #[test]
    fn all_channels_share_one_coverage() {
        // Each channel is within [ground, tint], but red and blue need full coverage and green none.
        let (ground, tint) = ([0, 0, 0, 255], [33, 184, 107, 255]);
        assert!(!could_be_blend([33, 0, 107, 255], ground, tint, 1));
        assert!(could_be_blend(blend(ground, tint, 128), ground, tint, 1));
    }

    #[test]
    fn rounding_boundaries_for_one_and_two_composites() {
        let (ground, tint) = ([0, 0, 0, 255], [100, 100, 0, 255]);
        // Intervals [(r-a)/100, (r+a)/100] and the same for green must touch.
        assert!(could_be_blend([50, 52, 0, 255], ground, tint, 1));
        assert!(!could_be_blend([50, 53, 0, 255], ground, tint, 1));
        assert!(could_be_blend([50, 54, 0, 255], ground, tint, 2));
        assert!(!could_be_blend([50, 55, 0, 255], ground, tint, 2));
        assert!(could_be_blend([50, 52, 0, 255], ground, tint, 0));
        assert!(!could_be_blend([50, 53, 0, 255], ground, tint, 0));
        // Coverage stops at 1, on a descending span too.
        assert!(could_be_blend([101, 101, 0, 255], ground, tint, 1));
        assert!(!could_be_blend([102, 102, 0, 255], ground, tint, 1));
        assert!(could_be_blend([99, 99, 0, 255], tint, ground, 1));
        assert!(!could_be_blend([102, 102, 0, 255], tint, ground, 1));
    }

    #[test]
    fn blend_rounds_to_nearest_in_both_directions_and_keeps_ground_alpha() {
        let (black, white) = ([0, 0, 0, 7], [255, 255, 255, 255]);
        assert_eq!(blend(black, white, 0), black);
        assert_eq!(blend(black, white, 128), [128, 128, 128, 7]);
        // 1 * 127 / 255 rounds down, 1 * 128 / 255 rounds up, with either sign of the span.
        assert_eq!(blend([10, 11, 0, 255], [11, 10, 0, 255], 127), [10, 11, 0, 255]);
        assert_eq!(blend([10, 11, 0, 255], [11, 10, 0, 255], 128), [11, 10, 0, 255]);
        // Tint alpha scales the coverage.
        assert_eq!(blend(black, [255, 255, 255, 128], 255), [128, 128, 128, 7]);
    }

    const PIXELS: [u8; 16] = [
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
    ];

    fn frame(rgba: &[u8]) -> FramePixels<'_> {
        FramePixels { width: 2, height: 2, rgba }
    }

    #[test]
    fn roi_digest_hashes_the_region_rows_without_stride_padding() {
        let column: Vec<u8> = [&PIXELS[4..8], &PIXELS[12..16]].concat();
        let digest = roi_digest(&frame(&PIXELS), rect(1, 0, 1, 2)).unwrap();
        assert_eq!(to_hex(digest), sha256_hex(&column));
        assert_eq!(
            to_hex(digest),
            "4184909747d2ab731fbfd5aba12667926dcd8dac01c41cb3f2638d92394104c8"
        );
        let whole = roi_digest(&frame(&PIXELS), rect(0, 0, 2, 2)).unwrap();
        assert_eq!(to_hex(whole), sha256_hex(&PIXELS));
    }

    #[test]
    fn roi_digest_of_an_empty_region_is_the_empty_digest() {
        for roi in [rect(0, 0, 0, 0), rect(2, 2, 0, 0), rect(0, 0, 2, 0), rect(1, 0, 0, 2)] {
            let digest = roi_digest(&frame(&PIXELS), roi).unwrap();
            assert_eq!(to_hex(digest), sha256_hex(b""), "{roi:?}");
        }
    }

    #[test]
    fn roi_digest_refuses_what_the_frame_does_not_contain() {
        for roi in [
            rect(1, 0, 2, 2),
            rect(0, 1, 2, 2),
            rect(-1, 0, 1, 1),
            rect(0, -1, 1, 1),
            rect(0, 0, -1, 1),
            rect(0, 0, 1, -1),
            rect(3, 0, 0, 0),
            rect(i32::MAX, 0, i32::MAX, 1),
        ] {
            assert_eq!(roi_digest(&frame(&PIXELS), roi), Err(RoiError::OutsideFrame), "{roi:?}");
        }
        assert_eq!(
            roi_digest(&frame(&PIXELS[..12]), rect(0, 0, 2, 2)),
            Err(RoiError::TruncatedFrame)
        );
        let huge = FramePixels { width: u32::MAX, height: u32::MAX, rgba: &PIXELS };
        assert_eq!(
            roi_digest(&huge, rect(0, i32::MAX - 1, 1, 1)),
            Err(RoiError::TruncatedFrame)
        );
    }
}
