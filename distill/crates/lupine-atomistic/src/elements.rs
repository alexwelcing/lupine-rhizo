//! Unified 118-element IUPAC / Cordero (2008) / Ziegler-Biersack-Littmark (ZBL) periodic table
//! and chemical species / formula / LAMMPS type-map lookup helpers.

use crate::ewald::COULOMB_EV_A;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// CODATA 2018 Bohr radius $a_0$ in Ångströms.
pub const BOHR_RADIUS_A: f64 = 0.529_177_210_903;

/// Universal Ziegler-Biersack-Littmark (1985) Thomas-Fermi screening prefactor.
pub const ZBL_SCREENING_PREFACTOR: f64 = 0.8854;

/// Metadata for a chemical element (`Z = 1..=118`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ElementSpec {
    pub z: u8,
    pub symbol: &'static str,
    pub name: &'static str,
    pub standard_mass_amu: f64,
    pub cordero_covalent_radius_a: f32,
    pub display_radius_a: f32,
    pub cpk_rgb_hex: u32,
}

const fn clamp_display_radius(r_cov: f32) -> f32 {
    let half = 0.5 * r_cov;
    if half < 0.30 {
        0.30
    } else if half > 0.70 {
        0.70
    } else {
        half
    }
}

const fn el(
    z: u8,
    symbol: &'static str,
    name: &'static str,
    standard_mass_amu: f64,
    cordero_covalent_radius_a: f32,
    cpk_rgb_hex: u32,
) -> ElementSpec {
    ElementSpec {
        z,
        symbol,
        name,
        standard_mass_amu,
        cordero_covalent_radius_a,
        display_radius_a: clamp_display_radius(cordero_covalent_radius_a),
        cpk_rgb_hex,
    }
}

