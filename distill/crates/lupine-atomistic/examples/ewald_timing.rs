//! Time one electrostatic evaluation (energy, forces, potentials, virial) of molten-like rock salt.
use lupine_atomistic::{ewald_sum, PeriodicCell};
use std::time::Instant;

fn main() {
    println!(
        "{:>6} {:>10} {:>8} {:>8} {:>10} {:>9} {:>10}",
        "ions", "tol (eV)", "alpha", "rc (A)", "pairs", "k", "ms"
    );
    for n in [2_usize, 3, 4, 6, 8] {
        let (a, side) = (5.64, n as f64 * 5.64);
        let cell =
            PeriodicCell::from_row_major_f64(&[side, 0.0, 0.0, 0.0, side, 0.0, 0.0, 0.0, side], 7);
        let (mut r, mut q) = (Vec::new(), Vec::new());
        for c in 0..(2 * n).pow(3) {
            let at = [c / (4 * n * n), c / (2 * n) % (2 * n), c % (2 * n)];
            let jitter = |k: usize| 0.15 * ((c * (k + 3)) as f64 * 12.9898).sin();
            r.push(std::array::from_fn(|k| at[k] as f64 * 0.5 * a + jitter(k)));
            q.push(if (at[0] + at[1] + at[2]) % 2 == 0 {
                1.0
            } else {
                -1.0
            });
        }
        for tolerance in [1e-3, 1e-6] {
            let t = Instant::now();
            let runs = if n < 6 { 5 } else { 1 };
            let mut last = None;
            for _ in 0..runs {
                last = Some(ewald_sum(&cell, &r, &q, tolerance).unwrap());
            }
            let ms = t.elapsed().as_secs_f64() * 1e3 / runs as f64;
            let s = last.unwrap();
            println!(
                "{:>6} {tolerance:>10.0e} {:>8.3} {:>8.2} {:>10} {:>9} {ms:>10.2}",
                q.len(),
                s.split.alpha_per_a,
                s.split.real_cutoff_a,
                s.real_pairs,
                s.reciprocal_vectors
            );
        }
    }
}
