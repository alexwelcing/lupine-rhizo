//! `O(N)` Wigner–Seitz defect occupancy analysis (vacancies, split interstitials / crowdions,
//! displaced shells) and adaptive Common Neighbor / Ackland–Jones local crystal phase
//! classification (`FCC`, `HCP`, `BCC`, `Icosahedral`, `DiamondTetra`, `Disordered`).

use crate::cell::PeriodicCell;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Fractional nearest-neighbor displacement threshold separating undisturbed bulk lattice sites
/// from relaxed defect-shell atoms (`d_mic > 0.35 * r_nn`).
pub const WIGNER_SEITZ_DISPLACED_SHELL_FRACTION: f64 = 0.35;

/// Wigner–Seitz occupancy role assigned to each atom in the current frame.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefectRole {
    BulkLattice = 0,
    DisplacedShell = 1,
    Interstitial = 2,
}

impl DefectRole {
    /// Numeric role discriminant (`0 = BulkLattice`, `1 = DisplacedShell`, `2 = Interstitial`).
    #[inline]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Human-readable label for UI legends and HUD badges.
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::BulkLattice => "Bulk Lattice",
            Self::DisplacedShell => "Displaced Shell",
            Self::Interstitial => "Interstitial",
        }
    }
}

/// Empty reference lattice site (`occupancy == 0`) identified by Wigner–Seitz analysis.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct VacancySite {
    pub site_index: usize,
    pub position: [f32; 3],
    pub ref_atomic_number: u8,
}

/// Complete per-frame Wigner–Seitz defect occupancy & displacement decomposition.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WignerSeitzResult {
    /// Per-current-atom defect role (`len == cur_pos.len()`).
    pub roles: Vec<DefectRole>,
    /// Index of the nearest reference lattice site for each current atom (`len == cur_pos.len()`,
    /// or `usize::MAX` if `ref_pos` is empty).
    pub nearest_site: Vec<usize>,
    /// Number of current atoms mapped to each reference site (`len == ref_pos.len()`).
    pub site_occupancy: Vec<u16>,
    /// All reference sites with `site_occupancy == 0`.
    pub vacancies: Vec<VacancySite>,
    /// Indices of all current atoms occupying multi-atom Wigner–Seitz cells (`occupancy >= 2`)
    /// or present when `ref_pos` is empty.
    pub interstitial_atoms: Vec<usize>,
}

/// Local crystallographic phase classified via adaptive Common Neighbor & bond-angle signatures.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrystalPhase {
    Fcc = 0,
    Hcp = 1,
    Bcc = 2,
    Icosahedral = 3,
    DiamondTetra = 4,
    Disordered = 5,
}

impl CrystalPhase {
    /// Numeric phase discriminant (`0=Fcc`, `1=Hcp`, `2=Bcc`, `3=Icosahedral`, `4=DiamondTetra`, `5=Disordered`).
    #[inline]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Short crystallographic phase label for HUD display.
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fcc => "FCC",
            Self::Hcp => "HCP",
            Self::Bcc => "BCC",
            Self::Icosahedral => "ICO",
            Self::DiamondTetra => "Diamond",
            Self::Disordered => "Disordered",
        }
    }
}

#[inline]
fn dot3(u: [f64; 3], v: [f64; 3]) -> f64 {
    u[0] * v[0] + u[1] * v[1] + u[2] * v[2]
}

#[inline]
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn pos_f64(p: [f32; 3]) -> [f64; 3] {
    [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]
}

#[inline]
fn is_finite3(p: [f64; 3]) -> bool {
    p[0].is_finite() && p[1].is_finite() && p[2].is_finite()
}

/// Affinely map reference sites into `cur_cell` along shared periodic axes so homogeneous thermal
/// expansion or affine shear strain does not introduce spurious global lattice drift, while open
/// Cartesian axes retain their exact reference coordinates.
fn map_reference_sites_to_current_cell(
    ref_cell: &PeriodicCell,
    ref_pos: &[[f32; 3]],
    cur_cell: &PeriodicCell,
) -> Vec<[f64; 3]> {
    let same_h = ref_cell
        .h
        .iter()
        .zip(cur_cell.h.iter())
        .all(|(&a, &b)| (a - b).abs() <= 1e-12);
    let shared_pbc = [
        ref_cell.pbc[0] && cur_cell.pbc[0],
        ref_cell.pbc[1] && cur_cell.pbc[1],
        ref_cell.pbc[2] && cur_cell.pbc[2],
    ];
    let any_shared_pbc = shared_pbc.iter().copied().any(|b| b);

    if same_h || !any_shared_pbc || ref_cell.h_inv.is_none() || cur_cell.h_inv.is_none() {
        return ref_pos.iter().copied().map(pos_f64).collect();
    }

    let Some(ref ref_inv) = ref_cell.h_inv else {
        return ref_pos.iter().copied().map(pos_f64).collect();
    };

    let va = if shared_pbc[0] {
        [cur_cell.h[0], cur_cell.h[1], cur_cell.h[2]]
    } else {
        [ref_cell.h[0], ref_cell.h[1], ref_cell.h[2]]
    };
    let vb = if shared_pbc[1] {
        [cur_cell.h[3], cur_cell.h[4], cur_cell.h[5]]
    } else {
        [ref_cell.h[3], ref_cell.h[4], ref_cell.h[5]]
    };
    let vc = if shared_pbc[2] {
        [cur_cell.h[6], cur_cell.h[7], cur_cell.h[8]]
    } else {
        [ref_cell.h[6], ref_cell.h[7], ref_cell.h[8]]
    };

    ref_pos
        .iter()
        .map(|&p| {
            let r = pos_f64(p);
            if !is_finite3(r) {
                return [0.0; 3];
            }
            let s0 = r[0] * ref_inv[0] + r[1] * ref_inv[3] + r[2] * ref_inv[6];
            let s1 = r[0] * ref_inv[1] + r[1] * ref_inv[4] + r[2] * ref_inv[7];
            let s2 = r[0] * ref_inv[2] + r[1] * ref_inv[5] + r[2] * ref_inv[8];
            [
                s0 * va[0] + s1 * vb[0] + s2 * vc[0],
                s0 * va[1] + s1 * vb[1] + s2 * vc[1],
                s0 * va[2] + s1 * vb[2] + s2 * vc[2],
            ]
        })
        .collect()
}

/// Exact `O(N)` perpendicular-slab spatial hash for point-to-nearest-site MIC queries on a
/// [`PeriodicCell`]. Certifies every nearest-neighbor query via the exact perpendicular-slab
/// lower bound $\|\Delta\mathbf{r}_{\mathrm{MIC}}\|_2 \ge k \cdot w_{\min}$ outside shell `[-k, k]^3`.
struct SiteSpatialIndex<'a> {
    cell: &'a PeriodicCell,
    sites: &'a [[f64; 3]],
    use_direct: bool,
    periodic_bins: [i32; 3],
    slab_widths: [f64; 3],
    min_bin_width: f64,
    head: HashMap<(i32, i32, i32), u32>,
    next: Vec<u32>,
}