/// Complete 118-element IUPAC periodic table (`Z = 1..=118`) with standard atomic masses (amu),
/// Cordero et al. (Dalton Trans. 2008, 2832) covalent radii (Å), ball-and-stick display radii (Å),
/// and Jmol/CPK RGB hex colors.
pub static PERIODIC_TABLE: [ElementSpec; 118] = [
    el(1, "H", "Hydrogen", 1.008, 0.31, 0xffffff),
    el(2, "He", "Helium", 4.0026, 0.28, 0xd9ffff),
    el(3, "Li", "Lithium", 6.94, 1.28, 0xcc80ff),
    el(4, "Be", "Beryllium", 9.0122, 0.96, 0xc2ff00),
    el(5, "B", "Boron", 10.81, 0.84, 0xffb5b5),
    el(6, "C", "Carbon", 12.011, 0.76, 0x909090),
    el(7, "N", "Nitrogen", 14.007, 0.71, 0x3050f8),
    el(8, "O", "Oxygen", 15.999, 0.66, 0xff0d0d),
    el(9, "F", "Fluorine", 18.998, 0.57, 0x90e050),
    el(10, "Ne", "Neon", 20.180, 0.58, 0xb3e3f5),
    el(11, "Na", "Sodium", 22.990, 1.66, 0xab5cf2),
    el(12, "Mg", "Magnesium", 24.305, 1.41, 0x8aff00),
    el(13, "Al", "Aluminum", 26.982, 1.21, 0xbfa6a6),
    el(14, "Si", "Silicon", 28.085, 1.11, 0xf0c8a0),
    el(15, "P", "Phosphorus", 30.974, 1.07, 0xff8000),
    el(16, "S", "Sulfur", 32.06, 1.05, 0xffff30),
    el(17, "Cl", "Chlorine", 35.45, 1.02, 0x1ff01f),
    el(18, "Ar", "Argon", 39.948, 1.06, 0x80d1e3),
    el(19, "K", "Potassium", 39.098, 2.03, 0x8f40d4),
    el(20, "Ca", "Calcium", 40.078, 1.76, 0x3dff00),
    el(21, "Sc", "Scandium", 44.956, 1.70, 0xe6e6e6),
    el(22, "Ti", "Titanium", 47.867, 1.60, 0xbfc2c7),
    el(23, "V", "Vanadium", 50.942, 1.53, 0xa6a6ab),
    el(24, "Cr", "Chromium", 51.996, 1.39, 0x8a99c7),
    el(25, "Mn", "Manganese", 54.938, 1.39, 0x9c7ac7),
    el(26, "Fe", "Iron", 55.845, 1.32, 0xe06633),
    el(27, "Co", "Cobalt", 58.933, 1.26, 0xf090a0),
    el(28, "Ni", "Nickel", 58.693, 1.24, 0x50d050),
    el(29, "Cu", "Copper", 63.546, 1.32, 0xc88033),
    el(30, "Zn", "Zinc", 65.38, 1.22, 0x7d80b0),
    el(31, "Ga", "Gallium", 69.723, 1.22, 0xc28f8f),
    el(32, "Ge", "Germanium", 72.630, 1.20, 0x668f8f),
    el(33, "As", "Arsenic", 74.922, 1.19, 0xbd80e3),
    el(34, "Se", "Selenium", 78.971, 1.20, 0xffa100),
    el(35, "Br", "Bromine", 79.904, 1.20, 0xa62929),
    el(36, "Kr", "Krypton", 83.798, 1.16, 0x5cb8d1),
    el(37, "Rb", "Rubidium", 85.468, 2.20, 0x702eb0),
    el(38, "Sr", "Strontium", 87.62, 1.95, 0x00ff00),
    el(39, "Y", "Yttrium", 88.906, 1.90, 0x94ffff),
    el(40, "Zr", "Zirconium", 91.224, 1.75, 0x94e0e0),
    el(41, "Nb", "Niobium", 92.906, 1.64, 0x73c2c9),
    el(42, "Mo", "Molybdenum", 95.95, 1.54, 0x54b5b5),
    el(43, "Tc", "Technetium", 98.0, 1.47, 0x3b9e9e),
    el(44, "Ru", "Ruthenium", 101.07, 1.46, 0x248f8f),
    el(45, "Rh", "Rhodium", 102.91, 1.42, 0x0a7d8c),
    el(46, "Pd", "Palladium", 106.42, 1.39, 0x006985),
    el(47, "Ag", "Silver", 107.87, 1.45, 0xc0c0c0),
    el(48, "Cd", "Cadmium", 112.41, 1.44, 0xffd98f),
    el(49, "In", "Indium", 114.82, 1.42, 0xa67573),
    el(50, "Sn", "Tin", 118.71, 1.39, 0x668080),
    el(51, "Sb", "Antimony", 121.76, 1.39, 0x9e63b5),
    el(52, "Te", "Tellurium", 127.60, 1.38, 0xd47a00),
    el(53, "I", "Iodine", 126.90, 1.39, 0x940094),
    el(54, "Xe", "Xenon", 131.29, 1.40, 0x429eb0),
    el(55, "Cs", "Cesium", 132.91, 2.44, 0x57178f),
    el(56, "Ba", "Barium", 137.33, 2.15, 0x00c900),
    el(57, "La", "Lanthanum", 138.91, 2.07, 0x70d4ff),
    el(58, "Ce", "Cerium", 140.12, 2.04, 0xffffc7),
    el(59, "Pr", "Praseodymium", 140.91, 2.03, 0xd9ffc7),
    el(60, "Nd", "Neodymium", 144.24, 2.01, 0xc7ffc7),
    el(61, "Pm", "Promethium", 145.0, 1.99, 0xa3ffc7),
    el(62, "Sm", "Samarium", 150.36, 1.98, 0x8fffc7),
    el(63, "Eu", "Europium", 151.96, 1.98, 0x61ffc7),
    el(64, "Gd", "Gadolinium", 157.25, 1.96, 0x45ffc7),
    el(65, "Tb", "Terbium", 158.93, 1.94, 0x30ffc7),
    el(66, "Dy", "Dysprosium", 162.50, 1.92, 0x1fffc7),
    el(67, "Ho", "Holmium", 164.93, 1.92, 0x00ff9c),
    el(68, "Er", "Erbium", 167.26, 1.89, 0x00e675),
    el(69, "Tm", "Thulium", 168.93, 1.90, 0x00d452),
    el(70, "Yb", "Ytterbium", 173.05, 1.87, 0x00bf38),
    el(71, "Lu", "Lutetium", 174.97, 1.87, 0x00ab24),
    el(72, "Hf", "Hafnium", 178.49, 1.75, 0x4dc2ff),
    el(73, "Ta", "Tantalum", 180.95, 1.70, 0x4da6ff),
    el(74, "W", "Tungsten", 183.84, 1.62, 0x2194d6),
    el(75, "Re", "Rhenium", 186.21, 1.51, 0x267dab),
    el(76, "Os", "Osmium", 190.23, 1.44, 0x266696),
    el(77, "Ir", "Iridium", 192.22, 1.41, 0x175487),
    el(78, "Pt", "Platinum", 195.08, 1.36, 0xd0d0e0),
    el(79, "Au", "Gold", 196.97, 1.36, 0xffd123),
    el(80, "Hg", "Mercury", 200.59, 1.32, 0xb8b8d0),
    el(81, "Tl", "Thallium", 204.38, 1.45, 0xa6544d),
    el(82, "Pb", "Lead", 207.2, 1.46, 0x575961),
    el(83, "Bi", "Bismuth", 208.98, 1.48, 0x9e4fb5),
    el(84, "Po", "Polonium", 209.0, 1.40, 0xab5c00),
    el(85, "At", "Astatine", 210.0, 1.50, 0x754f45),
    el(86, "Rn", "Radon", 222.0, 1.50, 0x428296),
    el(87, "Fr", "Francium", 223.0, 2.60, 0x420066),
    el(88, "Ra", "Radium", 226.0, 2.21, 0x42d046),
    el(89, "Ac", "Actinium", 227.0, 2.15, 0x70abfa),
    el(90, "Th", "Thorium", 232.04, 2.06, 0x00baff),
    el(91, "Pa", "Protactinium", 231.04, 2.00, 0x00a1ff),
    el(92, "U", "Uranium", 238.03, 1.96, 0x008fff),
    el(93, "Np", "Neptunium", 237.0, 1.90, 0x0080ff),
    el(94, "Pu", "Plutonium", 244.0, 1.87, 0x006bff),
    el(95, "Am", "Americium", 243.0, 1.80, 0x545cf2),
    el(96, "Cm", "Curium", 247.0, 1.69, 0x785ce3),
    el(97, "Bk", "Berkelium", 247.0, 1.68, 0x8a4fe3),
    el(98, "Cf", "Californium", 251.0, 1.68, 0xa136d4),
    el(99, "Es", "Einsteinium", 252.0, 1.65, 0xb31fd4),
    el(100, "Fm", "Fermium", 257.0, 1.67, 0xb31fba),
    el(101, "Md", "Mendelevium", 258.0, 1.73, 0xb30da6),
    el(102, "No", "Nobelium", 259.0, 1.76, 0xbd0d87),
    el(103, "Lr", "Lawrencium", 266.0, 1.61, 0xc70066),
    el(104, "Rf", "Rutherfordium", 267.0, 1.57, 0xcc0059),
    el(105, "Db", "Dubnium", 268.0, 1.49, 0xd1004f),
    el(106, "Sg", "Seaborgium", 269.0, 1.43, 0xd90045),
    el(107, "Bh", "Bohrium", 270.0, 1.41, 0xe00038),
    el(108, "Hs", "Hassium", 277.0, 1.34, 0xe6002e),
    el(109, "Mt", "Meitnerium", 278.0, 1.29, 0xeb0026),
    el(110, "Ds", "Darmstadtium", 281.0, 1.28, 0xee1a33),
    el(111, "Rg", "Roentgenium", 282.0, 1.21, 0xf23345),
    el(112, "Cn", "Copernicium", 285.0, 1.22, 0xf54c59),
    el(113, "Nh", "Nihonium", 286.0, 1.36, 0x8a8578),
    el(114, "Fl", "Flerovium", 289.0, 1.43, 0x7a766a),
    el(115, "Mc", "Moscovium", 290.0, 1.62, 0x9e63b5),
    el(116, "Lv", "Livermorium", 293.0, 1.75, 0xd47a00),
    el(117, "Ts", "Tennessine", 294.0, 1.65, 0x37d0ba),
    el(118, "Og", "Oganesson", 294.0, 1.57, 0x429eb0),
];

