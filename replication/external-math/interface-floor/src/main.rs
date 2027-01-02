//! Interface area from our own mesher, compared with the least area any region of the same volume
//! can have in a cubic periodic cell (openai/math family 354, `unit_cubic_isoperimetric`):
//!
//!     A / L^2 >= min( (36 pi)^(1/3) v^(2/3), 2 sqrt(pi v), 2 ),   v = min(V, 1 - V)
//!
//! The mesh bounds a polyhedral region, so the theorem applies to it directly. The enclosed volume is
//! computed here from the same piecewise-linear field, independently of the mesh.
//!
//!     cargo run --release                        known shapes, random fields, a broken-mesh control
//!     cargo run --release -- traj_*.txt          frames written by lj.cpp
use lupine_atomistic::{
    extract_isosurface_marching_tetrahedra as extract, splat_atom_scalar_field, IsosurfaceMesh,
    PeriodicCell, TriclinicScalarGrid,
};
use std::f64::consts::PI;

/// The mesher's voxel decomposition, so that volume and area describe the same region.
const TETS: [[usize; 4]; 6] =
    [[0, 4, 6, 7], [0, 4, 5, 7], [0, 2, 6, 7], [0, 2, 3, 7], [0, 1, 5, 7], [0, 1, 3, 7]];

fn floor(v: f64) -> f64 {
    let v = v.min(1.0 - v).max(0.0);
    ((36.0 * PI).cbrt() * v.powf(2.0 / 3.0)).min(2.0 * (PI * v).sqrt()).min(2.0)
}

fn least_area_shape(v: f64) -> &'static str {
    match v.min(1.0 - v) {
        v if v <= 4.0 * PI / 81.0 => "ball",
        v if v <= 1.0 / PI => "tube",
        _ => "slab",
    }
}

fn area(mesh: &IsosurfaceMesh) -> f64 {
    let p = |i: u32| mesh.vertices[i as usize].map(f64::from);
    mesh.triangles
        .iter()
        .map(|t| {
            let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
            let u: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
            let w: [f64; 3] = std::array::from_fn(|k| c[k] - a[k]);
            let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
            0.5 * n.iter().map(|x| x * x).sum::<f64>().sqrt()
        })
        .sum()
}

/// Fraction of a tetrahedron where the linear interpolant of its corner values is positive.
fn positive_fraction(d: [f64; 4]) -> f64 {
    let (inside, outside): (Vec<f64>, Vec<f64>) = d.iter().partition(|x| **x > 0.0);
    let corner = |p: f64, others: &[f64]| others.iter().map(|q| p / (p - q)).product::<f64>();
    match inside.len() {
        0 => 0.0,
        4 => 1.0,
        1 => corner(inside[0], &outside),
        3 => 1.0 - corner(outside[0], &inside),
        // Two corners in (A, B), two out (C, E): the wedge splits into the tetrahedra
        // (A, AC, AE, B), (AC, AE, B, BC) and (AE, B, BC, BE), where XY is the cut point on edge XY.
        _ => {
            let (a, b, c, e) = (inside[0], inside[1], outside[0], outside[1]);
            let (ac, ae, bc, be) = (a / (a - c), a / (a - e), b / (b - c), b / (b - e));
            ac * ae + (1.0 - ac) * ae * bc + (1.0 - ae) * bc * be
        }
    }
}

fn volume_fraction(grid: &TriclinicScalarGrid, iso: f32) -> f64 {
    let [nx, ny, nz] = grid.dims;
    let mut sum = 0.0;
    for (x, y, z) in (0..nx - 1).flat_map(|x| (0..ny - 1).flat_map(move |y| (0..nz - 1).map(move |z| (x, y, z)))) {
        let at = |k: usize| f64::from(grid.get(x + (k >> 2 & 1), y + (k >> 1 & 1), z + (k & 1)) - iso);
        sum += TETS.iter().map(|t| positive_fraction(t.map(at))).sum::<f64>() / 6.0;
    }
    sum / ((nx - 1) * (ny - 1) * (nz - 1)) as f64
}

/// Observed shape, without reference to the theorem: the number of axes along which every slice
/// contains some of the region.
fn observed_shape(grid: &TriclinicScalarGrid, iso: f32) -> &'static str {
    let n = grid.dims[0] - 1;
    let spans = |axis: usize| {
        (0..n).all(|k| {
            (0..n * n).any(|q| {
                let (a, b) = (q / n, q % n);
                let [x, y, z] = [[k, a, b], [a, k, b], [a, b, k]][axis];
                grid.get(x, y, z) > iso
            })
        })
    };
    ["ball", "tube", "slab", "network"][(0..3).filter(|&a| spans(a)).count()]
}

fn cubic(l: f64) -> PeriodicCell {
    PeriodicCell::from_row_major_f64(&[l, 0.0, 0.0, 0.0, l, 0.0, 0.0, 0.0, l], 0b111)
}

fn sample(l: f64, n: usize, f: impl Fn([f64; 3]) -> f64) -> TriclinicScalarGrid {
    let at = |k: usize| (k % n) as f64 * l / n as f64;
    let d = n + 1;
    let values = (0..d * d * d).map(|i| f([at(i / (d * d)), at(i / d % d), at(i % d)]) as f32).collect();
    TriclinicScalarGrid { dims: [d; 3], values }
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
}

