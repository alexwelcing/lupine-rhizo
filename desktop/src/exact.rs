//! A second implementation of the two storage orders for finite inputs.
//! Decode the stored values and align integer significands. Round to nearest,
//! ties to even. No float subtraction or narrowing cast computes a gap here.
//! The comparison starts AFTER decimal parsing and ends BEFORE conversion to meV.

use crate::study::{Analysis, Order};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy)]
struct Binary {
    sign: u64,
    fraction_bits: u32,
    min_step: i32,
}
const DOUBLE: Binary = Binary {
    sign: 1 << 63,
    fraction_bits: 52,
    min_step: -1074,
};
const SINGLE: Binary = Binary {
    sign: 1 << 31,
    fraction_bits: 23,
    min_step: -149,
};

impl Binary {
    // Magnitude = integer significand times 2^step, including subnormal values.
    fn decode(self, bits: u64) -> (u128, i32) {
        let hidden = 1_u64 << self.fraction_bits;
        let field = (bits & (self.sign - 1)) >> self.fraction_bits;
        let significand = (bits & (hidden - 1)) + if field == 0 { 0 } else { hidden };
        (
            significand.into(),
            self.min_step + field.saturating_sub(1) as i32,
        )
    }

    fn pack(self, negative: bool, magnitude: u128, step: i32) -> u64 {
        let sign = if negative { self.sign } else { 0 };
        if magnitude == 0 {
            return sign;
        }
        let ideal = magnitude.ilog2() as i32 - self.fraction_bits as i32;
        let drop = ideal.max(self.min_step - step);
        let rounded = if drop >= 128 {
            // At most 118 bits enter here, so the halfway point is unreachable.
            0
        } else if drop <= 0 {
            magnitude << -drop
        } else {
            let kept = magnitude >> drop;
            let remainder = magnitude - (kept << drop);
            let half = 1_u128 << (drop - 1);
            kept + u128::from(remainder > half || (remainder == half && kept & 1 == 1))
        };
        // A normal significand supplies the low exponent bit by addition.
        // A carry to a new binade and the first normal work the same way.
        let encoded =
            (((step + drop - self.min_step) as u64) << self.fraction_bits) + rounded as u64;
        let infinity = self.sign - (1 << self.fraction_bits);
        sign | encoded.min(infinity)
    }

    fn add(self, x: u64, y: u64) -> u64 {
        let (a, ea) = self.decode(x);
        let (b, eb) = self.decode(y);
        // Both operands are in this format. Beyond this cutoff the smaller
        // magnitude is less than half even the shorter adjacent spacing.
        if (ea - eb).unsigned_abs() > 64 {
            return if ea > eb { x } else { y };
        }
        let common = ea.min(eb);
        let signed = |n: u128, bits: u64| {
            if bits & self.sign == 0 {
                n as i128
            } else {
                -(n as i128)
            }
        };
        let sum = (signed(a, x) << (ea - common)) + (signed(b, y) << (eb - common));
        let negative = sum < 0 || (sum == 0 && (x & y & self.sign) != 0);
        self.pack(negative, sum.unsigned_abs(), common)
    }

    fn difference(self, x: u64, y: u64) -> u64 {
        self.add(x, y ^ self.sign)
    }
}

fn narrow(bits: u64) -> u64 {
    let (magnitude, step) = DOUBLE.decode(bits);
    SINGLE.pack(bits & DOUBLE.sign != 0, magnitude, step)
}

// For finite binary32 operands with a finite result, decide representability
// from the nonzero span of the exact integer difference. Subnormals share the
// same minimum step, so a difference cannot fall between subnormal grid points.
fn exact_single_difference(x: u64, y: u64) -> bool {
    let (a, ea) = SINGLE.decode(x);
    let (b, eb) = SINGLE.decode(y);
    if a == 0 || b == 0 {
        return true;
    }
    // Even a borrow at a power-of-two boundary cannot fit a nonzero
    // operand more than 24 binades down in the 24-bit significand.
    if (ea - eb).unsigned_abs() > 24 {
        return false;
    }
    let common = ea.min(eb);
    let a = a << (ea - common);
    let b = b << (eb - common);
    let n = if (x ^ y) & SINGLE.sign == 0 {
        a.abs_diff(b)
    } else {
        a + b
    };
    n == 0 || n.ilog2() - n.trailing_zeros() < 24
}

pub(crate) fn exact_row_packed_ev(frame_ev: f64, base_ev: f64) -> [u8; 16] {
    let x = frame_ev.to_bits();
    let y = base_ev.to_bits();
    let reference = DOUBLE.difference(x, y);
    let early = SINGLE.difference(narrow(x), narrow(y)) as u32;
    let late = narrow(reference) as u32;
    let mut out = [0_u8; 16];
    out[0..8].copy_from_slice(&reference.to_le_bytes());
    out[8..12].copy_from_slice(&early.to_le_bytes());
    out[12..16].copy_from_slice(&late.to_le_bytes());
    out
}