/// Look up element metadata for atomic number `z` (`1..=118`).
#[inline]
pub fn element_by_z(z: u8) -> Option<&'static ElementSpec> {
    if (1..=118).contains(&z) {
        Some(&PERIODIC_TABLE[(z - 1) as usize])
    } else {
        None
    }
}

/// Return element metadata for `z` (`1..=118`) or a neutral fallback for out-of-range indices.
#[inline]
pub fn element_or_fallback(z: u8) -> ElementSpec {
    element_by_z(z).copied().unwrap_or(ElementSpec {
        z,
        symbol: "X",
        name: "Unknown",
        standard_mass_amu: 12.011,
        cordero_covalent_radius_a: 1.40,
        display_radius_a: 0.70,
        cpk_rgb_hex: 0x909090,
    })
}

/// Look up Cordero covalent radius (Å) for atomic number `z` (`1.40 Å` fallback if outside `1..=118`).
#[inline]
pub fn cordero_covalent_radius_a(z: u8) -> f32 {
    element_by_z(z).map_or(1.40, |e| e.cordero_covalent_radius_a)
}

fn match_alphabetic_symbol_only(stem: &str) -> Option<u8> {
    if stem.is_empty() || stem.len() > 2 || !stem.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    if stem.eq_ignore_ascii_case("D") || stem.eq_ignore_ascii_case("T") {
        return Some(1);
    }
    PERIODIC_TABLE
        .iter()
        .find(|e| e.symbol.eq_ignore_ascii_case(stem))
        .map(|e| e.z)
}

