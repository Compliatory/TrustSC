//! Sine and cosine computed the same way on every target (ADR-028 §5).
//!
//! The platform's `sin` and `cos` may differ in their last bit between libraries. This follows the
//! reference (`unitVector` of MduX `mdux.draw`): the same `f64` operations in the same order, with
//! no fused multiply-add. Do not reassociate, fold or replace any of them.

/// `(cos, sin)` of an angle in degrees. A non-finite angle is the caller's to refuse.
pub(crate) fn unit_vector(degrees: f64) -> (f64, f64) {
    let mut reduced = degrees % 360.0;
    if reduced < 0.0 {
        reduced += 360.0;
    }
    // `core` has no `floor`: the value is in [0.5, 4.5], where truncation is the same thing.
    let quadrant = (reduced / 90.0 + 0.5) as u32;
    let offset = reduced - f64::from(quadrant) * 90.0;
    const RADIANS_PER_DEGREE: f64 = core::f64::consts::PI / 180.0;
    let r = offset * RADIANS_PER_DEGREE;
    let r2 = r * r;

    let sine = r
        * (1.0
            + r2 * (-1.0 / 6.0
                + r2 * (1.0 / 120.0
                    + r2 * (-1.0 / 5040.0
                        + r2 * (1.0 / 362880.0
                            + r2 * (-1.0 / 39916800.0
                                + r2 * (1.0 / 6227020800.0
                                    + r2 * (-1.0 / 1307674368000.0 + r2 / 355687428096000.0))))))));
    let cosine = 1.0
        + r2 * (-1.0 / 2.0
            + r2 * (1.0 / 24.0
                + r2 * (-1.0 / 720.0
                    + r2 * (1.0 / 40320.0
                        + r2 * (-1.0 / 3628800.0
                            + r2 * (1.0 / 479001600.0
                                + r2 * (-1.0 / 87178291200.0 + r2 / 20922789888000.0)))))));

    // angle = 90 * quadrant + offset, so each quadrant is a rotation of the first.
    match quadrant % 4 {
        1 => (-sine, cosine),
        2 => (-cosine, -sine),
        3 => (sine, -cosine),
        _ => (cosine, sine),
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::unit_vector;

    #[test]
    fn cardinal_angles_are_exact_at_any_multiple_of_a_turn() {
        let axes = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)];
        for quarter in -12_i32..=12 {
            let expected = axes[quarter.rem_euclid(4) as usize];
            // `==` takes a negative zero for zero.
            assert_eq!(
                unit_vector(f64::from(quarter) * 90.0),
                expected,
                "{quarter}"
            );
        }
    }

    #[test]
    fn it_is_the_sine_and_cosine_to_within_rounding() {
        for step in -2880..=2880 {
            let degrees = f64::from(step) * 0.25;
            let (cos, sin) = unit_vector(degrees);
            let radians = degrees.to_radians();
            assert!((cos - radians.cos()).abs() < 1e-14, "cos {degrees}");
            assert!((sin - radians.sin()).abs() < 1e-14, "sin {degrees}");
        }
    }
}
