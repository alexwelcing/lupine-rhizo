//! Reference lattice constants come from theta-function integrals evaluated to 22 digits, and for NaCl also
//! from Benson's sech² series, which involves no lattice splitting
//! (`replication/external-math/madelung_reference.py`).
use lupine_atomistic::ewald::{
    check_split, ewald_sum, ewald_sum_with_split, madelung_potential_v, EwaldError, EwaldSplit,
    COULOMB_EV_A,
};
use lupine_atomistic::PeriodicCell;

const NACL: f64 = 1.747_564_594_633_182_2; // per nearest-neighbour distance
const CSCL: f64 = 1.762_674_773_070_988_4;
const ZINCBLENDE: f64 = 1.638_055_053_388_789_4;
const FLUORITE: f64 = 11.636_575_227_076_746; // per cubic lattice constant and CaF2 unit
const WIGNER: [(&str, f64); 3] = [
    ("sc", -2.837_297_479_480_619_5),
    ("bcc", -3.639_233_449_508_643_6),
    ("fcc", -4.584_862_074_113_801_7),
];

type V3 = [f64; 3];
type M3 = [V3; 3];

fn cell(rows: M3) -> PeriodicCell {
    PeriodicCell::from_row_major_f64(&std::array::from_fn(|i| rows[i / 3][i % 3]), 0b111)
}

fn cubic(a: f64) -> M3 {
    [[a, 0.0, 0.0], [0.0, a, 0.0], [0.0, 0.0, a]]
}

fn combine(c: V3, v: &M3) -> V3 {
    std::array::from_fn(|k| c[0] * v[0][k] + c[1] * v[1][k] + c[2] * v[2][k])
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A skewed cell with `n` ions at least 1.4 Å apart. The charges sum to `net`.
    fn system(&mut self, n: usize, net: f64) -> (M3, Vec<V3>, Vec<f64>) {
        let side = (28.0 * n as f64).cbrt();
        let rows = [
            [side * (0.9 + 0.3 * self.next()), 0.0, 0.0],
            [
                side * (0.7 * self.next() - 0.2),
                side * (0.9 + 0.3 * self.next()),
                0.0,
            ],
            [
                side * (0.8 * self.next() - 0.5),
                side * (0.8 * self.next() - 0.3),
                side * (0.9 + 0.3 * self.next()),
            ],
        ];
        let pcell = cell(rows);
        let mut positions: Vec<V3> = Vec::new();
        while positions.len() < n {
            let r = combine(std::array::from_fn(|_| 3.0 * self.next() - 1.0), &rows);
            let clear = |p: &V3| {
                pcell
                    .mic_delta_f64(*p, r)
                    .iter()
                    .map(|x| x * x)
                    .sum::<f64>()
                    > 1.96
            };
            if positions.iter().all(clear) {
                positions.push(r);
            }
        }
        let mut charges: Vec<f64> = (0..n).map(|_| 3.0 * self.next() - 1.5).collect();
        let excess = (charges.iter().sum::<f64>() - net) / n as f64;
        charges.iter_mut().for_each(|q| *q -= excess);
        (rows, positions, charges)
    }
}

/// Sites in units of a quarter of the cubic cell.
fn rocksalt() -> Vec<(V3, f64)> {
    let fcc = [
        [0.0, 0.0, 0.0],
        [0.0, 2.0, 2.0],
        [2.0, 0.0, 2.0],
        [2.0, 2.0, 0.0],
    ];
    fcc.iter()
        .map(|&r| (r, 1.0))
        .chain(fcc.iter().map(|&[x, y, z]| ([x + 2.0, y, z], -1.0)))
        .collect()
}

fn energy_of(a: f64, sites: &[(V3, f64)], tolerance: f64) -> f64 {
    let positions: Vec<V3> = sites.iter().map(|(r, _)| r.map(|x| 0.25 * a * x)).collect();
    let charges: Vec<f64> = sites.iter().map(|(_, q)| *q).collect();
    ewald_sum(&cell(cubic(a)), &positions, &charges, tolerance)
        .unwrap()
        .energy_ev
}