/// Resolve an element symbol, VASP POTCAR pseudopotential label (`"Ti_sv"`, `"Fe_pv"`, `"Li_sv"`,
/// `"O_s"`, `"H1.25"`), site/oxidation label (`"Fe2+"`, `"O2-"`, `"Si1"`), or integer atomic-number
/// string (`"1"`..=`"118"`) into `Z: u8`.
pub fn atomic_number_by_symbol(sym: &str) -> Option<u8> {
    let trimmed = sym.trim().trim_matches(['"', '\'']);
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(int_val) = trimmed.parse::<i64>() {
        return (1..=118).contains(&int_val).then_some(int_val as u8);
    }

    // Split off VASP pseudopotential / oxidation / site suffixes (`_sv`, `_pv`, `_s`, `/...`, `.5`, `2+`, `2-`).
    let head = trimmed
        .split(['_', '/', '.', ':', '-', '+', '(', '[', ','])
        .next()
        .unwrap_or("");
    let stem = head.trim_end_matches(|c: char| c.is_ascii_digit());
    match_alphabetic_symbol_only(stem)
}

/// Resolve an atomic number `Z` (`1..=118`) from atomic mass in `amu`.
///
/// When `is_lj_units` is `true`, reduced Lennard-Jones unit mass `1.0` maps to Argon (`Z = 18`).
pub fn atomic_number_from_mass_amu(mass: f64, is_lj_units: bool) -> Option<u8> {
    if !mass.is_finite() || mass <= 0.25 {
        return None;
    }
    if is_lj_units && (mass - 1.0).abs() < 1e-3 {
        return Some(18);
    }
    let mut best: Option<(u8, f64)> = None;
    for spec in &PERIODIC_TABLE {
        let diff = (mass - spec.standard_mass_amu).abs();
        if diff <= 1.50 && best.is_none_or(|(_, best_diff)| diff < best_diff) {
            best = Some((spec.z, diff));
        }
    }
    best.map(|(z, _)| z)
}

