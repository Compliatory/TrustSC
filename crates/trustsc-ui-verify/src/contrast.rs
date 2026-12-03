//! WCAG 2 contrast between two display (sRGB) colors: the offscreen target is `UNORM`, so its
//! bytes are what a display is given.

/// Provisional minimum for every piece of rendered text (4.5:1). One value for all sizes: the
/// engine does not know a run's type size, and the figure awaits domain review.
pub const MIN_TEXT_CONTRAST_X100: u32 = 450;

fn relative_luminance(rgba: [u8; 4]) -> f64 {
    let linear = |byte: u8| {
        let value = f64::from(byte) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgba[0]) + 0.7152 * linear(rgba[1]) + 0.0722 * linear(rgba[2])
}

/// The contrast ratio of two opaque colors times 100, rounded down: 100 for identical colors,
/// 2100 for black on white. Alpha is ignored.
pub fn contrast_ratio_x100(first: [u8; 4], second: [u8; 4]) -> u32 {
    let (a, b) = (relative_luminance(first), relative_luminance(second));
    let (lighter, darker) = if a >= b { (a, b) } else { (b, a) };
    ((lighter + 0.05) / (darker + 0.05) * 100.0) as u32
}

#[cfg(test)]
mod tests {
    use super::contrast_ratio_x100;

    #[test]
    fn matches_the_extremes_and_is_symmetric() {
        let (black, white) = ([0, 0, 0, 255], [255, 255, 255, 255]);
        assert_eq!(contrast_ratio_x100(white, white), 100);
        assert_eq!(contrast_ratio_x100(black, white), 2100);
        assert_eq!(contrast_ratio_x100(white, black), 2100);
    }
}
