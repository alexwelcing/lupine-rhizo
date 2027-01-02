//! Rigid-ion force fields for ionic crystals and melts.
//!
//! Each ion carries a fixed point charge, summed over all periodic images by [`crate::ewald`], and each pair
//! of species has a short-range term
//!
//! ```text
//! v(r) = A exp(-B r) - C6/r⁶ - C8/r⁸,
//! ```
//!
//! which covers the Born–Mayer, Buckingham and Fumi–Tosi forms. Two things are added to it:
//!
//! - It is switched smoothly to zero over the last `switch_width_a` before `cutoff_a`.
//! - The dispersion terms win at very short range, where the ions would fall into each other. Below
//!   `core_a[1]` the pair is blended into the ZBL repulsion between nuclei, which takes over completely below
//!   `core_a[0]`. ZBL energies are measured from neutral atoms, not ions, so a constant is added that makes the
//!   two curves meet halfway. A model in which any pair could still collapse is refused when it is loaded.
//!
//! Energies and both first derivatives of the pair terms are continuous everywhere, and so is the curvature.

use crate::cell::PeriodicCell;
use crate::elements::{atomic_number_by_symbol, element_by_z, zbl_energy_and_deriv};
use crate::ewald::{ewald_sum, EwaldError, EwaldSum, COULOMB_EV_A};
use crate::images::Wrapped;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Schema of a rigid-ion model file.
pub const RIGID_ION_SCHEMA: &str = "dev.lupine.rigid-ion/v1";

/// Net charges smaller than this, in units of `e`, count as neutral.
const NEUTRAL_E: f64 = 1e-9;

/// Why a model could not be loaded or evaluated.
#[derive(Clone, Debug, PartialEq)]
pub enum RigidIonError {
    /// The model file is malformed, incomplete or unphysical.
    Model(String),
    /// The structure contains an element the model does not describe.
    UnknownSpecies(String),
    /// The cell has a net charge, in units of `e`.
    NotNeutral(f64),
    /// The electrostatic sum failed.
    Electrostatics(EwaldError),
}

impl fmt::Display for RigidIonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Model(why) => write!(f, "invalid rigid-ion model: {why}"),
            Self::UnknownSpecies(s) => write!(f, "the rigid-ion model has no parameters for {s}"),
            Self::NotNeutral(q) => write!(f, "the ions in the cell have a net charge of {q:+.6} e"),
            Self::Electrostatics(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for RigidIonError {}

impl From<EwaldError> for RigidIonError {
    fn from(e: EwaldError) -> Self {
        Self::Electrostatics(e)
    }
}

/// Short-range parameters for one pair of species.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairParameters {
    /// Element symbols, in either order.
    pub elements: [String; 2],
    pub a_ev: f64,
    pub b_per_a: f64,
    #[serde(default)]
    pub c6_ev_a6: f64,
    #[serde(default)]
    pub c8_ev_a8: f64,
    /// Distances where the nuclear repulsion takes over completely and where it starts to, in Å.
    pub core_a: [f64; 2],
}

/// A model file as written on disk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelFile {
    schema: String,
    name: String,
    source: String,
    charges_e: BTreeMap<String, f64>,
    pairs: Vec<PairParameters>,
    cutoff_a: f64,
    switch_width_a: f64,
}

/// A validated force field.
#[derive(Clone, Debug, PartialEq)]
pub struct RigidIonModel {
    name: String,
    source: String,
    species: Vec<u8>,
    charges: Vec<f64>,
    /// `pairs[a * species.len() + b]` for species indices `a` and `b`.
    pairs: Vec<Pair>,
    cutoff: f64,
    switch_width: f64,
}

/// Energy, derivatives and electrostatic error bounds of one structure.
#[derive(Clone, Debug, PartialEq)]
pub struct RigidIonSum {
    /// Total energy of one cell in eV, relative to ions at infinite separation.
    pub energy_ev: f64,
    /// Force on each ion in eV/Å.
    pub forces_ev_per_a: Vec<[f64; 3]>,
    /// Virial `-∂E/∂ε` in eV, row-major.
    pub virial_ev: [f64; 9],
    /// The electrostatic part, with its error bounds.
    pub electrostatics: EwaldSum,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pair {
    z: [u8; 2],
    /// Product of the charges times the Coulomb constant, in eV·Å.
    coulomb: f64,
    a: f64,
    b: f64,
    c6: f64,
    c8: f64,
    core: [f64; 2],
    /// Energy added to the nuclear repulsion, in eV.
    core_shift: f64,
}

/// Quintic step from 0 at `t = 0` to 1 at `t = 1` with two vanishing derivatives at both ends.
#[inline]
fn smoothstep(t: f64) -> (f64, f64) {
    let u = 1.0 - t;
    (
        t * t * t * (10.0 + t * (6.0 * t - 15.0)),
        30.0 * t * t * u * u,
    )
}

impl Pair {
    /// Nuclear repulsion minus the point-charge term that the lattice sum adds back.
    fn core(&self, r: f64) -> (f64, f64) {
        let (v, dv) = zbl_energy_and_deriv(r, self.z[0], self.z[1]);
        (
            v - self.coulomb / r + self.core_shift,
            dv + self.coulomb / (r * r),
        )
    }