/// Ziegler-Biersack-Littmark (ZBL, 1985) universal nuclear screening length $a_{\mathrm{ZBL}}$ in Å:
///
/// $$a_{\mathrm{ZBL}}(Z_1, Z_2) = \frac{0.8854 \, a_0}{Z_1^{0.23} + Z_2^{0.23}}$$
#[inline]
pub fn zbl_screening_length_a(z1: u8, z2: u8) -> f64 {
    let q1 = f64::from(z1.max(1)).powf(0.23);
    let q2 = f64::from(z2.max(1)).powf(0.23);
    (ZBL_SCREENING_PREFACTOR * BOHR_RADIUS_A) / (q1 + q2)
}

/// Universal 4-exponential ZBL screening function $\Phi(x)$ for reduced distance $x = r / a_{\mathrm{ZBL}}$.
#[inline]
pub fn zbl_universal_screening_phi(reduced_r: f64) -> f64 {
    let x = reduced_r.max(0.0);
    0.1818 * (-3.2 * x).exp()
        + 0.5099 * (-0.9423 * x).exp()
        + 0.2802 * (-0.4029 * x).exp()
        + 0.02817 * (-0.2016 * x).exp()
}

/// Exact ZBL potential $V_{\mathrm{ZBL}}(r)$ (`eV`) and radial derivative $dV_{\mathrm{ZBL}}/dr$ (`eV/Å`).
#[inline]
pub fn zbl_energy_and_deriv(r_a: f64, z1: u8, z2: u8) -> (f64, f64) {
    let r = r_a.max(1e-4);
    let a_zbl = zbl_screening_length_a(z1, z2).max(1e-6);
    let x = r / a_zbl;
    let terms = [
        (0.1818_f64, 3.2_f64),
        (0.5099, 0.9423),
        (0.2802, 0.4029),
        (0.02817, 0.2016),
    ];
    let mut phi = 0.0_f64;
    let mut dphi_dx = 0.0_f64;
    for (c, d) in terms {
        let e = (-d * x).exp();
        phi += c * e;
        dphi_dx -= c * d * e;
    }
    let zz_ke = COULOMB_EV_A * f64::from(z1.max(1)) * f64::from(z2.max(1));
    let v = (zz_ke / r) * phi;
    let dv_dr = (zz_ke / r) * ((dphi_dx / a_zbl) - (phi / r));
    (v, dv_dr)
}

/// Format an IUPAC Hill-system chemical formula string from a slice of atomic numbers.
///
/// - When Carbon (`Z = 6`) is present: `C` first, `H` (`Z = 1`) second (if present), then all
///   remaining elements sorted alphabetically by symbol.
/// - Otherwise: all elements sorted strictly alphabetically by symbol.
pub fn format_hill_formula(atomic_numbers: &[u8]) -> String {
    if atomic_numbers.is_empty() {
        return "Empty".to_owned();
    }
    let mut counts: BTreeMap<u8, usize> = BTreeMap::new();
    for &z in atomic_numbers {
        *counts.entry(z).or_insert(0) += 1;
    }

    let has_carbon = counts.contains_key(&6);
    let mut entries: Vec<(&'static str, usize)> = counts
        .into_iter()
        .map(|(z, cnt)| (element_or_fallback(z).symbol, cnt))
        .collect();

    entries.sort_by(|&(sym_a, _), &(sym_b, _)| {
        let rank = |s: &'static str| -> (u8, &'static str) {
            if has_carbon {
                match s {
                    "C" => (0, ""),
                    "H" => (1, ""),
                    _ => (2, s),
                }
            } else {
                (2, s)
            }
        };
        rank(sym_a).cmp(&rank(sym_b))
    });

    let mut out = String::new();
    for (sym, cnt) in entries {
        out.push_str(sym);
        if cnt > 1 {
            out.push_str(&cnt.to_string());
        }
    }
    out
}

