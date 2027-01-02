//! Electrostatics of point charges in a periodic cell of any shape (Ewald summation), with a bound on
//! the error of its own cutoffs.
//!
//! The energy of the ions and all their periodic images is split into a short-range sum over images, a
//! sum over reciprocal-lattice vectors, and two constants:
//!
//! ```text
//! E = k/2 Σ' q_i q_j erfc(α r)/r  +  (2πk/V) Σ_{k≠0} |S(k)|² exp(-k²/4α²)/k²
//!     - (kα/√π) Σ q_i²  -  πk/(2Vα²) (Σ q_i)²
//! ```
//!
//! The last term is the uniform background that neutralizes a charged cell. It is zero for a neutral one.
//! There is no surface term, which corresponds to a conducting surround.
//!
//! `lean-spec/OpenDistillationFactory/Materials/Theory/EwaldSplit.lean` proves that this total does not
//! depend on `α`, for every cell and every set of charges. Two evaluations with different `α` can therefore
//! differ only through their cutoffs and rounding, which is what [`check_split`] tests at run time.
//!
//! # How the cutoffs are bounded
//!
//! Let `d` be the closest distance between any two ions, images included. Balls of diameter `d` around them
//! do not overlap, so for a decreasing `g` the sum of `g` over everything farther than `r_c` from an ion is
//! at most
//!
//! ```text
//! (24/d³) [ g(r_c) (r_c² d + d³/12) + ∫_{r_c}^∞ g(u) (u + d/2)² du ].
//! ```
//!
//! That bounds the short-range remainder. For the reciprocal remainder, take any `β > α`. Beyond `k_c`,
//!
//! ```text
//! exp(-k²/4α²)/k²  ≤  exp(-k²/4β²) · exp(-(k_c²/4)(1/α² - 1/β²)) / k_c²,
//! ```
//!
//! and Poisson summation turns the remaining sum of `|S(k)|² exp(-k²/4β²)` over all `k` back into a sum of
//! Gaussians over the ions, which the same packing argument bounds. Both bounds grow with the number of
//! ions, not with its square. They cover the cutoffs, not floating-point rounding, which is estimated
//! separately.

use crate::cell::PeriodicCell;
use lupine_protocol::{BOHR_TO_ANGSTROM, HARTREE_TO_EV};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;
use std::fmt;

/// `e²/(4πε₀)` in eV·Å.
pub const COULOMB_EV_A: f64 = HARTREE_TO_EV * BOHR_TO_ANGSTROM;

/// Separations up to this length are resolved exactly when bounding the cutoffs. Ions farther apart are
/// treated as being this far apart, which only loosens the bound.
const SEPARATION_PROBE_A: f64 = 3.0;

/// Cost of one short-range pair relative to one ion in one reciprocal vector. It affects speed only.
const PAIR_COST_RATIO: f64 = 20.0;

/// Refuse requests that would need more than this many reciprocal vectors or image cells.
const MAX_LATTICE_TERMS: f64 = 4.0e6;

/// Why an electrostatic sum could not be evaluated.
#[derive(Clone, Debug, PartialEq)]
pub enum EwaldError {
    /// All three directions must be periodic.
    NotPeriodic,
    /// The cell is singular or too distorted to search.
    UnsupportedCell,
    /// Empty input, different numbers of positions and charges, or a value that is not finite.
    InvalidInput,
    /// Two ions share a position, so their energy is infinite.
    CoincidentIons,
    /// The tolerance or splitting parameters are out of range.
    InvalidParameters,
}

impl fmt::Display for EwaldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotPeriodic => {
                "electrostatics needs a cell that is periodic in all three directions"
            }
            Self::UnsupportedCell => "the cell is singular or too distorted for a lattice sum",
            Self::InvalidInput => {
                "positions and charges must be finite, non-empty and of equal length"
            }
            Self::CoincidentIons => "two ions occupy the same position",
            Self::InvalidParameters => "the tolerance or splitting parameters are out of range",
        })
    }
}

impl std::error::Error for EwaldError {}

/// Splitting parameter and the two cutoffs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EwaldSplit {
    /// Splitting parameter `α` in 1/Å.
    pub alpha_per_a: f64,
    /// Cutoff `r_c` of the short-range sum in Å.
    pub real_cutoff_a: f64,
    /// Cutoff `k_c` of the reciprocal sum in 1/Å. Wave vectors include the factor 2π.
    pub reciprocal_cutoff_per_a: f64,
}