/// Worst disagreement of `positive_fraction` with sum_{d_i > 0} d_i^3 / prod_{j != i} (d_i - d_j).
fn volume_self_test(rng: &mut Random) -> f64 {
    let mut worst = 0.0_f64;
    for _ in 0..20_000 {
        let d: [f64; 4] = std::array::from_fn(|_| 2.0 * rng.next() - 1.0);
        let gap = (0..4).flat_map(|i| (0..i).map(move |j| (i, j))).map(|(i, j)| (d[i] - d[j]).abs());
        if gap.fold(f64::INFINITY, f64::min) < 1e-2 {
            continue; // the identity is ill-conditioned for nearly equal corners
        }
        let exact: f64 = (0..4)
            .filter(|&i| d[i] > 0.0)
            .map(|i| d[i].powi(3) / (0..4).filter(|&j| j != i).map(|j| d[i] - d[j]).product::<f64>())
            .sum();
        worst = worst.max((positive_fraction(d) - exact).abs());
    }
    worst
}

fn synthetic() {
    let mut rng = Random(7);
    println!("volume formula self-test, worst error: {:.1e}", volume_self_test(&mut rng));
    let (l, n) = (20.0_f64, 48);
    let cell = cubic(l);
    let centre = [19.3, 0.4, 10.1]; // every shape crosses the periodic faces
    let off = move |p: [f64; 3], k: usize| {
        let d = p[k] - centre[k];
        d - l * (d / l).round()
    };
    println!("\n{:<14}{:>8}{:>12}{:>10}{:>10}{:>9}", "shape", "V", "least area", "A/L^2", "floor", "ratio");
    let show = |name: String, grid: &TriclinicScalarGrid| {
        let (v, a) = (volume_fraction(grid, 0.0), area(&extract(&cell, grid, 0.0)) / (l * l));
        println!("{name:<14}{v:>8.4}{:>12}{a:>10.5}{:>10.5}{:>9.5}", least_area_shape(v), floor(v), a / floor(v));
    };
    for r in [4.0, 6.0, 7.5] {
        show(format!("ball R={r}"), &sample(l, n, |p| r - (0..3).map(|k| off(p, k).powi(2)).sum::<f64>().sqrt()));
    }
    for r in [4.6, 5.6, 6.2] {
        show(format!("tube R={r}"), &sample(l, n, |p| r - (1..3).map(|k| off(p, k).powi(2)).sum::<f64>().sqrt()));
    }
    for w in [7.0, 10.0] {
        show(format!("slab w={w}"), &sample(l, n, |p| 0.5 * w - off(p, 0).abs()));
    }

    let (mut regions, mut below, mut tightest) = (0, 0, f64::INFINITY);
    for _ in 0..1500 {
        let atoms = 1 + (12.0 * rng.next()) as usize;
        let pos: Vec<[f32; 3]> = (0..atoms).map(|_| std::array::from_fn(|_| (l * rng.next()) as f32)).collect();
        let weights: Vec<f32> = (0..atoms).map(|_| (0.3 + rng.next()) as f32).collect();
        let grid = splat_atom_scalar_field(&cell, &pos, &weights, [33; 3], (1.2 + 3.0 * rng.next()) as f32);
        let iso = (f64::from(grid.max_value()) * (0.05 + 0.9 * rng.next())) as f32;
        let v = volume_fraction(&grid, iso);
        if !(1e-4..=1.0 - 1e-4).contains(&v) {
            continue;
        }
        let ratio = area(&extract(&cell, &grid, iso)) / (l * l) / floor(v);
        regions += 1;
        below += usize::from(ratio < 1.0 - 1e-4);
        tightest = tightest.min(ratio);
    }
    println!("\nrandom fields: {regions} regions, {below} below the floor, tightest ratio {tightest:.5}");

    // Control: drop the layer of triangles next to one periodic face.
    let grid = sample(l, n, |p| 6.0 - (0..3).map(|k| off(p, k).powi(2)).sum::<f64>().sqrt());
    let mut mesh = extract(&cell, &grid, 0.0);
    let (edge, vertices) = ((l - 1.001 * l / n as f64) as f32, mesh.vertices.clone());
    mesh.triangles.retain(|t| t.iter().any(|&i| vertices[i as usize][0] <= edge));
    println!("mesh with a missing layer: ratio {:.5} (must be below 1)", area(&mesh) / (l * l) / floor(volume_fraction(&grid, 0.0)));
}

fn trajectory(path: &str) {
    const SMOOTHING: f64 = 1.0; // in LJ sigma
    const ISO: f32 = 0.40; // halfway between the liquid and vapour densities
    let weight = (1.0 / ((2.0 * PI).powf(1.5) * SMOOTHING.powi(3))) as f32;
    let text = std::fs::read_to_string(path).expect("trajectory");
    for frame in text.split("FRAME ").skip(1) {
        let mut lines = frame.lines();
        let head: Vec<f64> = lines.next().unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect();
        let pos: Vec<[f32; 3]> = lines
            .filter_map(|q| {
                let v: Vec<f32> = q.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                v.try_into().ok()
            })
            .collect();
        if head.len() != 4 || pos.len() != head[1] as usize {
            continue; // frame still being written
        }
        let (cell, l) = (cubic(head[2]), head[2]);
        let grid = splat_atom_scalar_field(&cell, &pos, &vec![weight; pos.len()], [49; 3], SMOOTHING as f32);
        let (v, a) = (volume_fraction(&grid, ISO), area(&extract(&cell, &grid, ISO)) / (l * l));
        println!(
            "{path:<20}{:>8}{:>7}{v:>8.4}{:>9.4}{a:>9.4}{:>8.4}{:>12}{:>10}",
            head[0] as u64, pos.len(), floor(v), a / floor(v), least_area_shape(v), observed_shape(&grid, ISO)
        );
    }
}

fn main() {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    if paths.is_empty() {
        return synthetic();
    }
    println!("{:<20}{:>8}{:>7}{:>8}{:>9}{:>9}{:>8}{:>12}{:>10}", "trajectory", "step", "atoms", "V", "floor", "A/L^2", "ratio", "least area", "observed");
    paths.iter().for_each(|p| trajectory(p));
}