fn parse_lammps_type_selector(spec: &str) -> Option<(u32, u32)> {
    if let Some((lo_s, hi_s)) = spec.split_once('*') {
        let lo = if lo_s.is_empty() {
            1
        } else {
            lo_s.parse::<u32>().ok()?
        };
        let hi = if hi_s.is_empty() {
            lo
        } else {
            hi_s.parse::<u32>().ok()?
        };
        (lo >= 1 && hi >= lo && hi - lo <= 128).then_some((lo, hi))
    } else {
        let single = spec.parse::<u32>().ok()?;
        (single >= 1).then_some((single, single))
    }
}

fn parse_alphabetic_species_or_null(tok: &str) -> Option<Option<u8>> {
    if tok.eq_ignore_ascii_case("NULL") {
        return Some(None);
    }
    // Reject purely numeric arguments like `pair_coeff * * 1.0 1.0 2.5` in `lj/cut`.
    if tok.parse::<f64>().is_ok() {
        return None;
    }
    let first = tok.as_bytes().first().copied()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    // Require exact alphabetic symbol or POTCAR-style `Sym_suffix` (not filenames like `SiC.meam`).
    if tok.contains('.') || tok.contains('/') || tok.contains('\\') {
        return None;
    }
    let head = tok.split('_').next().unwrap_or(tok);
    match_alphabetic_symbol_only(head).map(Some)
}