pub fn verify(study: &Analysis) -> Result<String, String> {
    let offset = f64::from(study.settings.offset_ev).to_bits();
    let mut hash = Sha256::new();
    let mut outside = [0_usize; 2];
    let mut lost = [0_usize; 2];
    let mut worst = [0_f64; 2];
    let mut exact = 0;
    for (i, row) in study.rows.iter().enumerate() {
        let x = row.pair.frame_ev.to_bits();
        let y = row.pair.base_ev.to_bits();
        let reference = DOUBLE.difference(x, y);
        let a = DOUBLE.add(x, offset);
        let b = DOUBLE.add(y, offset);
        let early = SINGLE.difference(narrow(a), narrow(b)) as u32;
        let late = narrow(DOUBLE.difference(a, b)) as u32;
        hash.update(reference.to_le_bytes());
        hash.update(early.to_le_bytes());
        hash.update(late.to_le_bytes());
        let reference = f64::from_bits(reference);
        let wide = |bits| f64::from(f32::from_bits(bits));
        let is_exact = exact_single_difference(narrow(a), narrow(b));
        exact += usize::from(is_exact);
        let mut matches = row.reference_gap_mev == reference * 1000.0
            && row.subtraction_of_rounded_values_exact == is_exact;
        for (j, order) in Order::BOTH.into_iter().enumerate() {
            let gap = wide([early, late][j]);
            let error =
                f64::from_bits(DOUBLE.difference(gap.to_bits(), reference.to_bits())) * 1000.0;
            let estimate = row.estimate(order);
            matches &= estimate.error_mev == error && estimate.gap_mev == gap * 1000.0;
            lost[j] += usize::from(reference != 0.0 && gap == 0.0);
            outside[j] += usize::from(error.abs() > study.settings.tolerance_mev);
            worst[j] = worst[j].max(error.abs());
        }
        if !matches {
            return Err(format!(
                "Check failed at pair {}. The displayed values disagree with the integer calculation.",
                i + 1
            ));
        }
    }
    let same = Order::BOTH.into_iter().enumerate().all(|(i, order)| {
        let summary = study.summary(order);
        outside[i] == summary.outside_tolerance
            && worst[i] == summary.max_abs_error_mev
            && lost[i] == study.erased_count(order)
    });
    if !same
        || exact != study.exact_subtractions
        || format!("{:x}", hash.finalize()) != study.output_sha256
    {
        return Err("Check failed. The gap fingerprint or summary differs.".into());
    }
    Ok(format!(
        "Integer check matched {} gap values. Outside tolerance {} → {}. Nonzero gaps erased {} → {}.",
        study.rows.len() * 3,
        outside[0],
        outside[1],
        lost[0],
        lost[1]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::study::{EXAMPLE_CSV, OFFSETS, Settings, TOLERANCES};

    #[test]
    fn tie_subnormal_overflow_signed_zero_and_cancellation() {
        for x in [
            0.0,
            -0.0,
            f64::from_bits(1),
            f64::MIN_POSITIVE,
            2f64.powi(-150),
            3.0 * 2f64.powi(-150),
            2f64.powi(-126),
            1.0 + 2f64.powi(-24),
            1.0 + 3.0 * 2f64.powi(-24),
            f64::from(f32::MAX),
            f64::MAX,
        ] {
            for v in [x, -x] {
                assert_eq!(narrow(v.to_bits()) as u32, (v as f32).to_bits());
                for b in [v, -v, 0.0, -0.0, 1.0, 2f64.powi(-53)] {
                    assert_eq!(DOUBLE.add(v.to_bits(), b.to_bits()), (v + b).to_bits());
                }
            }
        }
    }

    #[test]
    fn bit_patterns_across_the_exponent_range() {
        let mut state = 0x14d44ecf90b1b833_u64;
        let mut draw = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..50000 {
            let (x, y) = (draw(), draw());
            let (a, b) = (f64::from_bits(x), f64::from_bits(y));
            if a.is_finite() && b.is_finite() {
                assert_eq!(DOUBLE.difference(x, y), (a - b).to_bits());
                assert_eq!(narrow(x) as u32, (a as f32).to_bits());
            }
            let (x, y) = (x as u32, y as u32);
            let (a, b) = (f32::from_bits(x), f32::from_bits(y));
            if a.is_finite() && b.is_finite() {
                let gap = a - b;
                assert_eq!(SINGLE.difference(x.into(), y.into()) as u32, gap.to_bits());
                if gap.is_finite() {
                    let recovered = if a.abs() >= b.abs() {
                        a - gap == b
                    } else {
                        gap + b == a
                    };
                    assert_eq!(exact_single_difference(x.into(), y.into()), recovered);
                }
            }
        }
    }

    #[test]
    fn check_all_controls_and_reject_changed_result() {
        for offset_ev in OFFSETS {
            for tolerance_mev in TOLERANCES {
                for order in Order::BOTH {
                    let settings = Settings {
                        offset_ev,
                        tolerance_mev,
                        order,
                    };
                    verify(&Analysis::evaluate(settings).unwrap()).unwrap();
                    verify(&Analysis::from_csv(EXAMPLE_CSV, settings).unwrap()).unwrap();
                }
            }
        }
        let mut changed = Analysis::evaluate(Settings::default()).unwrap();
        changed.rows[100].round_first.error_mev += 1e-10;
        assert!(verify(&changed).is_err());
        let mut totals = Analysis::evaluate(Settings::default()).unwrap();
        totals.subtract_first.outside_tolerance += 1;
        assert!(verify(&totals).is_err());
    }
}