impl<'a> SiteSpatialIndex<'a> {
    fn build(cell: &'a PeriodicCell, sites: &'a [[f64; 3]], query_count: usize) -> Self {
        let n = sites.len();
        let any_bad_perp = (0..3)
            .any(|axis| !cell.perp_widths_a[axis].is_finite() || cell.perp_widths_a[axis] <= 1e-6);
        if n == 0
            || n.saturating_mul(query_count.max(n)) <= 16_384
            || cell.h_inv.is_none()
            || any_bad_perp
        {
            return Self {
                cell,
                sites,
                use_direct: true,
                periodic_bins: [1; 3],
                slab_widths: [1.0; 3],
                min_bin_width: 1.0,
                head: HashMap::new(),
                next: Vec::new(),
            };
        }

        let Some(ref inv) = cell.h_inv else {
            unreachable!();
        };

        let eff_vol = effective_volume_f64(cell, sites);
        let target_bin = (1.15 * (eff_vol / (n as f64)).cbrt()).clamp(1.75, 16.0);

        let mut periodic_bins = [1_i32; 3];
        let mut slab_widths = [target_bin; 3];
        let mut any_periodic_lt_3 = false;
        for ((axis, pbin), swidth) in (0..3)
            .zip(periodic_bins.iter_mut())
            .zip(slab_widths.iter_mut())
        {
            if cell.pbc[axis] {
                let nb = (cell.perp_widths_a[axis] / target_bin).floor() as i64;
                let nb_i32 = nb.clamp(1, i64::from(i32::MAX / 8)) as i32;
                *pbin = nb_i32;
                if nb_i32 < 3 {
                    any_periodic_lt_3 = true;
                } else {
                    *swidth = cell.perp_widths_a[axis] / f64::from(nb_i32);
                }
            } else {
                *swidth = target_bin;
            }
        }

        if any_periodic_lt_3 {
            return Self {
                cell,
                sites,
                use_direct: true,
                periodic_bins: [1; 3],
                slab_widths: [1.0; 3],
                min_bin_width: 1.0,
                head: HashMap::new(),
                next: Vec::new(),
            };
        }

        let min_bin_width = slab_widths
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min)
            .max(1e-6);

        let mut head = HashMap::with_capacity(n);
        let mut next = vec![u32::MAX; n];
        for (idx, &r) in sites.iter().enumerate() {
            if !is_finite3(r) {
                continue;
            }
            let key = Self::bin_key_raw(cell, inv, &periodic_bins, &slab_widths, r);
            if let Some(prev) = head.insert(key, idx as u32) {
                next[idx] = prev;
            }
        }

        Self {
            cell,
            sites,
            use_direct: false,
            periodic_bins,
            slab_widths,
            min_bin_width,
            head,
            next,
        }
    }

    #[inline]
    fn bin_key_raw(
        cell: &PeriodicCell,
        inv: &[f64; 9],
        periodic_bins: &[i32; 3],
        slab_widths: &[f64; 3],
        r: [f64; 3],
    ) -> (i32, i32, i32) {
        let s = [
            r[0] * inv[0] + r[1] * inv[3] + r[2] * inv[6],
            r[0] * inv[1] + r[1] * inv[4] + r[2] * inv[7],
            r[0] * inv[2] + r[1] * inv[5] + r[2] * inv[8],
        ];
        let k0 = if cell.pbc[0] {
            let nb = periodic_bins[0];
            ((s[0].rem_euclid(1.0) * f64::from(nb)).floor() as i32).clamp(0, nb - 1)
        } else {
            ((s[0] * cell.perp_widths_a[0]) / slab_widths[0]).floor() as i32
        };
        let k1 = if cell.pbc[1] {
            let nb = periodic_bins[1];
            ((s[1].rem_euclid(1.0) * f64::from(nb)).floor() as i32).clamp(0, nb - 1)
        } else {
            ((s[1] * cell.perp_widths_a[1]) / slab_widths[1]).floor() as i32
        };
        let k2 = if cell.pbc[2] {
            let nb = periodic_bins[2];
            ((s[2].rem_euclid(1.0) * f64::from(nb)).floor() as i32).clamp(0, nb - 1)
        } else {
            ((s[2] * cell.perp_widths_a[2]) / slab_widths[2]).floor() as i32
        };
        (k0, k1, k2)
    }

    fn nearest_site(&self, query: [f64; 3], exclude_site: Option<usize>) -> (usize, f64) {
        if self.use_direct || !is_finite3(query) {
            return self.nearest_site_direct(query, exclude_site);
        }
        let Some(ref inv) = self.cell.h_inv else {
            return self.nearest_site_direct(query, exclude_site);
        };

        let center = Self::bin_key_raw(
            self.cell,
            inv,
            &self.periodic_bins,
            &self.slab_widths,
            query,
        );
        let mut best_idx = usize::MAX;
        let mut best_d2 = f64::INFINITY;

        // Expand shell radius `shell = 1, 2, ...` until `best_d <= shell * min_bin_width`.
        // For bulk/defect crystal atoms `shell = 1` (`3x3x3` bins) certifies optimality immediately.
        let max_shell = 6_i32;
        for shell in 1..=max_shell {
            let xs = self.shell_offsets(0, center.0, shell);
            let ys = self.shell_offsets(1, center.1, shell);
            let zs = self.shell_offsets(2, center.2, shell);

            for &(dx, nx) in &xs {
                for &(dy, ny) in &ys {
                    for &(dz, nz) in &zs {
                        // Visit only the newly exposed outer boundary of `[-shell, shell]^3` for `shell > 1`.
                        if shell > 1 && dx.abs() < shell && dy.abs() < shell && dz.abs() < shell {
                            continue;
                        }
                        let Some(&head_s) = self.head.get(&(nx, ny, nz)) else {
                            continue;
                        };
                        let mut cur = head_s;
                        while cur != u32::MAX {
                            let s = cur as usize;
                            if exclude_site != Some(s) {
                                let mic = self.cell.mic_delta_f64(self.sites[s], query);
                                let d2 = dot3(mic, mic);
                                if d2 + 1e-15 < best_d2
                                    || ((d2 - best_d2).abs() <= 1e-15 && s < best_idx)
                                {
                                    best_d2 = d2;
                                    best_idx = s;
                                }
                            }
                            cur = self.next[s];
                        }
                    }
                }
            }

            let certified_radius = f64::from(shell) * self.min_bin_width;
            if best_idx != usize::MAX && best_d2 <= certified_radius * certified_radius {
                return (best_idx, best_d2.sqrt());
            }
        }

        self.nearest_site_direct(query, exclude_site)
    }

    fn shell_offsets(&self, axis: usize, c: i32, shell: i32) -> Vec<(i32, i32)> {
        if self.cell.pbc[axis] {
            let nb = self.periodic_bins[axis];
            if 2 * shell + 1 >= nb {
                return (0..nb).map(|idx| (shell, idx)).collect();
            }
            (-shell..=shell)
                .map(|d| (d, (c + d).rem_euclid(nb)))
                .collect()
        } else {
            (-shell..=shell).map(|d| (d, c + d)).collect()
        }
    }

    fn nearest_site_direct(&self, query: [f64; 3], exclude_site: Option<usize>) -> (usize, f64) {
        let mut best_idx = usize::MAX;
        let mut best_d2 = f64::INFINITY;
        for (s, &site_pos) in self.sites.iter().enumerate() {
            if exclude_site == Some(s) {
                continue;
            }
            let mic = self.cell.mic_delta_f64(site_pos, query);
            let d2 = dot3(mic, mic);
            if d2 + 1e-15 < best_d2 || ((d2 - best_d2).abs() <= 1e-15 && s < best_idx) {
                best_d2 = d2;
                best_idx = s;
            }
        }
        (best_idx, best_d2.sqrt())
    }
}

fn effective_volume_f64(cell: &PeriodicCell, pts: &[[f64; 3]]) -> f64 {
    let mut min_c = [f64::INFINITY; 3];
    let mut max_c = [f64::NEG_INFINITY; 3];
    let mut count = 0_usize;
    for &p in pts {
        if is_finite3(p) {
            count += 1;
            for ((mn, mx), &coord) in min_c.iter_mut().zip(max_c.iter_mut()).zip(p.iter()) {
                *mn = mn.min(coord);
                *mx = mx.max(coord);
            }
        }
    }
    let bbox_vol = if count >= 2 {
        let dx = (max_c[0] - min_c[0]).max(2.0);
        let dy = (max_c[1] - min_c[1]).max(2.0);
        let dz = (max_c[2] - min_c[2]).max(2.0);
        dx * dy * dz
    } else {
        16.0
    };
    if cell.volume_a3 > 1e-6 {
        if cell.has_active_pbc() {
            cell.volume_a3
        } else {
            cell.volume_a3.min(bbox_vol)
        }
    } else {
        bbox_vol
    }
}

