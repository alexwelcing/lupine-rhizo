//! Replay a finite sample of signed phonon frequencies. Every grid is a
//! subsample of the same explicit 8³ calculation. No potential is evaluated.
use crate::record;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, sync::OnceLock};

const META: &[u8] = include_bytes!("../research/periodic/index.json");
const DATA: &[u8] = include_bytes!("../research/periodic/minima.bin");
const META_HASH: &str = "24aeba0ec238ebd5f84fc148e1808ce7115e4c4178fe20b3e058154f9b3c5127";
const DATA_HASH: &str = "1630077e22a783df737275deca3c885991b9e78c05da6022c75765795d1cc158";
const FORMAT: &str = "dev.lupine.periodic-modes/v1";
pub const EXAMPLE: &str = "first-B1-AgCu-mode";
pub const LATER: &str = "terminal-B1-AgCu";
pub const GRIDS: [usize; 3] = [2, 4, 8];
pub type Point = [usize; 3];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Specimen {
    pub id: String,
    pub atoms: usize,
    error: [f64; 2],
    pub four: String,
    pub eight: String,
    pub force: f64,
    pub delta: Option<f64>,
}

impl Specimen {
    pub fn label(&self) -> String {
        let mut fields = self.id.split('-');
        let stage = match fields.next() {
            Some("first") => "First relaxation",
            Some("second") => "Second relaxation",
            Some("terminal") => "Later structure",
            _ => "Parent",
        };
        let family = fields.next().unwrap_or_default().replace("L12", "L1₂");
        let pair = fields.next().unwrap_or_default();
        let branch = match fields.next() {
            Some("mode") => " · guided",
            Some("random") => " · random",
            _ => "",
        };
        format!("{pair}   /   {family} series   /   {stage}{branch}")
    }
}

pub struct Panel {
    pub cases: Vec<Specimen>,
    pub first_negatives: usize,
    pub first_total: usize,
    pub example: usize,
    pub later: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub row: usize,
    pub grid: usize,
    /// Integer coordinates with denominator eight, even on subsamples.
    pub q: Point,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Negative,
    Positive,
    Unresolved,
}

impl Decision {
    pub fn label(self) -> &'static str {
        match self {
            Self::Negative => "negative",
            Self::Positive => "positive",
            Self::Unresolved => "unresolved",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Scan {
    pub decision: Decision,
    pub minimum_thz: [f32; 2],
    pub weakest_eighths: Point,
    pub negative_points_fine: usize,
}

fn decision(freq: [f32; 2], errors: [f64; 2]) -> Decision {
    let [a, b] = freq.map(|v| f64::from(v) * f64::from(v).abs());
    let tolerance = 0.0025_f64.max(0.01 * b.abs());
    if (a - b).abs() > tolerance || errors.iter().any(|v| *v > tolerance) {
        Decision::Unresolved
    } else if a.max(b) < -0.0025 {
        Decision::Negative
    } else if a.min(b) > 0.0025 {
        Decision::Positive
    } else {
        Decision::Unresolved
    }
}

pub fn panel() -> Result<&'static Panel, String> {
    static ONCE: OnceLock<Result<Panel, String>> = OnceLock::new();
    ONCE.get_or_init(|| Panel::load(META, DATA))
        .as_ref()
        .map_err(Clone::clone)
}

impl Panel {
    fn load(meta: &[u8], data: &[u8]) -> Result<Self, String> {
        if record::digest(meta) != META_HASH || record::digest(data) != DATA_HASH {
            return Err("Periodic evidence differs from its recorded fingerprints.".into());
        }
        let cases: Vec<Specimen> = serde_json::from_slice(meta).map_err(|e| e.to_string())?;
        if cases.len() != 102 || data.len() != cases.len() * 2 * 512 * 4 {
            return Err("Incomplete periodic evidence.".into());
        }
        let mut seen = HashSet::new();
        let mut first_total = 0;
        let mut first_negatives = 0;
        for (i, case) in cases.iter().enumerate() {
            if !seen.insert(&case.id)
                || case.atoms == 0
                || !(0.0..=0.000051).contains(&case.force)
                || case.error.iter().any(|v| !v.is_finite() || *v < 0.0)
                || scan(i, 4, case).decision.label() != case.four
                || scan(i, 8, case).decision.label() != case.eight
            {
                return Err(format!("Periodic check failed for {}.", case.id));
            }
            if case.id.starts_with("first-") {
                first_total += 1;
                first_negatives += usize::from(case.eight == "negative");
            }
        }
        let find = |id| {
            cases
                .iter()
                .position(|r| r.id == id)
                .ok_or("Missing periodic example")
        };
        Ok(Self {
            example: find(EXAMPLE)?,
            later: find(LATER)?,
            cases,
            first_negatives,
            first_total,
        })
    }

