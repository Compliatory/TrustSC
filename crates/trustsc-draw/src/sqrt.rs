//! A correctly rounded square root, which `core` does not provide (ADR-028 §5).
//!
//! IEEE 754 fixes the result of a square root to the nearest `f64`, so this gives the bits the
//! reference gets from `std::sqrt`, without a maths dependency.

const FRACTION_BITS: u32 = f64::MANTISSA_DIGITS - 1;
/// The exponent field of 1.0, plus the fraction bits: `x` is its integer significand times two to
/// the power of its exponent field minus this.
const BIAS: i32 = 1023 + FRACTION_BITS as i32;

/// The square root of zero or of a positive, finite, normal `x`. Anything else is the caller's to
/// exclude: a line's squared length, from `f32` coordinates, is never anything else.
pub(crate) fn sqrt(x: f64) -> f64 {
    if x == 0.0 {
        return x;
    }
    let bits = x.to_bits();
    let significand = (bits & ((1 << FRACTION_BITS) - 1)) | (1 << FRACTION_BITS);
    let exponent = (bits >> FRACTION_BITS) as i32 - BIAS;
    // Shifted until the integer root has 54 bits, one more than a significand, and the exponent
    // that remains is even.
    let shift = if exponent % 2 == 0 { 54 } else { 55 };
    let root = (u128::from(significand) << shift).isqrt() as u64;
    // To nearest by the extra bit. There is no tie: it would take the square of an odd integer to
    // end in 54 zero bits.
    let rounded = (root + 1) >> 1;
    let half = (exponent - shift) / 2 + 1;
    // `rounded` carries the implicit bit, which adds the one taken from the exponent field here;
    // rounding up to the next power of two carries the same way.
    f64::from_bits((((half + BIAS - 1) as u64) << FRACTION_BITS) + rounded)
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::sqrt;

    fn assert_as_std(x: f64) {
        assert_eq!(sqrt(x).to_bits(), x.sqrt().to_bits(), "{x:e}");
    }

    #[test]
    fn it_is_the_square_root_of_the_host() {
        // Zero, the range ends, and the neighbours of powers of two, where rounding carries.
        for x in [
            0.0,
            f64::MIN_POSITIVE,
            f64::MAX,
            1.0,
            2.0,
            4.0,
            25.0,
            2500.0,
        ] {
            assert_as_std(x);
        }
        for exponent in 1..2046_u64 {
            let power = exponent << 52;
            for bits in [power - 1, power, power + 1] {
                let x = f64::from_bits(bits);
                if x.is_normal() {
                    assert_as_std(x);
                }
            }
        }
        // A fixed pseudo-random walk over every normal exponent.
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        for _ in 0..200_000 {
            state = state
                .wrapping_mul(0x5851_f42d_4c95_7f2d)
                .wrapping_add(0x1405_7b7e_f767_814f);
            let x = f64::from_bits(state >> 1);
            if x.is_normal() {
                assert_as_std(x);
            }
        }
    }

    #[test]
    fn it_is_the_square_root_of_squared_lengths() {
        for dx in -200..=200 {
            for dy in 0..=200 {
                let (dx, dy) = (f64::from(dx as f32 * 0.37), f64::from(dy as f32 * 1.13));
                assert_as_std(dx * dx + dy * dy);
            }
        }
        // The extremes `f32` coordinates allow.
        let tiny = f64::from(f32::from_bits(1));
        let huge = 2.0 * f64::from(f32::MAX);
        assert_as_std(tiny * tiny);
        assert_as_std(huge * huge + huge * huge);
    }
}
