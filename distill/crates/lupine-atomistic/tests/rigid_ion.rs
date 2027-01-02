use lupine_atomistic::{PeriodicCell, RigidIonError, RigidIonModel};

const NACL: &str = include_str!("../models/nacl-fumi-tosi.json");
const LIF: &str = include_str!("../models/lif-born-mayer.json");

type V3 = [f64; 3];

fn cell(rows: [V3; 3]) -> PeriodicCell {
    PeriodicCell::from_row_major_f64(&std::array::from_fn(|i| rows[i / 3][i % 3]), 0b111)
}

/// Energy of one formula unit with the cation at the origin.
fn per_formula(model: &RigidIonModel, rows: [V3; 3], z: [u8; 2], anion: V3) -> f64 {
    let sum = model.evaluate(&cell(rows), &z, &[[0.0; 3], anion], 1e-9);
    sum.unwrap().energy_ev
}

/// Lattice constant of lowest energy, by golden-section search.
fn relaxed(energy: impl Fn(f64) -> f64, mut low: f64, mut high: f64) -> f64 {
    let g = 0.5 * (5f64.sqrt() - 1.0);
    while high - low > 1e-6 {
        let (a, b) = (high - g * (high - low), low + g * (high - low));
        if energy(a) < energy(b) {
            high = b;
        } else {
            low = a;
        }
    }
    0.5 * (low + high)
}

fn rocksalt(model: &RigidIonModel, z: [u8; 2], a: f64) -> f64 {
    let h = 0.5 * a;
    per_formula(model, [[0.0, h, h], [h, 0.0, h], [h, h, 0.0]], z, [h, h, h])
}