    pub fn select(&self, row: usize, grid: usize) -> Selection {
        let q = scan(row, grid, &self.cases[row]).weakest_eighths;
        Selection { row, grid, q }
    }

    pub fn initial(&self) -> Selection {
        self.select(self.example, 2)
    }

    pub fn scan(&self, s: Selection) -> Scan {
        scan(s.row, s.grid, &self.cases[s.row])
    }

    pub fn step(&self, s: Selection, delta: isize) -> Selection {
        let next = (s.row as isize + delta).rem_euclid(self.cases.len() as isize);
        self.select(next as usize, s.grid)
    }
}

fn at(row: usize, step: usize, [x, y, z]: Point) -> f32 {
    let offset = (((row * 2 + step) * 8 + x) * 8 + y) * 8 + z;
    f32::from_le_bytes(DATA[offset * 4..offset * 4 + 4].try_into().unwrap())
}

pub fn fine(row: usize, q: Point) -> f32 {
    at(row, 1, q)
}

pub fn axis(grid: usize) -> impl Iterator<Item = usize> {
    (0..8).step_by(8 / grid)
}

// Each column of wavevectors is represented by its lowest fine-step frequency.
// Use identical tie breaking for the map and the pointer hit test.
pub fn column(s: Selection, x: usize, y: usize) -> Point {
    axis(s.grid)
        .map(|z| [x, y, z])
        .min_by(|a, b| fine(s.row, *a).total_cmp(&fine(s.row, *b)))
        .unwrap()
}

fn scan(row: usize, grid: usize, case: &Specimen) -> Scan {
    let mut mins = [f32::INFINITY; 2];
    let mut q = [0; 3];
    let mut count = 0;
    for x in axis(grid) {
        for y in axis(grid) {
            for z in axis(grid) {
                let p = [x, y, z];
                mins[0] = mins[0].min(at(row, 0, p));
                let v = fine(row, p);
                if v < mins[1] {
                    mins[1] = v;
                    q = p;
                }
                count += usize::from(v < -0.05);
            }
        }
    }
    Scan {
        decision: decision(mins, case.error),
        minimum_thz: mins,
        weakest_eighths: q,
        negative_points_fine: count,
    }
}

/// The order of the translation character r ↦ exp(2πi q·r) is the
/// index of its kernel. All coordinates are eighths, so the order divides 8.
pub fn images(q: Point) -> usize {
    [1, 2, 4, 8]
        .into_iter()
        .find(|n| q.iter().all(|k| n * k % 8 == 0))
        .unwrap()
}

pub fn fractions(q: Point) -> String {
    let [x, y, z] = q.map(|i| ["0", "⅛", "¼", "⅜", "½", "⅝", "¾", "⅞"][i]);
    format!("({x}, {y}, {z})")
}

pub fn signed(v: f32) -> String {
    format!("{v:+.3} THz").replace('-', "−")
}

#[derive(Serialize)]
struct Document<'a> {
    format: &'static str,
    index_sha256: &'static str,
    minima_sha256: &'static str,
    case: &'a str,
    grid: usize,
    force_steps_angstrom: [f64; 2],
    selected_eighths: Point,
    selected_fine_thz: f32,
    minimum_repeat_images: usize,
    scan: Scan,
}

pub fn document(p: &Panel, s: Selection) -> Result<Vec<u8>, String> {
    record::serialize(&Document {
        format: FORMAT,
        index_sha256: META_HASH,
        minima_sha256: DATA_HASH,
        case: &p.cases[s.row].id,
        grid: s.grid,
        force_steps_angstrom: [0.00025, 0.000125],
        selected_eighths: s.q,
        selected_fine_thz: fine(s.row, s.q),
        minimum_repeat_images: images(s.q),
        scan: p.scan(s),
    })
}