#[test]
fn reproduces_madelung_constants() {
    let a = 5.64;
    let close = |name: &str, got: f64, want: f64| {
        assert!(
            (got / want - 1.0).abs() < 2e-13,
            "{name}: {got:.16} against {want:.16}"
        );
    };
    let fcc = [
        [0.0, 0.0, 0.0],
        [0.0, 2.0, 2.0],
        [2.0, 0.0, 2.0],
        [2.0, 2.0, 0.0],
    ];
    let shifted = |s: f64, q: f64| fcc.map(|[x, y, z]| ([x + s, y + s, z + s], q));

    close(
        "NaCl",
        energy_of(a, &rocksalt(), 1e-12),
        -4.0 * NACL * COULOMB_EV_A / (0.5 * a),
    );
    let cscl = [([0.0; 3], 1.0), ([2.0; 3], -1.0)];
    close(
        "CsCl",
        energy_of(a, &cscl, 1e-12),
        -CSCL * COULOMB_EV_A / (0.75_f64.sqrt() * a),
    );
    let zincblende = [shifted(0.0, 1.0), shifted(1.0, -1.0)].concat();
    let bond = 3.0_f64.sqrt() / 4.0 * a;
    close(
        "ZnS",
        energy_of(a, &zincblende, 1e-12),
        -4.0 * ZINCBLENDE * COULOMB_EV_A / bond,
    );
    let fluorite = [shifted(0.0, 2.0), shifted(1.0, -1.0), shifted(3.0, -1.0)].concat();
    close(
        "CaF2",
        energy_of(a, &fluorite, 1e-12),
        -4.0 * FLUORITE * COULOMB_EV_A / a,
    );
}

#[test]
fn charged_cells_match_wigner_lattices_in_primitive_form() {
    let (a, h) = (4.0, 2.0);
    let primitive = [
        cubic(a),
        [[-h, h, h], [h, -h, h], [h, h, -h]],
        [[0.0, h, h], [h, 0.0, h], [h, h, 0.0]],
    ];
    for ((name, want), rows) in WIGNER.iter().zip(primitive) {
        let got = madelung_potential_v(&cell(rows)).unwrap() * a / COULOMB_EV_A;
        assert!(
            (got / want - 1.0).abs() < 2e-12,
            "{name}: {got:.15} against {want:.15}"
        );
    }
}

#[test]
fn energy_does_not_depend_on_how_the_lattice_is_described() {
    // Rock salt as 8 ions in a cube, 2 ions in the primitive cell, and 2 ions in cells sheared by whole
    // lattice vectors. All describe the same crystal.
    let (a, h) = (5.64, 2.82);
    let per_pair = energy_of(a, &rocksalt(), 1e-11) / 4.0;
    let p: M3 = [[0.0, h, h], [h, 0.0, h], [h, h, 0.0]];
    for (m, n, k) in [(0.0, 0.0, 0.0), (1.0, -2.0, 0.0), (3.0, 1.0, -4.0)] {
        let rows = [p[0], combine([m, 1.0, 0.0], &p), combine([n, k, 1.0], &p)];
        // The second ion is also moved by several cells, which must not matter.
        let other = combine([2.0, -3.0, 1.0], &rows);
        let positions = [
            [0.3, -0.2, 0.1],
            [h + 0.3 + other[0], other[1] - 0.2, other[2] + 0.1],
        ];
        let got = ewald_sum(&cell(rows), &positions, &[1.0, -1.0], 1e-11).unwrap();
        assert!(
            (got.energy_ev - per_pair).abs() < 1e-10,
            "{} against {per_pair}",
            got.energy_ev
        );
        assert!(got.forces_ev_per_a.iter().flatten().all(|f| f.abs() < 1e-9));
    }
}