/// Energy, derivatives and error bounds of a periodic set of point charges.
#[derive(Clone, Debug, PartialEq)]
pub struct EwaldSum {
    /// Electrostatic energy of one cell in eV.
    pub energy_ev: f64,
    /// Force on each ion in eV/Å.
    pub forces_ev_per_a: Vec<[f64; 3]>,
    /// Electrostatic potential at each ion, from every other ion and image, in volts.
    pub potentials_v: Vec<f64>,
    /// Virial `-∂E/∂ε` in eV, row-major. Same convention as the pair potentials.
    pub virial_ev: [f64; 9],
    /// Net charge of the cell in units of `e`.
    pub net_charge_e: f64,
    /// The split that was used.
    pub split: EwaldSplit,
    /// Number of short-range pairs summed.
    pub real_pairs: usize,
    /// Number of reciprocal vectors summed, counting `k` and `-k` once.
    pub reciprocal_vectors: usize,
    /// Upper bound on the energy error from both cutoffs, in eV.
    pub truncation_bound_ev: f64,
    /// Upper bound on the error of any one force from both cutoffs, in eV/Å.
    pub force_truncation_bound_ev_per_a: f64,
    /// Estimate of the accumulated rounding error in the energy, in eV.
    pub rounding_estimate_ev: f64,
}

/// Two evaluations with different splitting parameters.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SplitCheck {
    /// Absolute difference between the two energies in eV.
    pub difference_ev: f64,
    /// Largest difference that cutoffs and rounding can explain, in eV.
    pub allowed_ev: f64,
}

impl SplitCheck {
    /// The exact energies are equal, so a larger difference means a fault in the calculation.
    pub fn passes(&self) -> bool {
        self.difference_ev <= self.allowed_ev
    }
}

/// Neumaier's compensated sum.
#[derive(Clone, Copy, Default)]
struct Sum {
    total: f64,
    carry: f64,
}

impl Sum {
    #[inline]
    fn add(&mut self, x: f64) {
        let t = self.total + x;
        self.carry += if self.total.abs() >= x.abs() {
            (self.total - t) + x
        } else {
            (x - t) + self.total
        };
        self.total = t;
    }

    fn value(self) -> f64 {
        self.total + self.carry
    }
}

#[inline]
fn dot(u: [f64; 3], v: [f64; 3]) -> f64 {
    u[0] * v[0] + u[1] * v[1] + u[2] * v[2]
}

/// A validated system and the quantities that both bounds need.
struct System<'a> {
    cell: &'a PeriodicCell,
    /// Cell vectors.
    rows: [[f64; 3]; 3],
    /// Reciprocal vectors without the factor 2π, so that `rows[i] · dual[j]` is 1 or 0.
    dual: [[f64; 3]; 3],
    fractional: Vec<[f64; 3]>,
    wrapped: Vec<[f64; 3]>,
    charges: &'a [f64],
    net_charge: f64,
    absolute_charge: f64,
    largest_charge: f64,
    /// Lower bound on the distance between any two ions, images included.
    separation: f64,
}

impl<'a> System<'a> {
    fn new(
        cell: &'a PeriodicCell,
        positions: &[[f64; 3]],
        charges: &'a [f64],
    ) -> Result<Self, EwaldError> {
        if cell.pbc != [true; 3] {
            return Err(EwaldError::NotPeriodic);
        }
        if positions.is_empty()
            || positions.len() != charges.len()
            || !positions
                .iter()
                .flatten()
                .chain(charges)
                .all(|x| x.is_finite())
        {
            return Err(EwaldError::InvalidInput);
        }
        let inv = cell.h_inv.ok_or(EwaldError::UnsupportedCell)?;
        let translation = cell.shortest_lattice_translation_a();
        if !translation.is_finite() || translation <= 0.0 {
            return Err(EwaldError::UnsupportedCell);
        }

        let mut separation = translation.min(SEPARATION_PROBE_A);
        cell.for_each_pair_within_cutoff_f64(positions, SEPARATION_PROBE_A, |_, _, r, _, _| {
            separation = separation.min(r);
        });
        if separation < 1e-6 {
            return Err(EwaldError::CoincidentIons);
        }

        let rows = std::array::from_fn(|i| std::array::from_fn(|c| cell.h[3 * i + c]));
        let dual: [[f64; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|c| inv[3 * c + i]));
        let fractional: Vec<[f64; 3]> = positions
            .iter()
            .map(|&r| dual.map(|g| dot(r, g).rem_euclid(1.0)))
            .collect();
        let wrapped = fractional.iter().map(|&s| combine(s, &rows)).collect();
        Ok(Self {
            cell,
            rows,
            dual,
            fractional,
            wrapped,
            charges,
            net_charge: charges.iter().sum(),
            absolute_charge: charges.iter().map(|q| q.abs()).sum(),
            largest_charge: charges.iter().fold(0.0, |m, q| q.abs().max(m)),
            separation,
        })
    }