#[derive(Deserialize)]
struct Input {
    format: String,
    case: String,
    grid: usize,
    selected_eighths: Point,
}

pub fn recognizes(bytes: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Header {
        format: String,
    }
    serde_json::from_slice::<Header>(bytes).is_ok_and(|h| h.format == FORMAT)
}

pub fn replay(bytes: &[u8]) -> Result<Selection, String> {
    let p = panel()?;
    let r: Input = serde_json::from_slice(bytes).map_err(|_| "Invalid periodic study.")?;
    if r.format != FORMAT
        || !GRIDS.contains(&r.grid)
        || r.selected_eighths
            .iter()
            .any(|&k| k >= 8 || k % (8 / r.grid) != 0)
    {
        return Err("Invalid periodic grid or wavevector.".into());
    }
    let row = p
        .cases
        .iter()
        .position(|case| case.id == r.case)
        .ok_or("Unknown periodic specimen.")?;
    let s = Selection {
        row,
        grid: r.grid,
        q: r.selected_eighths,
    };
    let [x, y, _] = s.q;
    if s.q != column(s, x, y) || document(p, s)? != bytes {
        return Err(
            "Periodic study changed. Recalculated results or canonical encoding differ.".into(),
        );
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_subsets_and_evidence_match() {
        let p = panel().unwrap();
        assert_eq!((p.first_negatives, p.first_total), (13, 34));
        for (grid, want) in [(2, 27), (4, 30), (8, 30)] {
            let mut count = 0;
            for i in 0..p.cases.len() {
                let s = p.select(i, grid);
                count += usize::from(p.scan(s).decision == Decision::Negative);
                assert_eq!(replay(&document(p, s).unwrap()).unwrap(), s);
            }
            assert_eq!(count, want);
        }
        assert!(Panel::load(META, &DATA[4..]).is_err());
    }

    #[test]
    fn agcu_changes_sign_and_the_later_case_passes() {
        let p = panel().unwrap();
        assert_eq!(signed(fine(p.example, p.initial().q)), "+1.318 THz");
        for m in [4, 8] {
            let s = p.select(p.example, m);
            assert_eq!(signed(fine(s.row, s.q)), "−0.316 THz");
            assert_eq!(images(s.q), 4);
        }
        assert_eq!(
            signed(p.scan(p.select(p.later, 8)).minimum_thz[1]),
            "+0.157 THz"
        );
        assert_eq!(images([0; 3]), 1);
        assert_eq!(images([2, 4, 1]), 8);
        assert_eq!(decision([-0.01, -0.01], [0.; 2]), Decision::Unresolved);
        assert_eq!(decision([-0.2, -0.4], [0.; 2]), Decision::Unresolved);
        assert_eq!(decision([-0.2, -0.2], [1.; 2]), Decision::Unresolved);
    }

    #[test]
    fn replays_any_valid_selection_and_rejects_edits() {
        let p = panel().unwrap();
        let s = Selection {
            q: column(p.initial(), 0, 0),
            ..p.initial()
        };
        let nonminimum = Selection {
            q: [0, 0, 4 - s.q[2]],
            ..s
        };
        assert!(replay(&document(p, nonminimum).unwrap()).is_err());
        let bytes = document(p, s).unwrap();
        assert!(recognizes(&bytes));
        assert_eq!(replay(&bytes).unwrap(), s);
        let doc = String::from_utf8(bytes).unwrap();
        for edited in [
            doc.replace("\"grid\": 2", "\"grid\": 0"),
            doc.replace("\"grid\": 2", "\"grid\": 3"),
            doc.replace("minimum_repeat_images", "unknown_field"),
            doc.replace(EXAMPLE, "other"),
            doc.replace(DATA_HASH, META_HASH),
            doc.replace("positive", "negative"),
        ] {
            assert_ne!(doc, edited);
            assert!(replay(edited.as_bytes()).is_err());
        }
    }
}