#[test]
fn a_supercell_has_the_energy_of_its_copies() {
    let (a, n) = (5.64, 3);
    let unit = energy_of(a, &rocksalt(), 1e-11);
    let mut positions = Vec::new();
    let mut charges = Vec::new();
    for c in 0..n * n * n {
        let at = [c / (n * n), c / n % n, c % n].map(|x| x as f64 * a);
        for (r, q) in rocksalt() {
            positions.push(std::array::from_fn(|k| at[k] + 0.25 * a * r[k]));
            charges.push(q);
        }
    }
    let (pcell, want) = (cell(cubic(n as f64 * a)), unit * (n * n * n) as f64);
    let planned = ewald_sum(&pcell, &positions, &charges, 1e-6).unwrap();
    // A short range of 5.5 Å gives three bins along each 16.9 Å axis.
    let split = EwaldSplit {
        alpha_per_a: 0.8,
        real_cutoff_a: 5.5,
        reciprocal_cutoff_per_a: 8.0,
    };
    let binned = ewald_sum_with_split(&pcell, &positions, &charges, split).unwrap();
    for sum in [planned, binned] {
        let allowed = sum.truncation_bound_ev + sum.rounding_estimate_ev + 1e-8;
        assert!(
            (sum.energy_ev - want).abs() <= allowed,
            "{} against {want}",
            sum.energy_ev
        );
        assert!(allowed < 1e-4, "{:?}", sum.split);
        assert!(sum.forces_ev_per_a.iter().flatten().all(|f| f.abs() < 1e-6));
    }
}

#[test]
fn forces_potentials_and_all_nine_virial_components_are_derivatives_of_the_energy() {
    let mut rng = Random(11);
    for net in [0.0, 1.7] {
        let (rows, positions, charges) = rng.system(9, net);
        let energy =
            |rows: M3, r: &[V3], q: &[f64]| ewald_sum(&cell(rows), r, q, 1e-10).unwrap().energy_ev;
        let sum = ewald_sum(&cell(rows), &positions, &charges, 1e-10).unwrap();
        assert!((sum.net_charge_e - net).abs() < 1e-12);

        let h = 1e-4;
        for i in 0..positions.len() {
            for k in 0..3 {
                let at = |d: f64| {
                    let mut r = positions.clone();
                    r[i][k] += d;
                    energy(rows, &r, &charges)
                };
                let slope = (8.0 * (at(h) - at(-h)) - (at(2.0 * h) - at(-2.0 * h))) / (12.0 * h);
                assert!(
                    (sum.forces_ev_per_a[i][k] + slope).abs() < 1e-6,
                    "force {i},{k}"
                );
            }
            // dE/dq is the potential.
            let at = |d: f64| {
                let mut q = charges.clone();
                q[i] += d;
                energy(rows, &positions, &q)
            };
            let slope = (at(0.01) - at(-0.01)) / 0.02;
            assert!((sum.potentials_v[i] - slope).abs() < 1e-6, "potential {i}");
        }
        let half: f64 = sum
            .potentials_v
            .iter()
            .zip(&charges)
            .map(|(v, q)| 0.5 * v * q)
            .sum();
        assert!((half - sum.energy_ev).abs() < 1e-10);
        for k in 0..3 {
            assert!(sum.forces_ev_per_a.iter().map(|f| f[k]).sum::<f64>().abs() < 1e-10);
        }

        for a in 0..3 {
            for b in 0..3 {
                let at = |e: f64| {
                    let strain = |v: V3| {
                        let mut out = v;
                        out[a] += e * v[b];
                        out
                    };
                    let r: Vec<V3> = positions.iter().map(|&p| strain(p)).collect();
                    energy(rows.map(strain), &r, &charges)
                };
                let slope = (8.0 * (at(h) - at(-h)) - (at(2.0 * h) - at(-2.0 * h))) / (12.0 * h);
                assert!(
                    (sum.virial_ev[3 * a + b] + slope).abs() < 1e-5,
                    "virial {a},{b} net {net}"
                );
            }
        }
    }
}