/// Zero-temperature lattice constants published for two versions of this potential (arXiv:1604.02084).
///
/// The paper does not say how it computed them. A separate direct summation gives the values found here, so
/// the CsCl ones are compared with a wider margin: 2.5116 and 2.5909 against the published 2.514 and 2.588.
#[test]
fn reproduces_published_lif_lattice_constants() {
    let modified = LIF.replace("401.319", "521.714");
    for (text, rocksalt_a, cscl_a) in [(LIF, 4.051, 2.514), (&modified, 4.206, 2.588)] {
        let model = RigidIonModel::from_json(text).unwrap();
        let b1 = relaxed(|a| rocksalt(&model, [3, 9], a), 3.6, 4.8);
        let b2 = relaxed(
            |a| {
                let rows = [[a, 0.0, 0.0], [0.0, a, 0.0], [0.0, 0.0, a]];
                per_formula(&model, rows, [3, 9], [0.5 * a; 3])
            },
            2.2,
            3.0,
        );
        assert!((b1 - rocksalt_a).abs() < 1e-3, "rock salt {b1}");
        assert!((b2 - cscl_a).abs() < 3e-3, "CsCl {b2}");
    }
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A skewed cell of eight ions, two of them pushed into the range where the nuclear core takes over.
fn crowded() -> ([V3; 3], Vec<u8>, Vec<V3>) {
    let rows = [[6.3, 0.0, 0.0], [1.4, 5.9, 0.0], [-0.9, 1.1, 6.1]];
    let mut random = Random(7);
    let (mut z, mut r) = (Vec::new(), Vec::new());
    for i in 0..8i32 {
        let s: V3 = std::array::from_fn(|a| 0.5 * f64::from(i >> a & 1) + 0.06 * random.next());
        z.push(if i.count_ones() % 2 == 0 { 11 } else { 17 });
        r.push(std::array::from_fn(|c| {
            (0..3).map(|a| s[a] * rows[a][c]).sum()
        }));
    }
    let toward: V3 = std::array::from_fn(|c| r[1][c] - r[0][c]);
    let length = toward.iter().map(|x| x * x).sum::<f64>().sqrt();
    r[1] = std::array::from_fn(|c| r[0][c] + 1.35 * toward[c] / length);
    (rows, z, r)
}

#[test]
fn forces_and_virial_are_derivatives_of_the_energy() {
    let model = RigidIonModel::from_json(NACL).unwrap();
    let (rows, z, r) = crowded();
    let at = |rows: [V3; 3], r: &[V3]| model.evaluate(&cell(rows), &z, r, 1e-10).unwrap();
    let sum = at(rows, &r);
    let h = 1e-4;
    let slope = |up: f64, down: f64| (up - down) / (2.0 * h);
    for i in 0..z.len() {
        for c in 0..3 {
            let moved = |by: f64| {
                let mut r = r.clone();
                r[i][c] += by;
                at(rows, &r).energy_ev
            };
            let want = -slope(moved(h), moved(-h));
            let got = sum.forces_ev_per_a[i][c];
            assert!(
                (got - want).abs() < 2e-5 * (1.0 + want.abs()),
                "{i} {c}: {got} {want}"
            );
        }
    }
    for a in 0..3 {
        for b in 0..3 {
            let strained = |by: f64| {
                let stretch = |v: V3| {
                    let mut out = v;
                    out[b] += by * v[a];
                    out
                };
                let r: Vec<V3> = r.iter().copied().map(stretch).collect();
                at(rows.map(stretch), &r).energy_ev
            };
            let want = -slope(strained(h), strained(-h));
            let got = sum.virial_ev[3 * a + b];
            assert!(
                (got - want).abs() < 2e-5 * (1.0 + want.abs()),
                "virial {a}{b}: {got} {want}"
            );
        }
    }
}

#[test]
fn a_primitive_cell_and_its_supercell_agree() {
    let model = RigidIonModel::from_json(NACL).unwrap();
    let a = 5.64;
    let small = rocksalt(&model, [11, 17], a);
    let (mut z, mut r) = (Vec::new(), Vec::new());
    for c in 0..216usize {
        let at = [c / 36, c / 6 % 6, c % 6];
        z.push(if (at[0] + at[1] + at[2]) % 2 == 0 {
            11
        } else {
            17
        });
        r.push(at.map(|x| x as f64 * 0.5 * a));
    }
    let rows = [
        [3.0 * a, 0.0, 0.0],
        [0.0, 3.0 * a, 0.0],
        [0.0, 0.0, 3.0 * a],
    ];
    let big = model.evaluate(&cell(rows), &z, &r, 1e-9).unwrap();
    assert!((big.energy_ev / 108.0 - small).abs() < 1e-9);
    assert!(big.forces_ev_per_a.iter().flatten().all(|f| f.abs() < 1e-9));
}

#[test]
fn refuses_models_and_structures_it_cannot_trust() {
    let model_error = |text: &str| match RigidIonModel::from_json(text) {
        Err(RigidIonError::Model(why)) => why,
        other => panic!("{other:?}"),
    };
    // Without a core, the dispersion terms pull the ions together.
    assert!(model_error(&NACL.replace("[1.0, 1.7]", "[0.1, 0.2]")).contains("attracts"));
    assert!(model_error(&NACL.replace("\"Na\", \"Na\"", "\"Na\", \"Cl\"")).contains("twice"));
    assert!(model_error(&NACL.replace("\"Na\", \"Na\"", "\"Na\", \"K\"")).contains("charge"));
    assert!(model_error(&NACL.replace("\"Na\"", "\"Xx\"")).contains("unknown element"));
    assert!(model_error(&NACL.replace("\"a_ev\": 424.097", "\"a_ev\": -1")).contains("range"));
    assert!(model_error(&NACL.replace("rigid-ion/v1", "rigid-ion/v2")).contains("schema"));
    let mut open: serde_json::Value = serde_json::from_str(NACL).unwrap();
    open["pairs"].as_array_mut().unwrap().remove(2);
    assert!(model_error(&open.to_string()).contains("Cl-Cl is missing"));

    let model = RigidIonModel::from_json(NACL).unwrap();
    let box_ = cell([[6.0, 0.0, 0.0], [0.0, 6.0, 0.0], [0.0, 0.0, 6.0]]);
    let pair = [[0.0; 3], [3.0, 0.0, 0.0]];
    assert_eq!(
        model.evaluate(&box_, &[11, 11], &pair, 1e-6),
        Err(RigidIonError::NotNeutral(2.0))
    );
    assert_eq!(
        model.evaluate(&box_, &[11, 9], &pair, 1e-6),
        Err(RigidIonError::UnknownSpecies("F".into()))
    );
    let open = PeriodicCell::from_row_major_f64(&[6.0, 0., 0., 0., 6.0, 0., 0., 0., 6.0], 0b011);
    assert!(model.evaluate(&open, &[11, 17], &pair, 1e-6).is_err());
}
