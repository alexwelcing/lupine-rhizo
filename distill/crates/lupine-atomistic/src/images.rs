//! Search over pairs of ions within a cutoff that counts every periodic image.
//!
//! [`PeriodicCell::for_each_pair_within_cutoff_f64`] visits only the nearest image of each pair. That is not
//! enough when the cutoff exceeds half the cell, where one pair of ions interacts through several images
//! and an ion interacts with its own.

use crate::cell::PeriodicCell;

#[inline]
pub(crate) fn dot(u: [f64; 3], v: [f64; 3]) -> f64 {
    u[0] * v[0] + u[1] * v[1] + u[2] * v[2]
}

/// `c[0] v[0] + c[1] v[1] + c[2] v[2]`.
#[inline]
pub(crate) fn combine(c: [f64; 3], v: &[[f64; 3]; 3]) -> [f64; 3] {
    std::array::from_fn(|a| c[0] * v[0][a] + c[1] * v[1][a] + c[2] * v[2][a])
}

/// Positions wrapped into a fully periodic cell.
pub(crate) struct Wrapped<'a> {
    pub cell: &'a PeriodicCell,
    /// Cell vectors.
    pub rows: [[f64; 3]; 3],
    /// Reciprocal vectors without the factor 2π, so that `rows[i] · dual[j]` is 1 or 0.
    pub dual: [[f64; 3]; 3],
    pub fractional: Vec<[f64; 3]>,
    cartesian: Vec<[f64; 3]>,
}

impl<'a> Wrapped<'a> {
    /// `None` if the cell is singular.
    pub fn new(cell: &'a PeriodicCell, positions: &[[f64; 3]]) -> Option<Self> {
        let inv = cell.h_inv?;
        let rows = std::array::from_fn(|i| std::array::from_fn(|c| cell.h[3 * i + c]));
        let dual: [[f64; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|c| inv[3 * c + i]));
        let fractional: Vec<[f64; 3]> = positions
            .iter()
            .map(|&r| dual.map(|g| dot(r, g).rem_euclid(1.0)))
            .collect();
        let cartesian = fractional.iter().map(|&s| combine(s, &rows)).collect();
        Some(Self {
            cell,
            rows,
            dual,
            fractional,
            cartesian,
        })
    }

    /// Number of image cells that a search to `cutoff` has to consider.
    pub fn image_cells(&self, cutoff: f64) -> f64 {
        let along = |w: &f64| 2.0 * (cutoff / w).ceil() + 1.0;
        self.cell.perp_widths_a.iter().map(along).product()
    }

    /// Call `visit(i, j, r_j - r_i, |r_j - r_i|²)` once for every pair of images within `cutoff`. `i` and `j`
    /// are equal when an ion meets its own image.
    pub fn for_each_pair(&self, cutoff: f64, mut visit: impl FnMut(usize, usize, [f64; 3], f64)) {
        let most_bins = (self.fractional.len() as f64).cbrt().ceil().max(1.0);
        let widths = self.cell.perp_widths_a;
        let bins: [i64; 3] = widths.map(|w| (w / cutoff).floor().clamp(1.0, most_bins) as i64);
        // Ions within the cutoff lie at most this many bins apart along each axis.
        let reach: [i64; 3] = std::array::from_fn(|a| {
            (cutoff * (1.0 + 1e-12) * bins[a] as f64 / widths[a]).ceil() as i64
        });
        let index = |b: [i64; 3]| ((b[0] * bins[1] + b[1]) * bins[2] + b[2]) as usize;
        let mut members = vec![Vec::new(); (bins[0] * bins[1] * bins[2]) as usize];
        for (i, s) in self.fractional.iter().enumerate() {
            let b = std::array::from_fn(|a| ((s[a] * bins[a] as f64) as i64).min(bins[a] - 1));
            members[index(b)].push(i);
        }

        let limit = cutoff * cutoff;
        for bin in (0..bins[0] * bins[1] * bins[2])
            .map(|b| [b / (bins[1] * bins[2]), b / bins[2] % bins[1], b % bins[2]])
        {
            let here = &members[index(bin)];
            if here.is_empty() {
                continue;
            }
            // Half of the offsets, so that each pair of images is met once.
            for ox in 0..=reach[0] {
                for oy in (if ox == 0 { 0 } else { -reach[1] })..=reach[1] {
                    for oz in (if ox == 0 && oy == 0 { 0 } else { -reach[2] })..=reach[2] {
                        let target = [bin[0] + ox, bin[1] + oy, bin[2] + oz];
                        let shift = combine(
                            std::array::from_fn(|a| target[a].div_euclid(bins[a]) as f64),
                            &self.rows,
                        );
                        let there =
                            &members[index(std::array::from_fn(|a| target[a].rem_euclid(bins[a])))];
                        let same_bin = ox == 0 && oy == 0 && oz == 0;
                        for (at, &i) in here.iter().enumerate() {
                            let ri = self.cartesian[i];
                            for &j in &there[if same_bin { at + 1 } else { 0 }..] {
                                let rj = self.cartesian[j];
                                let dr = std::array::from_fn(|c| rj[c] - ri[c] + shift[c]);
                                let r2 = dot(dr, dr);
                                if r2 <= limit {
                                    visit(i, j, dr, r2);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