    /// Energy and force bounds for the short-range cutoff.
    fn real_bounds(&self, alpha: f64, rc: f64) -> (f64, f64) {
        let d = self.separation;
        let packing = 24.0 / (d * d * d);
        let shell = rc * rc * d + d * d * d / 12.0;
        let widen = (1.0 + 0.5 * d / rc).powi(2);
        let x = alpha * rc;
        let (erfc, gauss) = (libm::erfc(x), (-x * x).exp());

        // g(u) = erfc(αu)/u, and erfc(x) ≤ exp(-x²)/(√π x) gives ∫ u erfc(αu) du ≤ erfc(αr_c)/2α².
        let energy = packing * (erfc / rc * shell + widen * erfc / (2.0 * alpha * alpha));
        // g(u) = erfc(αu)/u² + (2α/√π) exp(-α²u²)/u.
        let slope = erfc / (rc * rc) + 2.0 * alpha / PI.sqrt() * gauss / rc;
        let force = packing * (slope * shell + widen * 2.0 * gauss / (alpha * PI.sqrt()));

        let pair = COULOMB_EV_A * self.largest_charge;
        (
            0.5 * pair * self.absolute_charge * energy,
            pair * self.largest_charge * force,
        )
    }

    /// Energy and force bounds for the reciprocal cutoff, using the best of several `β`.
    fn reciprocal_bounds(&self, alpha: f64, kc: f64) -> (f64, f64) {
        let d = self.separation;
        let mut best = (f64::INFINITY, f64::INFINITY);
        for ratio in [1.1, 1.2, 1.35, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 6.0, 10.0] {
            let beta = ratio * alpha;
            let x = beta * d;
            let gauss = (-x * x).exp();
            // Sum of exp(-β²r²) over the ions around any ion, itself included.
            let crowd = 1.0
                + 26.0 * gauss
                + 54.0 / (d * d * d)
                    * (d * gauss / (2.0 * beta * beta)
                        + PI.sqrt() * libm::erfc(x) / (4.0 * beta.powi(3)));
            let decay = (-0.25 * kc * kc * (1.0 / (alpha * alpha) - 1.0 / (beta * beta))).exp();
            let common = beta.powi(3) / PI.powf(1.5) * crowd * decay;
            let weighted = common * self.largest_charge * self.absolute_charge / (kc * kc);
            best.0 = f64::min(best.0, 2.0 * PI * COULOMB_EV_A * weighted);
            best.1 = f64::min(
                best.1,
                4.0 * PI * COULOMB_EV_A * self.largest_charge * (weighted * common).sqrt(),
            );
        }
        best
    }

