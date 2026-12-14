//! Numerical replay of the built-in study or a local table of energy pairs.
//!
//! The comparison is against subtraction of the *stored* binary64 values.
//! The field names retain units so the same records are useful outside the UI.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::{Arc, OnceLock};

pub const MAX_CSV: usize = 256 * 1024;
pub const MAX_PAIRS: usize = 2048;
pub const EXAMPLE_CSV: &[u8] = include_bytes!("../research/try.csv");

const CSV: &[u8] = include_bytes!("../research/halides.csv");
pub const DATA_SHA256: &str = "89f8483b44ee3d34fb1d0eecf53efc71ad9bceff766646ff8fa8ba68dfce953e";
const REFERENCE_OUTPUT_SHA256: &str =
    "61c30f7908af1404997063bf8bb7ef9e9b9c1f64bb76723da335d3f2a91e4fd7";
pub const DOI: &str = "https://doi.org/10.24435/materialscloud:6r-r1";
pub const LICENSE: &str = "https://creativecommons.org/licenses/by/4.0/";
pub const AUTHORS: &str = "Davide Tisi, Sergey Pozdnyakov and Michele Ceriotti";
pub const DATA_TITLE: &str = "Mechanistic study of mixed lithium halides solid state electrolytes";
pub const COUNT: usize = 1_238;
pub const EXAMPLE_FRAME: u32 = 1_402;
pub const TOLERANCES: [f64; 7] = [0.001, 0.5, 1.0, 1.5, 2.0, 3.0, 5.0];
pub const OFFSETS: [i32; 4] = [10_000, 0, -10_000, -100_000];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    #[default]
    RoundFirst,
    SubtractFirst,
}

impl Order {
    pub const BOTH: [Self; 2] = [Self::RoundFirst, Self::SubtractFirst];

    pub fn name(self) -> &'static str {
        match self {
            Self::RoundFirst => "Round first",
            Self::SubtractFirst => "Subtract first",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub order: Order,
    pub tolerance_mev: f64,
    pub offset_ev: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            order: Order::RoundFirst,
            tolerance_mev: 1.5,
            offset_ev: 0,
        }
    }
}