/// Perform `O(N)` Wigner–Seitz defect occupancy analysis between a reference crystal configuration
/// (`ref_cell`, `ref_z`, `ref_pos`) and a current configuration (`cur_cell`, `cur_pos`).
///
/// - Maps every current atom to its nearest reference lattice site under exact 27-image triclinic MIC.
/// - Detects **Vacancies** (`site_occupancy == 0`), **Split Interstitials / Crowdions**
///   (`site_occupancy >= 2`), and **Displaced Shell** atoms (`site_occupancy == 1` with MIC
///   displacement `> 0.35 * r_nn`).
/// - Gracefully supports `cur_pos.len() != ref_pos.len()` (e.g. deleted atoms, divacancies,
///   sputtered surfaces, or injected self-interstitials).
pub fn analyze_wigner_seitz(
    ref_cell: &PeriodicCell,
    ref_z: &[u8],
    ref_pos: &[[f32; 3]],
    cur_cell: &PeriodicCell,
    cur_pos: &[[f32; 3]],
) -> WignerSeitzResult {
    let n_ref = ref_pos.len();
    let n_cur = cur_pos.len();

    if n_ref == 0 {
        return WignerSeitzResult {
            roles: vec![DefectRole::Interstitial; n_cur],
            nearest_site: vec![usize::MAX; n_cur],
            site_occupancy: Vec::new(),
            vacancies: Vec::new(),
            interstitial_atoms: (0..n_cur).collect(),
        };
    }

    let mapped_sites = map_reference_sites_to_current_cell(ref_cell, ref_pos, cur_cell);

    if n_cur == 0 {
        let vacancies = mapped_sites
            .iter()
            .enumerate()
            .map(|(s, &p)| VacancySite {
                site_index: s,
                position: [p[0] as f32, p[1] as f32, p[2] as f32],
                ref_atomic_number: ref_z.get(s).copied().unwrap_or(0),
            })
            .collect();
        return WignerSeitzResult {
            roles: Vec::new(),
            nearest_site: Vec::new(),
            site_occupancy: vec![0; n_ref],
            vacancies,
            interstitial_atoms: Vec::new(),
        };
    }

    let index = SiteSpatialIndex::build(cur_cell, &mapped_sites, n_cur);

    // Estimate reference lattice nearest-neighbor distance `r_nn` via median of per-site 1NN distances.
    let r_nn = if n_ref >= 2 {
        let mut nn_dists: Vec<f64> = (0..n_ref)
            .map(|s| index.nearest_site(mapped_sites[s], Some(s)).1)
            .filter(|d| d.is_finite() && *d > 1e-9)
            .collect();
        if nn_dists.is_empty() {
            cur_cell.shortest_lattice_translation_a()
        } else {
            nn_dists.sort_by(|a, b| a.total_cmp(b));
            nn_dists[nn_dists.len() / 2]
        }
    } else {
        cur_cell.shortest_lattice_translation_a()
    }
    .max(1e-6);

    let shell_disp_threshold = WIGNER_SEITZ_DISPLACED_SHELL_FRACTION * r_nn;

    let mut nearest_site = Vec::with_capacity(n_cur);
    let mut site_dists = Vec::with_capacity(n_cur);
    let mut site_occupancy = vec![0_u16; n_ref];

    for &p_cur in cur_pos {
        let (site_idx, dist) = index.nearest_site(pos_f64(p_cur), None);
        let resolved_site = if site_idx < n_ref { site_idx } else { 0 };
        nearest_site.push(resolved_site);
        site_dists.push(dist);
        site_occupancy[resolved_site] = site_occupancy[resolved_site].saturating_add(1);
    }

    let vacancies: Vec<VacancySite> = site_occupancy
        .iter()
        .enumerate()
        .filter(|&(_, &occ)| occ == 0)
        .map(|(s, _)| {
            let p = mapped_sites[s];
            VacancySite {
                site_index: s,
                position: [p[0] as f32, p[1] as f32, p[2] as f32],
                ref_atomic_number: ref_z.get(s).copied().unwrap_or(0),
            }
        })
        .collect();

    let mut roles = Vec::with_capacity(n_cur);
    let mut interstitial_atoms = Vec::new();
    for (atom_idx, (&s, &dist)) in nearest_site.iter().zip(site_dists.iter()).enumerate() {
        if site_occupancy[s] >= 2 {
            roles.push(DefectRole::Interstitial);
            interstitial_atoms.push(atom_idx);
        } else if dist > shell_disp_threshold {
            roles.push(DefectRole::DisplacedShell);
        } else {
            roles.push(DefectRole::BulkLattice);
        }
    }

    WignerSeitzResult {
        roles,
        nearest_site,
        site_occupancy,
        vacancies,
        interstitial_atoms,
    }
}

// ---------------------------------------------------------------------------
// Adaptive Common Neighbor Analysis (a-CNA) & Bond-Angle Phase Classification
// ---------------------------------------------------------------------------

const MAX_LOCAL_NEIGHBORS: usize = 18;

#[derive(Clone, Copy, Debug)]
struct LocalNeighbor {
    dist: f64,
    vec: [f64; 3],
}

fn push_top_k_neighbor(list: &mut Vec<LocalNeighbor>, cand: LocalNeighbor) {
    if !cand.dist.is_finite() || cand.dist <= 1e-9 {
        return;
    }
    if list.len() == MAX_LOCAL_NEIGHBORS && cand.dist >= list[MAX_LOCAL_NEIGHBORS - 1].dist {
        return;
    }
    let pos = list.partition_point(|x| x.dist <= cand.dist);
    if list.len() < MAX_LOCAL_NEIGHBORS {
        list.insert(pos, cand);
    } else if pos < MAX_LOCAL_NEIGHBORS {
        list.pop();
        list.insert(pos, cand);
    }
}