    /// Smallest cutoffs for which each bound is at most half the tolerance.
    fn plan(&self, tolerance: f64, alpha: Option<f64>) -> Result<EwaldSplit, EwaldError> {
        if !tolerance.is_finite() || tolerance <= 0.0 {
            return Err(EwaldError::InvalidParameters);
        }
        let (n, v) = (self.charges.len() as f64, self.cell.volume_a3);
        let alpha =
            alpha.unwrap_or_else(|| PI.sqrt() * (PAIR_COST_RATIO * n / (v * v)).powf(1.0 / 6.0));
        let solve = |low: f64, bound: &dyn Fn(f64) -> f64| -> f64 {
            let (mut lo, mut hi) = (low, 2.0 * low);
            while bound(hi) > 0.5 * tolerance && hi < 1e6 * low {
                (lo, hi) = (hi, 2.0 * hi);
            }
            for _ in 0..40 {
                let mid = 0.5 * (lo + hi);
                if bound(mid) > 0.5 * tolerance {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            hi
        };
        Ok(EwaldSplit {
            alpha_per_a: alpha,
            real_cutoff_a: solve(0.5 / alpha, &|rc| self.real_bounds(alpha, rc).0),
            reciprocal_cutoff_per_a: solve(alpha, &|kc| self.reciprocal_bounds(alpha, kc).0),
        })
    }

    fn evaluate(&self, split: EwaldSplit) -> Result<EwaldSum, EwaldError> {
        let EwaldSplit {
            alpha_per_a: alpha,
            real_cutoff_a: rc,
            reciprocal_cutoff_per_a: kc,
        } = split;
        if ![alpha, rc, kc].iter().all(|x| x.is_finite() && *x > 0.0) {
            return Err(EwaldError::InvalidParameters);
        }
        let v = self.cell.volume_a3;
        let images: f64 = self
            .cell
            .perp_widths_a
            .iter()
            .map(|w| 2.0 * (rc / w).ceil() + 1.0)
            .product();
        let vectors = v * kc.powi(3) / (12.0 * PI * PI);
        if images > MAX_LATTICE_TERMS || vectors > MAX_LATTICE_TERMS {
            return Err(EwaldError::InvalidParameters);
        }

        let n = self.charges.len();
        let mut out = Accumulator {
            energy: Sum::default(),
            forces: vec![[0.0; 3]; n],
            potentials: vec![0.0; n],
            virial: [0.0; 9],
            rounding: 0.0,
        };
        let real_pairs = self.add_short_range(alpha, rc, &mut out);
        let reciprocal_vectors = self.add_reciprocal(alpha, kc, &mut out);

        // Each ion's own smeared charge, and the background of a charged cell.
        let own = -2.0 * alpha / PI.sqrt();
        let background = -PI * self.net_charge / (v * alpha * alpha);
        for (phi, &q) in out.potentials.iter_mut().zip(self.charges) {
            *phi += own * q + background;
            out.energy.add(0.5 * own * q * q);
            out.rounding += 2.0 * own.abs() * q * q;
        }
        let uniform = 0.5 * background * self.net_charge;
        out.energy.add(uniform);
        for a in 0..3 {
            out.virial[4 * a] += uniform;
        }

        let (real, reciprocal) = (
            self.real_bounds(alpha, rc),
            self.reciprocal_bounds(alpha, kc),
        );
        Ok(EwaldSum {
            energy_ev: COULOMB_EV_A * out.energy.value(),
            forces_ev_per_a: out
                .forces
                .iter()
                .map(|f| f.map(|x| COULOMB_EV_A * x))
                .collect(),
            potentials_v: out.potentials.iter().map(|x| COULOMB_EV_A * x).collect(),
            virial_ev: out.virial.map(|x| COULOMB_EV_A * x),
            net_charge_e: self.net_charge,
            split,
            real_pairs,
            reciprocal_vectors,
            truncation_bound_ev: real.0 + reciprocal.0,
            force_truncation_bound_ev_per_a: real.1 + reciprocal.1,
            rounding_estimate_ev: COULOMB_EV_A * 0.5 * f64::EPSILON * out.rounding,
        })
    }

    /// Short-range pairs over every image within `rc`, by linked bins that carry their own lattice shift.
    fn add_short_range(&self, alpha: f64, rc: f64, out: &mut Accumulator) -> usize {
        let n = self.charges.len();
        let most_bins = (n as f64).cbrt().ceil().max(1.0);
        let widths = self.cell.perp_widths_a;
        let bins: [i64; 3] = widths.map(|w| (w / rc).floor().clamp(1.0, most_bins) as i64);
        // Ions within rc lie at most this many bins apart along each axis.
        let reach: [i64; 3] = std::array::from_fn(|a| {
            (rc * (1.0 + 1e-12) * bins[a] as f64 / widths[a]).ceil() as i64
        });

        let index = |b: [i64; 3]| ((b[0] * bins[1] + b[1]) * bins[2] + b[2]) as usize;
        let mut members = vec![Vec::new(); (bins[0] * bins[1] * bins[2]) as usize];
        for (i, s) in self.fractional.iter().enumerate() {
            let b = std::array::from_fn(|a| ((s[a] * bins[a] as f64) as i64).min(bins[a] - 1));
            members[index(b)].push(i);
        }

        let (rc2, slope) = (rc * rc, 2.0 * alpha / PI.sqrt());
        let mut pairs = 0;
        for bx in 0..bins[0] {
            for by in 0..bins[1] {
                for bz in 0..bins[2] {
                    let here = &members[index([bx, by, bz])];
                    if here.is_empty() {
                        continue;
                    }
                    // Half of the offsets, so that each pair of images is met once.
                    for ox in 0..=reach[0] {
                        for oy in (if ox == 0 { 0 } else { -reach[1] })..=reach[1] {
                            for oz in (if ox == 0 && oy == 0 { 0 } else { -reach[2] })..=reach[2] {
                                let target = [bx + ox, by + oy, bz + oz];
                                let cell_shift: [f64; 3] =
                                    std::array::from_fn(|a| target[a].div_euclid(bins[a]) as f64);
                                let shift = combine(cell_shift, &self.rows);
                                let there = &members
                                    [index(std::array::from_fn(|a| target[a].rem_euclid(bins[a])))];
                                let same_bin = ox == 0 && oy == 0 && oz == 0;
                                for (at, &i) in here.iter().enumerate() {
                                    let (ri, qi) = (self.wrapped[i], self.charges[i]);
                                    let (mut phi_i, mut force_i) = (0.0, [0.0; 3]);
                                    for &j in &there[if same_bin { at + 1 } else { 0 }..] {
                                        let rj = self.wrapped[j];
                                        let dr: [f64; 3] =
                                            std::array::from_fn(|c| rj[c] - ri[c] + shift[c]);
                                        let r2 = dot(dr, dr);
                                        if r2 > rc2 {
                                            continue;
                                        }
                                        pairs += 1;
                                        let (r, qj) = (r2.sqrt(), self.charges[j]);
                                        let x = alpha * r;
                                        let phi = libm::erfc(x) / r;
                                        let pair = qi * qj * phi;
                                        out.energy.add(pair);
                                        out.rounding += pair.abs() * (4.0 + 4.0 * x * x);
                                        phi_i += qj * phi;
                                        out.potentials[j] += qi * phi;
                                        let push = qi * qj * (phi + slope * (-x * x).exp()) / r2;
                                        for c in 0..3 {
                                            force_i[c] -= push * dr[c];
                                            out.forces[j][c] += push * dr[c];
                                            for (e, &component) in dr.iter().enumerate() {
                                                out.virial[3 * c + e] += dr[c] * push * component;
                                            }
                                        }
                                    }
                                    out.potentials[i] += phi_i;
                                    for (f, add) in out.forces[i].iter_mut().zip(force_i) {
                                        *f += add;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        pairs
    }

    fn add_reciprocal(&self, alpha: f64, kc: f64, out: &mut Accumulator) -> usize {
        let n = self.charges.len();
        // k · (cell vector a) = 2π h_a, so |h_a| ≤ k_c |cell vector a| / 2π.
        let limit: [i64; 3] = self
            .rows
            .map(|a| (kc * dot(a, a).sqrt() / (2.0 * PI) * (1.0 + 1e-12)).floor() as i64);
        // exp(2πi h s) for every ion and every h from 0 to the limit, evaluated directly.
        let phases: [Vec<Vec<(f64, f64)>>; 3] = std::array::from_fn(|a| {
            (0..=limit[a])
                .map(|h| {
                    let turn = |s: &[f64; 3]| {
                        let (sin, cos) = (2.0 * PI * (h as f64 * s[a]).fract()).sin_cos();
                        (cos, sin)
                    };
                    self.fractional.iter().map(turn).collect()
                })
                .collect()
        });
        let phase = |a: usize, h: i64, i: usize| {
            let (cos, sin) = phases[a][h.unsigned_abs() as usize][i];
            (cos, if h < 0 { -sin } else { sin })
        };
        let times = |p: (f64, f64), q: (f64, f64)| (p.0 * q.0 - p.1 * q.1, p.0 * q.1 + p.1 * q.0);

        let (kc2, quarter) = (kc * kc, 0.25 / (alpha * alpha));
        // k and -k contribute equally and are visited once.
        let scale = 4.0 * PI / self.cell.volume_a3;
        let mut plane = vec![(0.0, 0.0); n];
        let mut wave = vec![(0.0, 0.0); n];
        let mut vectors = 0;
        for h in 0..=limit[0] {
            for k in (if h == 0 { 0 } else { -limit[1] })..=limit[1] {
                for (i, p) in plane.iter_mut().enumerate() {
                    *p = times(phase(0, h, i), phase(1, k, i));
                }
                for l in (if h == 0 && k == 0 { 1 } else { -limit[2] })..=limit[2] {
                    let kv =
                        combine([h as f64, k as f64, l as f64], &self.dual).map(|x| 2.0 * PI * x);
                    let k2 = dot(kv, kv);
                    if k2 > kc2 {
                        continue;
                    }
                    vectors += 1;
                    let (mut cos_sum, mut sin_sum) = (0.0, 0.0);
                    for (i, w) in wave.iter_mut().enumerate() {
                        *w = times(plane[i], phase(2, l, i));
                        cos_sum += self.charges[i] * w.0;
                        sin_sum += self.charges[i] * w.1;
                    }
                    let weight = scale * (-k2 * quarter).exp() / k2;
                    let power = cos_sum * cos_sum + sin_sum * sin_sum;
                    out.energy.add(weight * power);
                    let turns = (h.abs() + k.abs() + l.abs()) as f64;
                    out.rounding += weight
                        * (power * (4.0 + k2 * quarter)
                            + 2.0 * power.sqrt() * self.absolute_charge * (8.0 + 2.0 * PI * turns));
                    for (i, &(cos, sin)) in wave.iter().enumerate() {
                        out.potentials[i] += 2.0 * weight * (cos_sum * cos + sin_sum * sin);
                        let push = 2.0 * weight * self.charges[i] * (cos_sum * sin - sin_sum * cos);
                        for (f, component) in out.forces[i].iter_mut().zip(kv) {
                            *f += push * component;
                        }
                    }
                    let stretch = 2.0 * (1.0 / k2 + quarter);
                    for a in 0..3 {
                        out.virial[4 * a] += weight * power;
                        for b in 0..3 {
                            out.virial[3 * a + b] -= weight * power * stretch * kv[a] * kv[b];
                        }
                    }
                }
            }
        }
        vectors
    }
}

/// Running totals in units of `e²/Å`, before the Coulomb constant is applied.
struct Accumulator {
    energy: Sum,
    forces: Vec<[f64; 3]>,
    potentials: Vec<f64>,
    virial: [f64; 9],
    /// Sum of term sizes weighted by how many rounding units each may carry.
    rounding: f64,
}

/// `c[0] v[0] + c[1] v[1] + c[2] v[2]`.
#[inline]
fn combine(c: [f64; 3], v: &[[f64; 3]; 3]) -> [f64; 3] {
    std::array::from_fn(|a| c[0] * v[0][a] + c[1] * v[1][a] + c[2] * v[2][a])
}

/// Electrostatic energy, forces, potentials and virial of a periodic set of point charges.
///
/// The cutoffs are chosen so that they change the energy of the cell by at most `tolerance_ev`. Charges are
/// in units of `e` and positions in Å, wrapped or not.
pub fn ewald_sum(
    cell: &PeriodicCell,
    positions: &[[f64; 3]],
    charges: &[f64],
    tolerance_ev: f64,
) -> Result<EwaldSum, EwaldError> {
    let system = System::new(cell, positions, charges)?;
    system.evaluate(system.plan(tolerance_ev, None)?)
}

/// The same sum with a given split. The bounds in the result say how good the given cutoffs are.
pub fn ewald_sum_with_split(
    cell: &PeriodicCell,
    positions: &[[f64; 3]],
    charges: &[f64],
    split: EwaldSplit,
) -> Result<EwaldSum, EwaldError> {
    System::new(cell, positions, charges)?.evaluate(split)
}

/// Evaluate the energy twice, with splitting parameters a third apart, and compare.
pub fn check_split(
    cell: &PeriodicCell,
    positions: &[[f64; 3]],
    charges: &[f64],
    tolerance_ev: f64,
) -> Result<SplitCheck, EwaldError> {
    let system = System::new(cell, positions, charges)?;
    let first = system.evaluate(system.plan(tolerance_ev, None)?)?;
    let second =
        system.evaluate(system.plan(tolerance_ev, Some(1.35 * first.split.alpha_per_a))?)?;
    let allowance = |s: &EwaldSum| s.truncation_bound_ev + s.rounding_estimate_ev;
    Ok(SplitCheck {
        difference_ev: (first.energy_ev - second.energy_ev).abs(),
        allowed_ev: allowance(&first) + allowance(&second),
    })
}

/// Potential at a unit charge from its own periodic images and a neutralizing background, in volts.
///
/// It is negative. For a defect of charge `q` in a supercell, `-q² v / 2ε` is the leading (Makov–Payne)
/// finite-size correction to its energy in a medium of dielectric constant `ε`.
pub fn madelung_potential_v(cell: &PeriodicCell) -> Result<f64, EwaldError> {
    Ok(ewald_sum(cell, &[[0.0; 3]], &[1.0], 1e-10)?.potentials_v[0])
}