impl Settings {
    pub fn valid(self) -> bool {
        TOLERANCES.contains(&self.tolerance_mev) && OFFSETS.contains(&self.offset_ev)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Pair {
    pub formula: String,
    pub reference_id: u32,
    pub frame_id: u32,
    pub base_ev: f64,
    pub frame_ev: f64,
    pub retained: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Estimate {
    pub gap_mev: f64,
    pub error_mev: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Measurement {
    #[serde(flatten)]
    pub pair: Pair,
    pub reference_gap_mev: f64,
    pub round_first: Estimate,
    pub subtract_first: Estimate,
    pub subtraction_of_rounded_values_exact: bool,
}

impl Measurement {
    /// Test the original binary64 operands before converting the gap to meV.
    pub fn reference_is_exact(&self) -> bool {
        let (a, b) = (self.pair.frame_ev, self.pair.base_ev);
        if a.abs() >= b.abs() {
            a - (a - b) == b
        } else {
            (a - b) + b == a
        }
    }

    fn measure(pair: &Pair, offset_ev: i32, output: &mut Sha256) -> Self {
        let reference = pair.frame_ev - pair.base_ev;
        let shifted_frame = pair.frame_ev + f64::from(offset_ev);
        let shifted_base = pair.base_ev + f64::from(offset_ev);
        let rounded_frame = shifted_frame as f32;
        let rounded_base = shifted_base as f32;
        let round_first = rounded_frame - rounded_base;
        let subtract_first = (shifted_frame - shifted_base) as f32;
        // Hash the actual eV values before converting them to display units.
        // The independent PyTorch script uses struct.pack("<dff", ...) per row.
        output.update(reference.to_le_bytes());
        output.update(round_first.to_le_bytes());
        output.update(subtract_first.to_le_bytes());
        let estimate = |v: f32| Estimate {
            gap_mev: f64::from(v) * 1000.0,
            error_mev: (f64::from(v) - reference) * 1000.0,
        };
        Self {
            pair: pair.clone(),
            reference_gap_mev: reference * 1000.0,
            round_first: estimate(round_first),
            subtract_first: estimate(subtract_first),
            // Recover the smaller operand as in FastTwoSum. Comparing against
            // a binary64 difference alone misses losses like 2^64 - 1.
            subtraction_of_rounded_values_exact: if rounded_frame.abs() >= rounded_base.abs() {
                rounded_frame - round_first == rounded_base
            } else {
                round_first + rounded_base == rounded_frame
            },
        }
    }

    pub fn erased(&self, order: Order) -> bool {
        self.reference_gap_mev != 0.0 && self.estimate(order).gap_mev == 0.0
    }

    pub fn estimate(&self, order: Order) -> Estimate {
        match order {
            Order::RoundFirst => self.round_first,
            Order::SubtractFirst => self.subtract_first,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Summary {
    pub outside_tolerance: usize,
    pub max_abs_error_mev: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    pub input_csv: Option<Arc<str>>,
    pub settings: Settings,
    pub output_sha256: String,
    pub rows: Vec<Measurement>,
    pub round_first: Summary,
    pub subtract_first: Summary,
    pub exact_subtractions: usize,
    by_error: Vec<usize>,
}

impl Analysis {
    pub fn evaluate(settings: Settings) -> Result<Self, String> {
        Self::compute(pairs()?.iter(), settings, None)
    }

    pub fn local(&self) -> bool {
        self.input_csv.is_some()
    }

    pub fn reconfigure(&self, settings: Settings) -> Result<Self, String> {
        Self::compute(
            self.rows.iter().map(|m| &m.pair),
            settings,
            self.input_csv.clone(),
        )
    }

    /// Each row is one independent comparison. Do not infer composition, paths,
    /// units, shared reference frames, or an energy ordering from file order.
    pub fn from_csv(bytes: &[u8], settings: Settings) -> Result<Self, String> {
        if bytes == CSV {
            return Self::evaluate(settings);
        }
        let help = "Use base_ev,frame_ev or label,base_ev,frame_ev as the CSV header.";
        if bytes.len() > MAX_CSV {
            return Err("Select a CSV of up to 256 KiB.".into());
        }
        let text = std::str::from_utf8(bytes).map_err(|_| "Save the CSV as UTF-8.")?;
        if text.contains('\0') {
            return Err("The CSV contains a null character. Save as plain UTF-8.".into());
        }
        let mut reader = csv::ReaderBuilder::new()
            .trim(csv::Trim::All)
            .from_reader(bytes);
        let headers = reader.headers().map_err(|_| help)?;
        let labeled = headers.iter().eq(["label", "base_ev", "frame_ev"]);
        if !labeled && !headers.iter().eq(["base_ev", "frame_ev"]) {
            return Err(help.into());
        }
        let mut input = Vec::new();
        for (idx, item) in reader.records().enumerate() {
            let row = idx + 1;
            if row > MAX_PAIRS {
                return Err(format!("Select up to {MAX_PAIRS} energy pairs per CSV."));
            }
            let values =
                item.map_err(|_| format!("Data row {row} has the wrong column count. {help}"))?;
            let label = if labeled { &values[0] } else { "" };
            if label.chars().count() > 28
                || label.chars().any(|c| {
                    c.is_control() || matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                })
            {
                return Err(format!(
                    "Use a short label on data row {row} (up to 28 characters, no control characters)."
                ));
            }
            let energy = |i: usize| {
                let value = values[i]
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && (*v as f32).is_finite())
                    .filter(|v| {
                        *v != 0.0
                            || !values[i]
                                .split(['e', 'E'])
                                .next()
                                .unwrap_or_default()
                                .bytes()
                                .any(|b| matches!(b, b'1'..=b'9'))
                    });
                value.ok_or_else(|| {
                    format!(
                        "Data row {row} needs two finite energies in eV within the 32-bit range."
                    )
                })
            };
            let start = usize::from(labeled);
            let base_ev = energy(start)?;
            let frame_ev = energy(start + 1)?;
            if !((frame_ev - base_ev) as f32).is_finite()
                || !((frame_ev as f32) - (base_ev as f32)).is_finite()
            {
                return Err(format!(
                    "The gap in data row {row} exceeds the 32-bit range."
                ));
            }
            input.push(Pair {
                formula: label.to_string(),
                reference_id: 0,
                frame_id: row as u32,
                base_ev,
                frame_ev,
                retained: false,
            });
        }
        if input.is_empty() {
            return Err(format!("No energy pairs found. {help}"));
        }
        Self::compute(input.iter(), settings, Some(Arc::from(text)))
    }

    fn compute<'a>(
        pairs: impl Iterator<Item = &'a Pair>,
        settings: Settings,
        input_csv: Option<Arc<str>>,
    ) -> Result<Self, String> {
        if !settings.valid() {
            return Err("Unsupported tolerance or common offset.".into());
        }
        let mut output = Sha256::new();
        let rows: Vec<_> = pairs
            .map(|pair| Measurement::measure(pair, settings.offset_ev, &mut output))
            .collect();
        let summarize = |order| {
            let errors = rows.iter().map(|r| r.estimate(order).error_mev.abs());
            Summary {
                outside_tolerance: errors
                    .clone()
                    .filter(|error| *error > settings.tolerance_mev)
                    .count(),
                max_abs_error_mev: errors.fold(0.0, f64::max),
            }
        };
        let mut by_error: Vec<_> = (0..rows.len()).collect();
        by_error.sort_by(|a, b| {
            let error = |i: usize| rows[i].estimate(settings.order).error_mev.abs();
            error(*b).total_cmp(&error(*a))
        });
        Ok(Self {
            input_csv,
            settings,
            output_sha256: format!("{:x}", output.finalize()),
            round_first: summarize(Order::RoundFirst),
            subtract_first: summarize(Order::SubtractFirst),
            exact_subtractions: rows
                .iter()
                .filter(|r| r.subtraction_of_rounded_values_exact)
                .count(),
            rows,
            by_error,
        })
    }

    pub fn summary(&self, order: Order) -> Summary {
        match order {
            Order::RoundFirst => self.round_first,
            Order::SubtractFirst => self.subtract_first,
        }
    }

    pub fn index_of(&self, frame: u32) -> Option<usize> {
        self.rows.iter().position(|r| r.pair.frame_id == frame)
    }

    pub fn erased_count(&self, order: Order) -> usize {
        self.rows.iter().filter(|row| row.erased(order)).count()
    }

    pub fn next_erased(&self, current: usize) -> Option<usize> {
        let n = self.rows.len();
        (1..=n)
            .map(|i| (current + i) % n)
            .find(|&i| self.rows[i].erased(self.settings.order))
    }

    pub fn worst(&self) -> usize {
        self.by_error[0]
    }

    pub fn step(&self, index: usize, direction: isize) -> usize {
        let rank = self
            .by_error
            .iter()
            .position(|i| *i == index)
            .unwrap_or_default();
        let new_rank = (rank as isize + direction).rem_euclid(self.by_error.len() as isize);
        self.by_error[new_rank as usize]
    }

    pub fn reference_check(&self) -> Result<(), String> {
        if self.local()
            || self.settings != Settings::default()
            || self.output_sha256 != REFERENCE_OUTPUT_SHA256
            || self.rows.len() != COUNT
            || self.exact_subtractions != COUNT
            || self.erased_count(Order::RoundFirst) != 1
            || self.erased_count(Order::SubtractFirst) != 0
            || self.next_erased(0) != self.index_of(24)
            || self.round_first.outside_tolerance != 174
            || self.subtract_first.outside_tolerance != 0
            || (self.round_first.max_abs_error_mev - 6.4593808347).abs() > 1e-8
            || (self.subtract_first.max_abs_error_mev - 0.00178239134).abs() > 1e-9
            || self.rows[self.worst()].pair.frame_id != 1756
            || self.index_of(EXAMPLE_FRAME).is_none()
        {
            return Err("The bundled study disagrees with the reference observations.".into());
        }
        Ok(())
    }
}

fn pairs() -> Result<&'static [Pair], String> {
    static DATA: OnceLock<Result<Vec<Pair>, String>> = OnceLock::new();
    DATA.get_or_init(|| {
        if format!("{:x}", Sha256::digest(CSV)) != DATA_SHA256 {
            return Err("Embedded halides.csv failed its SHA-256 check.".into());
        }
        let pairs = csv::Reader::from_reader(CSV)
            .deserialize::<Pair>()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| format!("Cannot parse halide pairs: {err}"))?;
        if pairs.len() != COUNT
            || pairs.iter().any(|pair| {
                !pair.base_ev.is_finite()
                    || !pair.frame_ev.is_finite()
                    || pair.frame_ev <= pair.base_ev
                    || pair.frame_id == pair.reference_id
            })
        {
            return Err("Invalid energies or frame count in the embedded study.".into());
        }
        Ok(pairs)
    })
    .as_deref()
    .map_err(Clone::clone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agreement_with_a_rounded_reference_does_not_imply_exact_subtraction() {
        let input = b"base_ev,frame_ev\n1,18446744073709551616\n18446744073709551616,1\n-1,18446744073709551616\n0,18446744073709551616\n1,16777216\n1,33554432\n";
        let result = Analysis::from_csv(input, Settings::default()).unwrap();
        for row in &result.rows[..3] {
            assert_eq!(row.round_first.error_mev, 0.0);
            assert!(!row.reference_is_exact());
            assert!(!row.subtraction_of_rounded_values_exact);
        }
        assert!(result.rows[3..].iter().all(Measurement::reference_is_exact));
        assert!(result.rows[3].subtraction_of_rounded_values_exact);
        assert!(result.rows[4].subtraction_of_rounded_values_exact);
        assert!(!result.rows[5].subtraction_of_rounded_values_exact);
        assert_eq!(result.exact_subtractions, 2);
        crate::exact::verify(&result).unwrap();
    }

    #[test]
    fn imported_pairs_preserve_their_sign_and_can_defeat_both_orders() {
        let pairs = Analysis::from_csv(EXAMPLE_CSV, Settings::default()).unwrap();
        assert!(pairs.local());
        assert_eq!(pairs.rows.len(), 5);
        assert_eq!(pairs.round_first.outside_tolerance, 3);
        assert_eq!(pairs.subtract_first.outside_tolerance, 1);
        assert_eq!(pairs.exact_subtractions, 4);
        assert_eq!(pairs.rows[0].round_first.gap_mev, 0.0);
        assert_eq!(
            pairs.rows[0].reference_gap_mev,
            -pairs.rows[1].reference_gap_mev
        );
        assert_eq!(pairs.rows[2].reference_gap_mev, 500.0);
        assert_eq!(pairs.rows[3].reference_gap_mev, 0.0);
        assert_eq!(pairs.rows[4].subtract_first.error_mev, 3.90625);
        assert_eq!(pairs.rows[4].round_first, pairs.rows[4].subtract_first);
        assert!(pairs.reference_check().is_err());
    }

    #[test]
    fn a_nonzero_gap_can_disappear_even_within_tolerance() {
        let study = Analysis::evaluate(Settings::default()).unwrap();
        let erased = study.next_erased(0).unwrap();
        let row = &study.rows[erased];
        assert_eq!((row.pair.reference_id, row.pair.frame_id), (277, 24));
        assert!(row.erased(Order::RoundFirst));
        assert!(row.round_first.error_mev.abs() < 1.5);
        assert!(!row.erased(Order::SubtractFirst));
        assert_eq!(study.next_erased(erased), Some(erased));
        let local = Analysis::from_csv(EXAMPLE_CSV, Settings::default()).unwrap();
        assert_eq!(local.erased_count(Order::RoundFirst), 2);
        assert_eq!(local.next_erased(0), Some(1));
        assert_eq!(local.next_erased(1), Some(0));
        assert_eq!(local.erased_count(Order::SubtractFirst), 0);
        assert!(!local.rows[3].erased(Order::RoundFirst));
    }

    #[test]
    fn validate_local_rows_and_header() {
        let reference = Analysis::from_csv(CSV, Settings::default()).unwrap();
        reference.reference_check().unwrap();
        assert!(!reference.local());
        for bad in [
            "a,b\n1,2",
            "base_ev,frame_ev\n",
            "base_ev,frame_ev\n1,NaN",
            "base_ev,frame_ev\n,1",
            "base_ev,frame_ev\n-3e38,3e38",
            "base_ev,frame_ev\n1e39,1",
            "base_ev,frame_ev\n1e-400,1",
            "base_ev,frame_ev\n-inf,1",
            "base_ev,frame_ev\n0,0,1",
            "label,base_ev,frame_ev\n012345678901234567890123456789,1,1",
            "label,base_ev,frame_ev\nX\u{202e}eV,1,2",
        ] {
            assert!(
                Analysis::from_csv(bad.as_bytes(), Settings::default()).is_err(),
                "{bad:?}"
            );
        }
        for bad in [&[0xff][..], &[0_u8][..], &vec![65; MAX_CSV + 1]] {
            assert!(Analysis::from_csv(bad, Settings::default()).is_err());
        }
        let mut long = format!("base_ev,frame_ev\n{}", "1,2\n".repeat(MAX_PAIRS));
        let full = Analysis::from_csv(long.as_bytes(), Settings::default()).unwrap();
        assert_eq!(full.rows.len(), MAX_PAIRS);
        long.push_str("1,2\n");
        assert!(Analysis::from_csv(long.as_bytes(), Settings::default()).is_err());
    }

    #[test]
    fn independent_reference_and_frame_agree() {
        let analysis = Analysis::evaluate(Settings::default()).unwrap();
        analysis.reference_check().unwrap();
        let sample = &analysis.rows[analysis.index_of(EXAMPLE_FRAME).unwrap()];
        assert_eq!(sample.pair.reference_id, 120);
        assert_eq!(sample.round_first.gap_mev, 710.9375);
        assert!((sample.reference_gap_mev - 717.3666378949).abs() < 1e-9);
        assert!((sample.subtract_first.error_mev + 0.000002095476).abs() < 1e-11);
        assert_eq!(
            analysis.rows.iter().filter(|v| v.pair.retained).count(),
            963
        );
    }

    #[test]
    fn offset_changes_rounding_and_preserves_unshifted_comparison() {
        let original = Analysis::evaluate(Settings::default()).unwrap();
        for (offset_ev, expected) in [(10_000, 150), (0, 174), (-10_000, 191), (-100_000, 861)] {
            let shifted = Analysis::evaluate(Settings {
                offset_ev,
                ..Settings::default()
            })
            .unwrap();
            assert_eq!(shifted.round_first.outside_tolerance, expected);
            assert_eq!(shifted.subtract_first.outside_tolerance, 0);
            assert!(
                original
                    .rows
                    .iter()
                    .zip(&shifted.rows)
                    .all(|(a, b)| a.reference_gap_mev == b.reference_gap_mev)
            );
        }
    }

    #[test]
    fn all_points_are_reachable_without_a_mouse() {
        for order in Order::BOTH {
            let analysis = Analysis::evaluate(Settings {
                order,
                ..Settings::default()
            })
            .unwrap();
            let mut i = analysis.worst();
            let mut seen = std::collections::HashSet::new();
            for _ in 0..analysis.rows.len() {
                assert!(seen.insert(analysis.rows[i].pair.frame_id));
                let next = analysis.step(i, 1);
                assert_eq!(analysis.step(next, -1), i);
                i = next;
            }
            assert_eq!(i, analysis.worst());
        }
    }

    #[test]
    fn unrecognized_controls_rejected() {
        for v in [f64::NAN, f64::INFINITY, -1.0, 0.0, 1.50001] {
            assert!(
                Analysis::evaluate(Settings {
                    tolerance_mev: v,
                    ..Settings::default()
                })
                .is_err()
            );
        }
        assert!(
            Analysis::evaluate(Settings {
                offset_ev: i32::MAX,
                ..Settings::default()
            })
            .is_err()
        );
    }
}