    fn born_and_dispersion(&self, r: f64) -> (f64, f64) {
        let born = self.a * (-self.b * r).exp();
        let r2 = r * r;
        let r6 = r2 * r2 * r2;
        let (s6, s8) = (self.c6 / r6, self.c8 / (r6 * r2));
        (born - s6 - s8, -self.b * born + (6.0 * s6 + 8.0 * s8) / r)
    }

    /// Energy and slope of the short-range term, without the Coulomb energy of the pair.
    fn short_range(&self, r: f64, cutoff: f64, switch_width: f64) -> (f64, f64) {
        let [inner, outer] = self.core;
        if r <= inner {
            return self.core(r);
        }
        let (v, dv) = self.born_and_dispersion(r);
        if r < outer {
            let (w, dw) = self.core(r);
            let (s, ds) = smoothstep((r - inner) / (outer - inner));
            return (
                w + s * (v - w),
                dw + s * (dv - dw) + ds / (outer - inner) * (v - w),
            );
        }
        let start = cutoff - switch_width;
        if r > start {
            let (s, ds) = smoothstep((r - start) / switch_width);
            return ((1.0 - s) * v, (1.0 - s) * dv - ds / switch_width * v);
        }
        (v, dv)
    }
}

fn symbol(z: u8) -> String {
    element_by_z(z).map_or_else(|| format!("Z={z}"), |e| e.symbol.to_string())
}

impl RigidIonModel {
    /// Parse and check a model file.
    pub fn from_json(text: &str) -> Result<Self, RigidIonError> {
        let bad = |why: String| RigidIonError::Model(why);
        let file: ModelFile = serde_json::from_str(text).map_err(|e| bad(e.to_string()))?;
        if file.schema != RIGID_ION_SCHEMA {
            return Err(bad(format!("schema must be {RIGID_ION_SCHEMA}")));
        }
        if file.name.trim().is_empty() || file.source.trim().is_empty() {
            return Err(bad("name and source must not be empty".into()));
        }
        let finite = |x: f64| x.is_finite();
        if !(finite(file.cutoff_a)
            && file.switch_width_a > 0.0
            && file.cutoff_a > file.switch_width_a)
        {
            return Err(bad("need 0 < switch_width_a < cutoff_a".into()));
        }

        let element = |s: &str| {
            atomic_number_by_symbol(s)
                .filter(|&z| symbol(z) == s)
                .ok_or_else(|| bad(format!("unknown element {s:?}")))
        };
        let mut species = Vec::new();
        let mut charges = Vec::new();
        for (name, &q) in &file.charges_e {
            if !finite(q) {
                return Err(bad(format!("charge of {name} is not finite")));
            }
            species.push(element(name)?);
            charges.push(q);
        }
        let n = species.len();
        let mut pairs: Vec<Option<Pair>> = vec![None; n * n];
        for p in &file.pairs {
            let label = p.elements.join("-");
            let index = |s: &String| {
                file.charges_e
                    .keys()
                    .position(|k| k == s)
                    .ok_or_else(|| bad(format!("pair {label} names an element without a charge")))
            };
            let (i, j) = (index(&p.elements[0])?, index(&p.elements[1])?);
            let [inner, outer] = p.core_a;
            let positive = [p.a_ev, p.b_per_a, p.c6_ev_a6, p.c8_ev_a8, inner, outer]
                .iter()
                .all(|&x| finite(x) && x >= 0.0);
            if !positive
                || p.b_per_a == 0.0
                || inner == 0.0
                || inner >= outer
                || outer >= file.cutoff_a - file.switch_width_a
            {
                return Err(bad(format!("parameters of pair {label} are out of range")));
            }
            let mut pair = Pair {
                z: [species[i], species[j]],
                coulomb: COULOMB_EV_A * charges[i] * charges[j],
                a: p.a_ev,
                b: p.b_per_a,
                c6: p.c6_ev_a6,
                c8: p.c8_ev_a8,
                core: p.core_a,
                core_shift: 0.0,
            };
            let middle = 0.5 * (inner + outer);
            pair.core_shift = pair.born_and_dispersion(middle).0 - pair.core(middle).0;
            if pairs[i * n + j].is_some() {
                return Err(bad(format!("pair {label} is given twice")));
            }
            // The force must stay repulsive all the way in, or ions could fall into each other.
            let attracts = (1..=2000)
                .map(|k| outer * f64::from(k) / 2000.0)
                .find(|&r| {
                    let slope = pair.short_range(r, file.cutoff_a, file.switch_width_a).1;
                    slope - pair.coulomb / (r * r) >= 0.0
                });
            if let Some(r) = attracts {
                return Err(bad(format!(
                    "pair {label} attracts at {r:.3} A, inside its core; raise core_a"
                )));
            }
            pairs[i * n + j] = Some(pair);
            pairs[j * n + i] = Some(pair);
        }
        let missing = (0..n * n).find(|&k| pairs[k].is_none());
        if let Some(k) = missing {
            let (i, j) = (symbol(species[k / n]), symbol(species[k % n]));
            return Err(bad(format!("pair {i}-{j} is missing")));
        }
        if n == 0 {
            return Err(bad("charges_e is empty".into()));
        }
        Ok(Self {
            name: file.name,
            source: file.source,
            species,
            charges,
            pairs: pairs.into_iter().flatten().collect(),
            cutoff: file.cutoff_a,
            switch_width: file.switch_width_a,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Where the parameters were published.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Charge of an element in units of `e`, if the model describes it.
    pub fn charge_e(&self, z: u8) -> Option<f64> {
        self.index(z).ok().map(|i| self.charges[i])
    }

    fn index(&self, z: u8) -> Result<usize, RigidIonError> {
        self.species
            .iter()
            .position(|&s| s == z)
            .ok_or_else(|| RigidIonError::UnknownSpecies(symbol(z)))
    }

    /// Charge of every ion in a structure.
    pub fn charges_for(&self, atomic_numbers: &[u8]) -> Result<Vec<f64>, RigidIonError> {
        atomic_numbers
            .iter()
            .map(|&z| Ok(self.charges[self.index(z)?]))
            .collect()
    }

    /// Energy, forces and virial of a neutral, fully periodic structure.
    ///
    /// The electrostatic cutoffs change the energy of the cell by at most `tolerance_ev`.
    pub fn evaluate(
        &self,
        cell: &PeriodicCell,
        atomic_numbers: &[u8],
        positions: &[[f64; 3]],
        tolerance_ev: f64,
    ) -> Result<RigidIonSum, RigidIonError> {
        let kinds: Vec<usize> = atomic_numbers
            .iter()
            .map(|&z| self.index(z))
            .collect::<Result<_, _>>()?;
        let charges: Vec<f64> = kinds.iter().map(|&k| self.charges[k]).collect();
        let net: f64 = charges.iter().sum();
        if net.abs() > NEUTRAL_E {
            return Err(RigidIonError::NotNeutral(net));
        }
        // This also validates the cell and the positions.
        let electrostatics = ewald_sum(cell, positions, &charges, tolerance_ev)?;
        let ions = Wrapped::new(cell, positions).ok_or(EwaldError::UnsupportedCell)?;

        let mut energy = electrostatics.energy_ev;
        let mut forces = electrostatics.forces_ev_per_a.clone();
        let mut virial = electrostatics.virial_ev;
        ions.for_each_pair(self.cutoff, |i, j, dr, r2| {
            let r = r2.sqrt();
            let pair = &self.pairs[kinds[i] * self.species.len() + kinds[j]];
            let (v, dv) = pair.short_range(r, self.cutoff, self.switch_width);
            energy += v;
            let push = -dv / r;
            for a in 0..3 {
                forces[i][a] -= push * dr[a];
                forces[j][a] += push * dr[a];
                for b in 0..3 {
                    virial[3 * a + b] += dr[a] * push * dr[b];
                }
            }
        });
        Ok(RigidIonSum {
            energy_ev: energy,
            forces_ev_per_a: forces,
            virial_ev: virial,
            electrostatics,
        })
    }
}