/// Collect up to `MAX_LOCAL_NEIGHBORS` nearest 3D periodic neighbor displacement vectors around
/// every atom in `O(N)` expected time. Automatically expands multi-image lattice translations on
/// small crystallographic unit cells (`perp_widths_a < 2 * r_search`) so 1-atom primitive cells
/// and `2×2×2` BCC/FCC cells have their complete 14-neighbor coordination shells.
fn collect_local_neighbor_shells(
    cell: &PeriodicCell,
    positions: &[[f32; 3]],
) -> Vec<Vec<LocalNeighbor>> {
    let n = positions.len();
    let mut shells: Vec<Vec<LocalNeighbor>> = (0..n)
        .map(|_| Vec::with_capacity(MAX_LOCAL_NEIGHBORS))
        .collect();
    if n == 0 {
        return shells;
    }

    let pts64: Vec<[f64; 3]> = positions.iter().copied().map(pos_f64).collect();
    let eff_vol = effective_volume_f64(cell, &pts64);
    let l0 = (eff_vol / (n as f64)).cbrt();
    let r_search = (2.35 * l0).clamp(3.75, 13.0);

    let needs_multi_image = cell.has_active_pbc()
        && (0..3).any(|axis| cell.pbc[axis] && cell.perp_widths_a[axis] < 2.05 * r_search);

    if needs_multi_image {
        let va = [cell.h[0], cell.h[1], cell.h[2]];
        let vb = [cell.h[3], cell.h[4], cell.h[5]];
        let vc = [cell.h[6], cell.h[7], cell.h[8]];
        let m_rad = |axis: usize| -> i32 {
            if cell.pbc[axis] && cell.perp_widths_a[axis] > 1e-6 {
                ((r_search / cell.perp_widths_a[axis] + 0.5001).floor() as i32).clamp(1, 6)
            } else {
                0
            }
        };
        let m0 = m_rad(0);
        let m1 = m_rad(1);
        let m2 = m_rad(2);
        let r2_max = r_search * r_search;

        for (i, &pi) in pts64.iter().enumerate() {
            if !is_finite3(pi) {
                continue;
            }
            for (j, &pj) in pts64.iter().enumerate() {
                if !is_finite3(pj) {
                    continue;
                }
                let raw = sub3(pj, pi);
                let r_base = if let Some(ref inv) = cell.h_inv {
                    let s_raw = [
                        raw[0] * inv[0] + raw[1] * inv[3] + raw[2] * inv[6],
                        raw[0] * inv[1] + raw[1] * inv[4] + raw[2] * inv[7],
                        raw[0] * inv[2] + raw[1] * inv[5] + raw[2] * inv[8],
                    ];
                    let m0i = if cell.pbc[0] { -s_raw[0].round() } else { 0.0 };
                    let m1i = if cell.pbc[1] { -s_raw[1].round() } else { 0.0 };
                    let m2i = if cell.pbc[2] { -s_raw[2].round() } else { 0.0 };
                    [
                        raw[0] + m0i * va[0] + m1i * vb[0] + m2i * vc[0],
                        raw[1] + m0i * va[1] + m1i * vb[1] + m2i * vc[1],
                        raw[2] + m0i * va[2] + m1i * vb[2] + m2i * vc[2],
                    ]
                } else {
                    raw
                };
                for i0 in -m0..=m0 {
                    let f0 = f64::from(i0);
                    let base0 = [
                        r_base[0] + f0 * va[0],
                        r_base[1] + f0 * va[1],
                        r_base[2] + f0 * va[2],
                    ];
                    for i1 in -m1..=m1 {
                        let f1 = f64::from(i1);
                        let base1 = [
                            base0[0] + f1 * vb[0],
                            base0[1] + f1 * vb[1],
                            base0[2] + f1 * vb[2],
                        ];
                        for i2 in -m2..=m2 {
                            if i == j && i0 == 0 && i1 == 0 && i2 == 0 {
                                continue;
                            }
                            let f2 = f64::from(i2);
                            let v = [
                                base1[0] + f2 * vc[0],
                                base1[1] + f2 * vc[1],
                                base1[2] + f2 * vc[2],
                            ];
                            let d2 = dot3(v, v);
                            if d2 <= r2_max {
                                push_top_k_neighbor(
                                    &mut shells[i],
                                    LocalNeighbor {
                                        dist: d2.sqrt(),
                                        vec: v,
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }
        return shells;
    }

    if n < 2 {
        return shells;
    }

    cell.for_each_pair_within_cutoff(positions, r_search, |i, j, dist, mic, _crossed| {
        push_top_k_neighbor(&mut shells[i], LocalNeighbor { dist, vec: mic });
        push_top_k_neighbor(
            &mut shells[j],
            LocalNeighbor {
                dist,
                vec: [-mic[0], -mic[1], -mic[2]],
            },
        );
    });

    // Sparse pocket / multi-fragment fallback if median neighbor count was starved by large vacuum.
    if n >= 13 {
        let mut counts: Vec<usize> = shells.iter().map(Vec::len).collect();
        counts.sort_unstable();
        if counts[counts.len() / 2] < 12 {
            for s in &mut shells {
                s.clear();
            }
            let wide = (r_search * 2.0).max(8.0);
            cell.for_each_pair_within_cutoff(positions, wide, |i, j, dist, mic, _crossed| {
                push_top_k_neighbor(&mut shells[i], LocalNeighbor { dist, vec: mic });
                push_top_k_neighbor(
                    &mut shells[j],
                    LocalNeighbor {
                        dist,
                        vec: [-mic[0], -mic[1], -mic[2]],
                    },
                );
            });
        }
    }

    shells
}

/// Compute the maximum edge length of a vertex-simple path (allowing closure back to `start`
/// to count simple cycles `C_4 -> 4`, `C_5 -> 5`, `C_6 -> 6` per Honeycutt–Andersen / Stukowski CNA).
fn cna_longest_bond_chain(adj_masks: &[u16]) -> usize {
    fn dfs(start: usize, u: usize, visited: u16, depth: usize, adj: &[u16], best: &mut usize) {
        if depth > *best {
            *best = depth;
        }
        let mut mask = adj[u];
        while mask != 0 {
            let v = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            if v == start && depth >= 2 {
                if depth + 1 > *best {
                    *best = depth + 1;
                }
            } else if (visited & (1_u16 << v)) == 0 {
                dfs(start, v, visited | (1_u16 << v), depth + 1, adj, best);
            }
        }
    }

    let mut best = 0_usize;
    for (start, &mask) in adj_masks.iter().enumerate() {
        if mask != 0 {
            dfs(start, start, 1_u16 << start, 0, adj_masks, &mut best);
        }
    }
    best
}

/// Evaluate CNA `(n_cn, n_bond, n_chain)` triplets across the first `m_shell` neighbors using
/// neighbor-to-neighbor bond cutoff `r_cut`.
fn compute_cna_triplets(
    nbs: &[LocalNeighbor],
    m_shell: usize,
    r_cut: f64,
) -> Vec<(usize, usize, usize)> {
    let r2_cut = r_cut * r_cut;
    let mut pair_adj = [0_u16; MAX_LOCAL_NEIGHBORS];
    for (p, nb_p) in nbs.iter().take(m_shell).enumerate() {
        for (q, nb_q) in nbs.iter().take(m_shell).enumerate().skip(p + 1) {
            let dv = sub3(nb_p.vec, nb_q.vec);
            if dot3(dv, dv) <= r2_cut {
                pair_adj[p] |= 1_u16 << q;
                pair_adj[q] |= 1_u16 << p;
            }
        }
    }

    let mut triplets = Vec::with_capacity(m_shell);
    for &cn_mask in pair_adj.iter().take(m_shell) {
        let n_cn = cn_mask.count_ones() as usize;
        if n_cn == 0 {
            triplets.push((0, 0, 0));
            continue;
        }
        let mut cn_indices = [0_usize; MAX_LOCAL_NEIGHBORS];
        let mut count = 0_usize;
        let mut tmp = cn_mask;
        while tmp != 0 {
            cn_indices[count] = tmp.trailing_zeros() as usize;
            count += 1;
            tmp &= tmp - 1;
        }

        let mut sub_adj = vec![0_u16; count];
        let mut n_bond = 0_usize;
        for (a, &ia) in cn_indices.iter().take(count).enumerate() {
            for (b, &ib) in cn_indices.iter().take(count).enumerate().skip(a + 1) {
                if (pair_adj[ia] & (1_u16 << ib)) != 0 {
                    sub_adj[a] |= 1_u16 << b;
                    sub_adj[b] |= 1_u16 << a;
                    n_bond += 1;
                }
            }
        }
        let n_chain = if n_bond == 0 {
            0
        } else {
            cna_longest_bond_chain(&sub_adj)
        };
        triplets.push((n_cn, n_bond, n_chain));
    }
    triplets
}

fn classify_single_atom_phase(nbs: &[LocalNeighbor]) -> CrystalPhase {
    let k = nbs.len();
    if k < 4 {
        return CrystalPhase::Disordered;
    }

    // 1. 4-coordinated Tetrahedral / Diamond / Zincblende / Wurtzite / PS4 / SiO4 check:
    //    4 uniform first-shell bonds, clear radial gap before any 5th neighbor (ideal Diamond 2nd
    //    shell sits at `sqrt(8/3) * r_1 = 1.633 * r_1`), and all 6 bond angles near `109.47°`
    //    (`cos(theta) = -1/3`).
    let r_mean4 = 0.25 * (nbs[0].dist + nbs[1].dist + nbs[2].dist + nbs[3].dist);
    let shell4_uniform = nbs[3].dist <= 1.18 * nbs[0].dist;
    let shell4_isolated = k == 4 || nbs[4].dist >= 1.30 * r_mean4;
    if shell4_uniform && shell4_isolated {
        let mut all_in_tetra_band = true;
        let mut mean_abs_err = 0.0_f64;
        for (a, nb_a) in nbs.iter().take(4).enumerate() {
            for nb_b in nbs.iter().take(4).skip(a + 1) {
                let cos_th = (dot3(nb_a.vec, nb_b.vec) / (nb_a.dist * nb_b.dist)).clamp(-1.0, 1.0);
                if !(-0.62..=-0.05).contains(&cos_th) {
                    all_in_tetra_band = false;
                    break;
                }
                mean_abs_err += (cos_th - (-1.0 / 3.0)).abs();
            }
            if !all_in_tetra_band {
                break;
            }
        }
        if all_in_tetra_band && (mean_abs_err / 6.0) <= 0.16 {
            return CrystalPhase::DiamondTetra;
        }
    }

    // 2. Stukowski (2012) Adaptive CNA for 12-coordinated shells (FCC, HCP / stacking fault, ICO):
    let sqrt2 = std::f64::consts::SQRT_2;
    if k >= 12 {
        let r_bar12: f64 = nbs.iter().take(12).map(|x| x.dist).sum::<f64>() / 12.0;
        let r_cut12 = 0.5 * (1.0 + sqrt2) * r_bar12; // ~1.2071 * r_bar12
        let no_core_collapse12 = nbs[0].dist >= 0.75 * r_bar12;
        let shell12_bounded = nbs[11].dist <= r_cut12;
        let gap_after12 = k == 12 || nbs[12].dist > 1.12 * r_bar12;

        if no_core_collapse12 && shell12_bounded && gap_after12 {
            let triplets12 = compute_cna_triplets(nbs, 12, r_cut12);
            let mut n_421 = 0_usize;
            let mut n_422 = 0_usize;
            let mut n_555 = 0_usize;
            for &t in &triplets12 {
                match t {
                    (4, 2, 1) => n_421 += 1,
                    (4, 2, 2) => n_422 += 1,
                    (5, 5, 5) => n_555 += 1,
                    _ => {}
                }
            }
            if n_421 == 12 {
                return CrystalPhase::Fcc;
            }
            if n_421 == 6 && n_422 == 6 {
                return CrystalPhase::Hcp;
            }
            if n_555 == 12 {
                return CrystalPhase::Icosahedral;
            }
        }
    }

    // 3. Stukowski (2012) Adaptive CNA for 14-coordinated (`8 + 6`) BCC shell:
    if k >= 14 {
        let two_over_sqrt3 = 2.0 / 3.0_f64.sqrt();
        let sum_first8: f64 = nbs.iter().take(8).map(|x| two_over_sqrt3 * x.dist).sum();
        let sum_next6: f64 = nbs.iter().skip(8).take(6).map(|x| x.dist).sum();
        let a_bcc = (sum_first8 + sum_next6) / 14.0;
        let r_cut_bcc = 0.5 * (1.0 + sqrt2) * a_bcc;
        let r1_expected = 0.5 * 3.0_f64.sqrt() * a_bcc;
        let no_core_collapse14 = nbs[0].dist >= 0.75 * r1_expected;
        let shell14_bounded = nbs[13].dist <= r_cut_bcc;
        let gap_after14 = k == 14 || nbs[14].dist > r_cut_bcc;

        if no_core_collapse14 && shell14_bounded && gap_after14 {
            let triplets14 = compute_cna_triplets(nbs, 14, r_cut_bcc);
            let mut n_666 = 0_usize;
            let mut n_444 = 0_usize;
            for &t in &triplets14 {
                match t {
                    (6, 6, 6) => n_666 += 1,
                    (4, 4, 4) => n_444 += 1,
                    _ => {}
                }
            }
            if n_666 == 8 && n_444 == 6 {
                return CrystalPhase::Bcc;
            }
            if n_666 >= 6 && n_444 >= 4 && (n_666 + n_444) >= 11 {
                return CrystalPhase::Bcc;
            }
        }
    }

    // 4. Thermal / elastic-strain Ackland–Jones bond-angle + tolerant a-CNA fallback for 12-shell
    //    close-packed structures (strictly gated on clean 12-neighbor shell gap so vacancies and
    //    split dumbbells stay `Disordered`).
    if k >= 12 {
        let r_bar12: f64 = nbs.iter().take(12).map(|x| x.dist).sum::<f64>() / 12.0;
        let r_cut12 = 0.5 * (1.0 + sqrt2) * r_bar12;
        let clean_12_shell = nbs[0].dist >= 0.78 * r_bar12
            && nbs[11].dist <= 1.18 * r_bar12
            && (k == 12 || nbs[12].dist >= 1.22 * r_bar12);

        if clean_12_shell {
            let triplets12 = compute_cna_triplets(nbs, 12, r_cut12);
            let mut n_421 = 0_usize;
            let mut n_422 = 0_usize;
            let mut n_555 = 0_usize;
            for &t in &triplets12 {
                match t {
                    (4, 2, 1) => n_421 += 1,
                    (4, 2, 2) => n_422 += 1,
                    (5, 5, 5) => n_555 += 1,
                    _ => {}
                }
            }
            if n_555 >= 10 {
                return CrystalPhase::Icosahedral;
            }

            // Ackland–Jones inversion-pair count (`cos(theta) < -0.92`):
            // FCC has 6 antiparallel pairs (full centrosymmetry), HCP / stacking fault has 3
            // (basal plane centrosymmetric, ABAB out-of-plane mirror-symmetric), ICO has 6 with
            // zero 90° pairs (`|cos(theta)| < 0.15`).
            let mut n_antiparallel = 0_usize;
            let mut n_ortho = 0_usize;
            for (a, nb_a) in nbs.iter().take(12).enumerate() {
                for nb_b in nbs.iter().take(12).skip(a + 1) {
                    let c = (dot3(nb_a.vec, nb_b.vec) / (nb_a.dist * nb_b.dist)).clamp(-1.0, 1.0);
                    if c < -0.92 {
                        n_antiparallel += 1;
                    } else if c.abs() < 0.15 {
                        n_ortho += 1;
                    }
                }
            }

            if (n_421 + n_422) >= 9 {
                if n_422 >= 4 || (n_antiparallel <= 4 && n_422 >= 3) {
                    return CrystalPhase::Hcp;
                }
                if n_421 >= 9 && n_antiparallel >= 5 {
                    return CrystalPhase::Fcc;
                }
            }
            if n_antiparallel == 6 && n_ortho == 0 && n_555 >= 6 {
                return CrystalPhase::Icosahedral;
            }
            if n_antiparallel == 6 && n_ortho >= 10 && n_421 >= 8 {
                return CrystalPhase::Fcc;
            }
            if n_antiparallel == 3 && n_ortho >= 10 && (n_421 + n_422) >= 8 {
                return CrystalPhase::Hcp;
            }
        }
    }

    CrystalPhase::Disordered
}

/// Classify every atom's local crystal phase (`FCC`, `HCP`, `BCC`, `Icosahedral`, `DiamondTetra`,
/// or `Disordered`) using `O(N)` periodic spatial-hash neighbor shells, Stukowski (2012) adaptive
/// Common Neighbor Analysis, and Ackland–Jones bond-angle invariants.
pub fn classify_local_crystal_phase(
    cell: &PeriodicCell,
    positions: &[[f32; 3]],
) -> Vec<CrystalPhase> {
    let shells = collect_local_neighbor_shells(cell, positions);
    shells
        .iter()
        .map(|nbs| classify_single_atom_phase(nbs))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_fcc_cu_supercell(
        nx: usize,
        ny: usize,
        nz: usize,
        a: f32,
    ) -> (PeriodicCell, Vec<u8>, Vec<[f32; 3]>) {
        let cell = PeriodicCell::from_row_major_f32(
            &[
                (nx as f32) * a,
                0.0,
                0.0,
                0.0,
                (ny as f32) * a,
                0.0,
                0.0,
                0.0,
                (nz as f32) * a,
            ],
            0b111,
        );
        let basis = [
            [0.0_f32, 0.0, 0.0],
            [0.0, 0.5, 0.5],
            [0.5, 0.0, 0.5],
            [0.5, 0.5, 0.0],
        ];
        let mut pos = Vec::with_capacity(4 * nx * ny * nz);
        for ix in 0..nx {
            for iy in 0..ny {
                for iz in 0..nz {
                    for b in &basis {
                        pos.push([
                            (ix as f32 + b[0]) * a,
                            (iy as f32 + b[1]) * a,
                            (iz as f32 + b[2]) * a,
                        ]);
                    }
                }
            }
        }
        let z = vec![29_u8; pos.len()];
        (cell, z, pos)
    }

    fn build_hcp_ti_supercell(
        nx: usize,
        ny: usize,
        nz: usize,
    ) -> (PeriodicCell, Vec<u8>, Vec<[f32; 3]>) {
        // Alpha-Ti: a = 2.9508 A, c = 4.6855 A (non-ideal c/a = 1.5879 < 1.6330!)
        let a = 2.9508_f64;
        let c = 4.6855_f64;
        let s3_2 = 0.5 * 3.0_f64.sqrt();
        let va = [a, 0.0, 0.0];
        let vb = [0.5 * a, s3_2 * a, 0.0];
        let vc = [0.0, 0.0, c];
        let cell = PeriodicCell::from_row_major_f64(
            &[
                (nx as f64) * va[0],
                (nx as f64) * va[1],
                0.0,
                (ny as f64) * vb[0],
                (ny as f64) * vb[1],
                0.0,
                0.0,
                0.0,
                (nz as f64) * vc[2],
            ],
            0b111,
        );
        let frac_basis = [[0.0_f64, 0.0, 0.0], [1.0 / 3.0, 1.0 / 3.0, 0.5]];
        let mut pos = Vec::with_capacity(2 * nx * ny * nz);
        for ix in 0..nx {
            for iy in 0..ny {
                for iz in 0..nz {
                    for b in &frac_basis {
                        let fa = (ix as f64) + b[0];
                        let fb = (iy as f64) + b[1];
                        let fc = (iz as f64) + b[2];
                        let rx = fa * va[0] + fb * vb[0] + fc * vc[0];
                        let ry = fa * va[1] + fb * vb[1] + fc * vc[1];
                        let rz = fa * va[2] + fb * vb[2] + fc * vc[2];
                        pos.push([rx as f32, ry as f32, rz as f32]);
                    }
                }
            }
        }
        let z = vec![22_u8; pos.len()];
        (cell, z, pos)
    }

    fn build_bcc_fe_supercell(
        nx: usize,
        ny: usize,
        nz: usize,
        a: f32,
    ) -> (PeriodicCell, Vec<u8>, Vec<[f32; 3]>) {
        let cell = PeriodicCell::from_row_major_f32(
            &[
                (nx as f32) * a,
                0.0,
                0.0,
                0.0,
                (ny as f32) * a,
                0.0,
                0.0,
                0.0,
                (nz as f32) * a,
            ],
            0b111,
        );
        let basis = [[0.0_f32, 0.0, 0.0], [0.5, 0.5, 0.5]];
        let mut pos = Vec::with_capacity(2 * nx * ny * nz);
        for ix in 0..nx {
            for iy in 0..ny {
                for iz in 0..nz {
                    for b in &basis {
                        pos.push([
                            (ix as f32 + b[0]) * a,
                            (iy as f32 + b[1]) * a,
                            (iz as f32 + b[2]) * a,
                        ]);
                    }
                }
            }
        }
        let z = vec![26_u8; pos.len()];
        (cell, z, pos)
    }

    fn build_diamond_si_supercell(
        nx: usize,
        ny: usize,
        nz: usize,
        a: f32,
    ) -> (PeriodicCell, Vec<u8>, Vec<[f32; 3]>) {
        let cell = PeriodicCell::from_row_major_f32(
            &[
                (nx as f32) * a,
                0.0,
                0.0,
                0.0,
                (ny as f32) * a,
                0.0,
                0.0,
                0.0,
                (nz as f32) * a,
            ],
            0b111,
        );
        let basis = [
            [0.0_f32, 0.0, 0.0],
            [0.0, 0.5, 0.5],
            [0.5, 0.0, 0.5],
            [0.5, 0.5, 0.0],
            [0.25, 0.25, 0.25],
            [0.25, 0.75, 0.75],
            [0.75, 0.25, 0.75],
            [0.75, 0.75, 0.25],
        ];
        let mut pos = Vec::with_capacity(8 * nx * ny * nz);
        for ix in 0..nx {
            for iy in 0..ny {
                for iz in 0..nz {
                    for b in &basis {
                        pos.push([
                            (ix as f32 + b[0]) * a,
                            (iy as f32 + b[1]) * a,
                            (iz as f32 + b[2]) * a,
                        ]);
                    }
                }
            }
        }
        let z = vec![14_u8; pos.len()];
        (cell, z, pos)
    }

    #[test]
    fn phase_classifier_distinguishes_fcc_cu_hcp_ti_bcc_fe_diamond_si_and_icosahedron() {
        let (cu_cell, _, cu_pos) = build_fcc_cu_supercell(3, 3, 3, 3.615);
        let cu_phases = classify_local_crystal_phase(&cu_cell, &cu_pos);
        assert_eq!(cu_phases.len(), 108);
        assert!(cu_phases.iter().all(|&p| p == CrystalPhase::Fcc));

        // Non-ideal c/a = 1.588 HCP alpha-Ti in monoclinic/hexagonal 120° cell:
        let (ti_cell, _, ti_pos) = build_hcp_ti_supercell(3, 3, 2);
        let ti_phases = classify_local_crystal_phase(&ti_cell, &ti_pos);
        assert_eq!(ti_phases.len(), 36);
        assert!(ti_phases.iter().all(|&p| p == CrystalPhase::Hcp));

        // BCC alpha-Fe (both small 2x2x2 = 16-atom cell and larger 4x4x4 = 128-atom cell):
        let (fe_small_cell, _, fe_small_pos) = build_bcc_fe_supercell(2, 2, 2, 2.866);
        let fe_small_phases = classify_local_crystal_phase(&fe_small_cell, &fe_small_pos);
        assert!(fe_small_phases.iter().all(|&p| p == CrystalPhase::Bcc));

        let (fe_cell, _, fe_pos) = build_bcc_fe_supercell(4, 4, 4, 2.866);
        let fe_phases = classify_local_crystal_phase(&fe_cell, &fe_pos);
        assert_eq!(fe_phases.len(), 128);
        assert!(fe_phases.iter().all(|&p| p == CrystalPhase::Bcc));

        // Diamond cubic Si (64 atoms):
        let (si_cell, _, si_pos) = build_diamond_si_supercell(2, 2, 2, 5.431);
        let si_phases = classify_local_crystal_phase(&si_cell, &si_pos);
        assert_eq!(si_phases.len(), 64);
        assert!(si_phases.iter().all(|&p| p == CrystalPhase::DiamondTetra));

        // 13-atom Mackay icosahedron in open bounding box: center atom = Icosahedral, 12 surface atoms = Disordered
        let phi = 0.5 * (1.0 + 5.0_f32.sqrt());
        let scale = 2.55 / (1.0 + phi * phi).sqrt();
        let mut ico_pos = vec![[0.0_f32, 0.0, 0.0]];
        for &s1 in &[-1.0_f32, 1.0] {
            for &s2 in &[-1.0_f32, 1.0] {
                ico_pos.push([0.0, s1 * scale, s2 * phi * scale]);
                ico_pos.push([s1 * scale, s2 * phi * scale, 0.0]);
                ico_pos.push([s2 * phi * scale, 0.0, s1 * scale]);
            }
        }
        let open_cell = PeriodicCell::inferred_open_bounding_box(&ico_pos, 4.0);
        let ico_phases = classify_local_crystal_phase(&open_cell, &ico_pos);
        assert_eq!(ico_phases[0], CrystalPhase::Icosahedral);
        assert!(ico_phases
            .iter()
            .skip(1)
            .all(|&p| p == CrystalPhase::Disordered));
    }

    #[test]
    fn fcc_intrinsic_stacking_fault_isolates_two_hcp_planes_inside_fcc_bulk() {
        // Construct an 8-layer [111] close-packed Cu crystal with an intrinsic stacking fault:
        // Ideal 9-layer FCC would be A B C A B C A B C; removing one C plane yields 8-layer periodic
        // sequence `A B C A B | A B C` where layer 4 (`B`, seeing A-B-A) and layer 5 (`A`, seeing B-A-B)
        // form the 2-plane HCP intrinsic stacking fault while the remaining 6 layers stay FCC (`A-B-C`)!
        let r0 = 2.556_f64;
        let s3_2 = 0.5 * 3.0_f64.sqrt();
        let d_layer = (2.0_f64 / 3.0).sqrt() * r0;
        let nx = 3_usize;
        let ny = 3_usize;
        let stacking: [usize; 8] = [0, 1, 2, 0, 1, 0, 1, 2]; // A B C A B | A B C

        let va = [r0, 0.0, 0.0];
        let vb = [0.5 * r0, s3_2 * r0, 0.0];
        let cell = PeriodicCell::from_row_major_f64(
            &[
                (nx as f64) * va[0],
                0.0,
                0.0,
                (ny as f64) * vb[0],
                (ny as f64) * vb[1],
                0.0,
                0.0,
                0.0,
                (stacking.len() as f64) * d_layer,
            ],
            0b111,
        );

        let mut pos = Vec::with_capacity(nx * ny * stacking.len());
        let mut layer_of_atom = Vec::with_capacity(nx * ny * stacking.len());
        for (layer_idx, &reg) in stacking.iter().enumerate() {
            let shift_a = (reg as f64) / 3.0;
            let shift_b = (reg as f64) / 3.0;
            let z = (layer_idx as f64) * d_layer;
            for ix in 0..nx {
                for iy in 0..ny {
                    let fa = (ix as f64) + shift_a;
                    let fb = (iy as f64) + shift_b;
                    let rx = fa * va[0] + fb * vb[0];
                    let ry = fa * va[1] + fb * vb[1];
                    pos.push([rx as f32, ry as f32, z as f32]);
                    layer_of_atom.push(layer_idx);
                }
            }
        }

        let phases = classify_local_crystal_phase(&cell, &pos);
        for (&layer, &phase) in layer_of_atom.iter().zip(phases.iter()) {
            if layer == 4 || layer == 5 {
                assert_eq!(
                    phase,
                    CrystalPhase::Hcp,
                    "fault plane layer {layer} must classify as HCP"
                );
            } else {
                assert_eq!(
                    phase,
                    CrystalPhase::Fcc,
                    "unfaulted bulk layer {layer} must classify as FCC"
                );
            }
        }
    }

    #[test]
    fn wigner_seitz_detects_bcc_fe_110_split_dumbbell_and_displaced_shell() {
        // 5x5x5 BCC Fe supercell (`N = 250` > 128 so the O(N) spatial hash path executes!)
        let a = 2.866_f32;
        let (cell, ref_z, ref_pos) = build_bcc_fe_supercell(5, 5, 5, a);
        assert_eq!(ref_pos.len(), 250);

        let mut cur_pos = ref_pos.clone();
        // Create a Frenkel pair: knock atom 0 (at `[0, 0, 0]`) into distant site `target`
        // (`[2*a, 2*a, 2*a]`) to form a `<110>` split-interstitial dumbbell (`r_site +- delta * [1, 1, 0]/sqrt(2)`).
        let vac_site = 0_usize;
        let target_site = ref_pos
            .iter()
            .position(|p| {
                (p[0] - 2.0 * a).abs() < 1e-3
                    && (p[1] - 2.0 * a).abs() < 1e-3
                    && (p[2] - 2.0 * a).abs() < 1e-3
            })
            .expect("target site");
        let center = ref_pos[target_site];
        let delta = 0.36 * a / std::f32::consts::SQRT_2; // each dumbbell half is 0.36*a < r_nn/2 from target_site

        // Place both atom `vac_site` and atom `target_site` as the `<110>` split dumbbell around `target_site`,
        // wrapped across PBC on atom 0 to exercise periodic MIC simultaneously:
        cur_pos[vac_site] = [center[0] - delta, center[1] - delta, center[2]];
        cur_pos[target_site] = [center[0] + delta, center[1] + delta, center[2]];

        // Also displace one distant bulk shell atom (`site_shell`) by `0.40 * r_nn` (> 0.35 * r_nn, still closest to its own site):
        let r_nn = 0.5 * 3.0_f32.sqrt() * a; // 2.482 A
        let shell_site = ref_pos
            .iter()
            .position(|p| {
                (p[0] - 4.0 * a).abs() < 1e-3
                    && (p[1] - 1.0 * a).abs() < 1e-3
                    && (p[2] - 4.0 * a).abs() < 1e-3
            })
            .expect("shell site");
        cur_pos[shell_site][0] += 0.40 * r_nn; // 0.993 A < 1.241 A Voronoi boundary

        let ws = analyze_wigner_seitz(&cell, &ref_z, &ref_pos, &cell, &cur_pos);
        assert_eq!(ws.vacancies.len(), 1);
        assert_eq!(ws.vacancies[0].site_index, vac_site);
        assert_eq!(ws.vacancies[0].ref_atomic_number, 26);

        assert_eq!(ws.site_occupancy[vac_site], 0);
        assert_eq!(ws.site_occupancy[target_site], 2);
        assert_eq!(ws.interstitial_atoms, vec![vac_site, target_site]);
        assert_eq!(ws.roles[vac_site], DefectRole::Interstitial);
        assert_eq!(ws.roles[target_site], DefectRole::Interstitial);
        assert_eq!(ws.roles[shell_site], DefectRole::DisplacedShell);

        let bulk_count = ws
            .roles
            .iter()
            .filter(|&&r| r == DefectRole::BulkLattice)
            .count();
        assert_eq!(bulk_count, 250 - 3);
    }

    #[test]
    fn wigner_seitz_detects_diamond_si_divacancy_and_skewed_triclinic_mic_wrap() {
        // 1. Diamond Si 64-atom cell with 2 adjacent atoms removed (`cur_pos.len() == 62 != 64`):
        let (si_cell, si_z, si_ref) = build_diamond_si_supercell(2, 2, 2, 5.431);
        let removed = [0_usize, 4_usize]; // (0,0,0) and (0.25a, 0.25a, 0.25a) nearest-neighbor divacancy
        let si_cur: Vec<[f32; 3]> = si_ref
            .iter()
            .enumerate()
            .filter(|&(idx, _)| !removed.contains(&idx))
            .map(|(_, &p)| p)
            .collect();
        assert_eq!(si_cur.len(), 62);

        let ws_si = analyze_wigner_seitz(&si_cell, &si_z, &si_ref, &si_cell, &si_cur);
        assert_eq!(ws_si.vacancies.len(), 2);
        assert_eq!(ws_si.vacancies[0].site_index, 0);
        assert_eq!(ws_si.vacancies[1].site_index, 4);
        assert!(ws_si.interstitial_atoms.is_empty());
        assert!(ws_si.roles.iter().all(|&r| r == DefectRole::BulkLattice));

        // 2. Strongly skewed 45°-tilted triclinic supercell (`N = 160` > 128) where atoms wrap across
        //    acute periodic cell corners (`(0.99, 0.99, 0.02)` vs `(-0.01, -0.01, 0.02)`):
        let skew_cell = PeriodicCell::from_row_major_f32(
            &[20.0, 0.0, 0.0, 20.0, 20.0, 0.0, 10.0, 8.0, 18.0],
            0b111,
        );
        assert!(skew_cell.is_skewed);
        let mut skew_ref = Vec::with_capacity(160);
        for ia in 0..4 {
            for ib in 0..5 {
                for ic in 0..8 {
                    let s0 = (ia as f64 + 0.02) / 4.0;
                    let s1 = (ib as f64 + 0.02) / 5.0;
                    let s2 = (ic as f64 + 0.05) / 8.0;
                    let rx = s0 * skew_cell.h[0] + s1 * skew_cell.h[3] + s2 * skew_cell.h[6];
                    let ry = s0 * skew_cell.h[1] + s1 * skew_cell.h[4] + s2 * skew_cell.h[7];
                    let rz = s0 * skew_cell.h[2] + s1 * skew_cell.h[5] + s2 * skew_cell.h[8];
                    skew_ref.push([rx as f32, ry as f32, rz as f32]);
                }
            }
        }
        let skew_z = vec![14_u8; skew_ref.len()];
        // Wrap atom 0 backward across BOTH skewed `a` and `b` periodic boundaries by `-0.08 A`:
        let mut skew_cur = skew_ref.clone();
        skew_cur[0] = [
            skew_ref[0][0] + (skew_cell.h[0] + skew_cell.h[3] - 0.08) as f32,
            skew_ref[0][1] + (skew_cell.h[1] + skew_cell.h[4] - 0.05) as f32,
            skew_ref[0][2],
        ];
        let ws_skew = analyze_wigner_seitz(&skew_cell, &skew_z, &skew_ref, &skew_cell, &skew_cur);
        assert!(ws_skew.vacancies.is_empty());
        assert!(ws_skew.interstitial_atoms.is_empty());
        assert_eq!(ws_skew.nearest_site[0], 0);
        assert!(ws_skew.roles.iter().all(|&r| r == DefectRole::BulkLattice));

        // 3. Affine thermal expansion (`+4%` isotropic NPT expansion) & thermal rattle CNA robustness:
        let (cu_ref_cell, cu_z, cu_ref_pos) = build_fcc_cu_supercell(3, 3, 3, 3.615);
        let (cu_exp_cell, _, mut cu_exp_pos) = build_fcc_cu_supercell(3, 3, 3, 3.615 * 1.04);
        let mut seed = 0x517C_C1B7_2722_0A95_u64;
        for p in &mut cu_exp_pos {
            for coord in p.iter_mut() {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let u = ((seed >> 11) as f32) / ((1_u64 << 53) as f32) - 0.5;
                *coord += 0.08 * u; // +-0.04 A thermal rattle
            }
        }
        let ws_exp =
            analyze_wigner_seitz(&cu_ref_cell, &cu_z, &cu_ref_pos, &cu_exp_cell, &cu_exp_pos);
        assert!(ws_exp.vacancies.is_empty());
        assert!(ws_exp.interstitial_atoms.is_empty());
        assert!(ws_exp.roles.iter().all(|&r| r == DefectRole::BulkLattice));

        let rattled_phases = classify_local_crystal_phase(&cu_exp_cell, &cu_exp_pos);
        assert!(rattled_phases.iter().all(|&p| p == CrystalPhase::Fcc));
    }

    #[test]
    fn thin_2d_open_slab_wigner_seitz_and_unwrapped_small_cell_cna_regressions() {
        // 1. Thin open-z 2D periodic sheet (`pbc_mask = 0b011`, `h_zz = 0.5 A < slab_width`, `N = 169 > 128`
        //    so `SiteSpatialIndex` spatial-hash path executes):
        let sheet_cell = PeriodicCell::from_row_major_f32(
            &[30.0, 0.0, 0.0, 0.0, 30.0, 0.0, 0.0, 0.0, 0.5],
            0b011,
        );
        let mut sheet_ref = Vec::with_capacity(169);
        for ix in 0..13 {
            for iy in 0..13 {
                sheet_ref.push([(ix as f32) * 2.2, (iy as f32) * 2.2, 0.0]);
            }
        }
        // Site 0 at `[0, 0, 0]`, place site 1 at `[1.6, 0, 0.6]`, and displace atom 0 to `[0, 0, 1.1]`
        // (true nearest site is site 0 at `d = 1.10 A`, NOT site 1 at `d = 1.6763 A`!):
        sheet_ref[1] = [1.6, 0.0, 0.6];
        let sheet_z = vec![6_u8; sheet_ref.len()];
        let mut sheet_cur = sheet_ref.clone();
        sheet_cur[0] = [0.0, 0.0, 1.1];

        let ws_sheet =
            analyze_wigner_seitz(&sheet_cell, &sheet_z, &sheet_ref, &sheet_cell, &sheet_cur);
        assert!(
            ws_sheet.vacancies.is_empty(),
            "thin open-axis slab must not emit false vacancies: {:?}",
            ws_sheet.vacancies
        );
        assert!(
            ws_sheet.interstitial_atoms.is_empty(),
            "thin open-axis slab must not emit false interstitials: {:?}",
            ws_sheet.interstitial_atoms
        );
        assert_eq!(ws_sheet.nearest_site[0], 0);
        assert_eq!(ws_sheet.roles[0], DefectRole::DisplacedShell);

        // 2. Small periodic 8-atom Diamond/3C-SiC cell (`a = 4.360 A`) with unwrapped `xu yu zu`
        //    coordinates shifted by `+3*a`, `-2*a`, and negative origin offset:
        let a_sic = 4.360_f32;
        let sic_cell = PeriodicCell::from_row_major_f32(
            &[a_sic, 0.0, 0.0, 0.0, a_sic, 0.0, 0.0, 0.0, a_sic],
            0b111,
        );
        let basis = [
            [0.0_f32, 0.0, 0.0],
            [0.0, 0.5, 0.5],
            [0.5, 0.0, 0.5],
            [0.5, 0.5, 0.0],
            [0.25, 0.25, 0.25],
            [0.25, 0.75, 0.75],
            [0.75, 0.25, 0.75],
            [0.75, 0.75, 0.25],
        ];
        let mut sic_unwrapped: Vec<[f32; 3]> = basis
            .iter()
            .map(|f| [f[0] * a_sic, f[1] * a_sic, f[2] * a_sic])
            .collect();
        sic_unwrapped[0][0] -= a_sic;
        sic_unwrapped[4][0] += 3.0 * a_sic;
        sic_unwrapped[4][1] -= 2.0 * a_sic;
        sic_unwrapped[7][2] += 4.0 * a_sic;

        let sic_phases = classify_local_crystal_phase(&sic_cell, &sic_unwrapped);
        assert!(
            sic_phases.iter().all(|&p| p == CrystalPhase::DiamondTetra),
            "unwrapped 3C-SiC phases failed: {sic_phases:?}"
        );
    }
}