/// Infer a LAMMPS 1-based atom-type -> atomic-number (`Z`) mapping from a LAMMPS input script
/// or `log.lammps` transcript (`units lj`, `mass`, `pair_coeff * * ...`, and `labelmap atom ...`).
pub fn infer_lammps_type_map_from_script(script_text: &str) -> BTreeMap<u32, u8> {
    let mut map = BTreeMap::new();
    let is_lj = script_text.lines().any(|line| {
        let code = line.split('#').next().unwrap_or("").trim();
        let mut it = code.split_whitespace();
        matches!(it.next(), Some("units")) && matches!(it.next(), Some("lj"))
    });

    for raw_line in script_text.lines() {
        let (code_part, comment_part) = match raw_line.split_once('#') {
            Some((c, cm)) => (c.trim(), Some(cm.trim())),
            None => (raw_line.trim(), None),
        };
        if code_part.is_empty() {
            continue;
        }
        let toks: Vec<&str> = code_part.split_whitespace().collect();
        match toks[0] {
            "mass" if toks.len() >= 3 => {
                if let (Some((lo, hi)), Ok(mass_val)) =
                    (parse_lammps_type_selector(toks[1]), toks[2].parse::<f64>())
                {
                    let comment_z = comment_part
                        .and_then(|c| c.split_whitespace().next())
                        .and_then(parse_alphabetic_species_or_null)
                        .flatten();
                    if let Some(z) =
                        comment_z.or_else(|| atomic_number_from_mass_amu(mass_val, is_lj))
                    {
                        for ty in lo..=hi {
                            map.entry(ty).or_insert(z);
                        }
                    }
                }
            }
            "pair_coeff" if toks.len() >= 5 && toks[1] == "*" && toks[2] == "*" => {
                // Collect trailing contiguous species/NULL tokens (works for 1-file EAM/Tersoff/SW/GRACE/MACE
                // and 2-file MEAM `pair_coeff * * library.meam Si C SiC.meam Si C`).
                let mut trailing_rev: Vec<Option<u8>> = Vec::new();
                for &tok in toks[4..].iter().rev() {
                    if let Some(parsed) = parse_alphabetic_species_or_null(tok) {
                        trailing_rev.push(parsed);
                    } else {
                        break;
                    }
                }
                if !trailing_rev.is_empty() {
                    trailing_rev.reverse();
                    for (idx, z_opt) in trailing_rev.into_iter().enumerate() {
                        if let Some(z) = z_opt {
                            map.insert((idx + 1) as u32, z);
                        }
                    }
                }
            }
            "labelmap" if toks.len() >= 4 && toks[1].eq_ignore_ascii_case("atom") => {
                let mut idx = 2_usize;
                while idx + 1 < toks.len() {
                    if let (Ok(ty), Some(Some(z))) = (
                        toks[idx].parse::<u32>(),
                        parse_alphabetic_species_or_null(toks[idx + 1]),
                    ) {
                        if ty >= 1 {
                            map.insert(ty, z);
                        }
                    }
                    idx += 2;
                }
            }
            _ => {}
        }
    }

    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periodic_table_covers_all_118_elements_in_order() {
        assert_eq!(PERIODIC_TABLE.len(), 118);
        for (idx, spec) in PERIODIC_TABLE.iter().enumerate() {
            let expected_z = (idx + 1) as u8;
            assert_eq!(spec.z, expected_z);
            assert!(!spec.symbol.is_empty());
            assert!(!spec.name.is_empty());
            assert!(spec.standard_mass_amu > 0.5 && spec.standard_mass_amu.is_finite());
            assert!(
                spec.cordero_covalent_radius_a >= 0.25 && spec.cordero_covalent_radius_a <= 2.70
            );
            assert!(spec.display_radius_a >= 0.30 && spec.display_radius_a <= 0.70);
            assert_eq!(element_by_z(expected_z), Some(spec));
        }
        assert!(element_by_z(0).is_none());
        assert!(element_by_z(119).is_none());
    }

    #[test]
    fn symbol_lookup_handles_potcar_suffixes_integers_and_rejects_keywords() {
        assert_eq!(atomic_number_by_symbol("Ti_sv"), Some(22));
        assert_eq!(atomic_number_by_symbol("Fe_pv"), Some(26));
        assert_eq!(atomic_number_by_symbol("Li_sv"), Some(3));
        assert_eq!(atomic_number_by_symbol("O_s"), Some(8));
        assert_eq!(atomic_number_by_symbol("Sn_d"), Some(50));
        assert_eq!(atomic_number_by_symbol("H1.25"), Some(1));
        assert_eq!(atomic_number_by_symbol("26"), Some(26));
        assert_eq!(atomic_number_by_symbol("118"), Some(118));
        assert_eq!(atomic_number_by_symbol("Og"), Some(118));
        assert_eq!(atomic_number_by_symbol("Fe2+"), Some(26));
        assert_eq!(atomic_number_by_symbol("O2-"), Some(8));
        assert_eq!(atomic_number_by_symbol("D"), Some(1));

        assert_eq!(atomic_number_by_symbol("0"), None);
        assert_eq!(atomic_number_by_symbol("119"), None);
        assert_eq!(atomic_number_by_symbol("PAW_PBE"), None);
        assert_eq!(atomic_number_by_symbol("US"), None);
        assert_eq!(atomic_number_by_symbol("NULL"), None);
    }

    #[test]
    fn mass_zbl_hill_formula_and_lammps_script_inference() {
        assert_eq!(atomic_number_from_mass_amu(1.0, true), Some(18));
        assert_eq!(atomic_number_from_mass_amu(1.008, false), Some(1));
        assert_eq!(atomic_number_from_mass_amu(55.845, false), Some(26));
        assert_eq!(atomic_number_from_mass_amu(58.693, false), Some(28));
        assert_eq!(atomic_number_from_mass_amu(58.933, false), Some(27));

        let a_sic = zbl_screening_length_a(14, 6);
        assert!((a_sic - 0.1401).abs() < 0.002);

        assert_eq!(format_hill_formula(&[1, 8, 1]), "H2O");
        assert_eq!(format_hill_formula(&[1, 1, 6, 1, 1, 8]), "CH4O");
        assert_eq!(format_hill_formula(&[26, 24, 28, 26]), "CrFe2Ni");

        let script = "\
            units metal\n\
            mass 1 28.0855\n\
            mass 2 12.011\n\
            pair_style tersoff/zbl\n\
            pair_coeff * * SiC.tersoff.zbl Si C\n\
        ";
        let map = infer_lammps_type_map_from_script(script);
        assert_eq!(map.get(&1), Some(&14));
        assert_eq!(map.get(&2), Some(&6));

        let meam_script = "pair_coeff * * library.meam Si C SiC.meam C Si\n";
        let meam_map = infer_lammps_type_map_from_script(meam_script);
        assert_eq!(meam_map.get(&1), Some(&6));
        assert_eq!(meam_map.get(&2), Some(&14));
    }
}