#[test]
fn cutoff_errors_stay_within_their_bounds() {
    let mut rng = Random(5);
    let mut tightest = f64::INFINITY;
    for trial in 0..24 {
        let net = if trial % 3 == 0 { 2.0 } else { 0.0 };
        let (rows, positions, charges) = rng.system(4 + trial, net);
        let pcell = cell(rows);
        let exact = ewald_sum(&pcell, &positions, &charges, 1e-11).unwrap();
        for tolerance in [1.0, 1e-2, 1e-4, 1e-6] {
            let sum = ewald_sum(&pcell, &positions, &charges, tolerance).unwrap();
            assert!(sum.truncation_bound_ev <= tolerance * (1.0 + 1e-9));
            let error = (sum.energy_ev - exact.energy_ev).abs();
            assert!(
                error <= sum.truncation_bound_ev + 1e-10,
                "energy error {error:e} at {tolerance:e}"
            );
            tightest = tightest.min(sum.truncation_bound_ev / error);
            for (f, g) in sum.forces_ev_per_a.iter().zip(&exact.forces_ev_per_a) {
                let error = (0..3).map(|k| (f[k] - g[k]).powi(2)).sum::<f64>().sqrt();
                assert!(
                    error <= sum.force_truncation_bound_ev_per_a + 1e-9,
                    "force error {error:e}"
                );
            }
        }
    }
    println!("smallest ratio of bound to actual energy error: {tightest:.1}");
}

#[test]
fn bounds_report_cutoffs_that_are_too_short() {
    let (rows, positions, charges) = Random(3).system(12, 0.0);
    let pcell = cell(rows);
    let exact = ewald_sum(&pcell, &positions, &charges, 1e-10).unwrap();
    let short = EwaldSplit {
        real_cutoff_a: 3.0,
        ..exact.split
    };
    let coarse = EwaldSplit {
        reciprocal_cutoff_per_a: 1.0,
        ..exact.split
    };
    for split in [short, coarse] {
        let sum = ewald_sum_with_split(&pcell, &positions, &charges, split).unwrap();
        let error = (sum.energy_ev - exact.energy_ev).abs();
        assert!(
            error > 1e-3 && error <= sum.truncation_bound_ev,
            "{error} {}",
            sum.truncation_bound_ev
        );
    }
}

#[test]
fn two_splits_agree_as_the_theorem_requires() {
    let mut rng = Random(23);
    for (n, net) in [(2, 0.0), (7, 0.0), (7, -3.0), (40, 0.0), (150, 1.0)] {
        let (rows, positions, charges) = rng.system(n, net);
        for tolerance in [1e-3, 1e-7] {
            let check = check_split(&cell(rows), &positions, &charges, tolerance).unwrap();
            assert!(check.passes(), "n={n} net={net}: {check:?}");
            assert!(check.allowed_ev < 2.1 * tolerance, "{check:?}");
        }
    }
}

#[test]
fn refuses_input_it_cannot_sum() {
    let (two, q) = ([[0.0; 3], [1.0, 1.0, 1.0]], [1.0, -1.0]);
    let good = cell(cubic(4.0));
    let slab =
        PeriodicCell::from_row_major_f64(&[4.0, 0.0, 0.0, 0.0, 4.0, 0.0, 0.0, 0.0, 9.0], 0b011);
    assert_eq!(
        ewald_sum(&slab, &two, &q, 1e-6).unwrap_err(),
        EwaldError::NotPeriodic
    );
    let flat = cell([[4.0, 0.0, 0.0], [0.0, 4.0, 0.0], [4.0, 4.0, 0.0]]);
    assert_eq!(
        ewald_sum(&flat, &two, &q, 1e-6).unwrap_err(),
        EwaldError::UnsupportedCell
    );
    assert_eq!(
        ewald_sum(&good, &two, &[1.0], 1e-6).unwrap_err(),
        EwaldError::InvalidInput
    );
    assert_eq!(
        ewald_sum(&good, &two, &[1.0, f64::NAN], 1e-6).unwrap_err(),
        EwaldError::InvalidInput
    );
    // The same site described one cell away.
    let same = [[0.5, 0.5, 0.5], [4.5, 0.5, -3.5]];
    assert_eq!(
        ewald_sum(&good, &same, &q, 1e-6).unwrap_err(),
        EwaldError::CoincidentIons
    );
    assert_eq!(
        ewald_sum(&good, &two, &q, 0.0).unwrap_err(),
        EwaldError::InvalidParameters
    );
}
