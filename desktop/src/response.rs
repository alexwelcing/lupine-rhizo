#![forbid(unsafe_code)]
//! How each model answers a nudge, compared with what the real crystal does.
//!
//! The bundled file holds measured numbers for every model, material and property, made by one path
//! (`python/lupine_distill/response`). This module only compares them. It knows nothing about any
//! particular property: a new one in the file appears in the matrix without code here.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

const ATLAS_JSON: &str = include_str!("../research/response_atlas.json");

type Values = BTreeMap<String, f64>;

#[derive(Debug, Deserialize)]
pub struct Named {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Deserialize)]
pub struct Property {
    pub key: String,
    pub label: String,
    pub unit: String,
    pub high: String,
    pub low: String,
    pub floor: f64,
    /// Errors smaller than this share of the reference are called right.
    pub near: f64,
    /// What a sign opposite to the reference means, when that has a meaning.
    #[serde(default)]
    pub flip: String,
}

#[derive(Debug, Deserialize)]
pub struct Material {
    pub key: String,
    pub label: String,
    pub structure: String,
    pub metal: bool,
}

#[derive(Debug, Deserialize)]
pub struct Model {
    pub key: String,
    pub label: String,
    pub functional: String,
    pub data: String,
    /// The exact weights, as their makers name them.
    pub checkpoint: String,
    /// The day these weights came out, as year-month-day.
    pub released: String,
    /// The licence of the weights.
    pub licence: String,
    /// What a reader should know before trusting the row.
    pub note: String,
    /// A newer version of the same family is in the matrix.
    pub older: bool,
    /// The finest arithmetic the weights run in.
    pub bits: u32,
}

impl Model {
    /// Which weights these are, since when, and on what terms.
    pub fn origin(&self) -> String {
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let mut part = self.released.split('-').map(|v| v.parse::<usize>().ok());
        let day = match (part.next(), part.next(), part.next()) {
            (Some(Some(y)), Some(Some(m @ 1..=12)), Some(Some(d))) => {
                format!("{d} {} {y}", MONTHS[m - 1])
            }
            _ => self.released.clone(),
        };
        let licence = if self.licence == "none stated" {
            "no licence stated".to_owned()
        } else {
            self.licence.clone()
        };
        format!("{} · released {day} · {licence}", self.checkpoint)
    }
}

#[derive(Debug, Deserialize)]
pub struct Reference {
    pub values: Values,
    #[serde(default)]
    pub spread: Values,
    pub settled: bool,
    pub source: String,
    pub note: String,
    pub headline: Option<f64>,
    pub headline_spread: Option<f64>,
    pub profile: Option<Vec<f64>>,
    /// All 36 entries of the 6×6 table, row by row, when the property is one.
    pub grid: Option<Vec<f64>>,
}

#[derive(Debug, Deserialize)]
pub struct Reading {
    pub values: Values,
    pub headline: Option<f64>,
    pub profile: Option<Vec<f64>>,
    /// All 36 entries of the 6×6 table, row by row, when the property is one.
    pub grid: Option<Vec<f64>>,
}

/// A model's numbers at its own rest shape, and at the rest shape of each functional.
#[derive(Debug, Default, Deserialize)]
pub struct Prediction {
    pub own: Option<Reading>,
    #[serde(rename = "PBE")]
    pub at_pbe: Option<Reading>,
    #[serde(rename = "r2SCAN")]
    pub at_r2scan: Option<Reading>,
    pub fp32: Option<Values>,
    pub step: Option<Values>,
    pub stable: Option<bool>,
    pub missing: Option<String>,
}

type ByKey<T> = BTreeMap<String, T>;

#[derive(Debug, Deserialize)]
pub struct Atlas {
    pub format: String,
    pub properties: Vec<Property>,
    pub materials: Vec<Material>,
    pub models: Vec<Model>,
    /// material, property, level
    pub references: ByKey<ByKey<ByKey<Reference>>>,
    /// model, material, property
    pub predictions: ByKey<ByKey<ByKey<Prediction>>>,
}

pub fn atlas() -> &'static Atlas {
    static ATLAS: OnceLock<Atlas> = OnceLock::new();
    ATLAS.get_or_init(|| {
        let atlas: Atlas = serde_json::from_str(ATLAS_JSON).expect("bundled response atlas");
        assert_eq!(atlas.format, "dev.lupine.response-atlas/v1");
        atlas
    })
}

/// Fingerprint of the bundled measurements.
pub fn sha256() -> &'static str {
    use sha2::{Digest, Sha256};
    static SHA: OnceLock<String> = OnceLock::new();
    SHA.get_or_init(|| {
        Sha256::digest(ATLAS_JSON.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    })
}

/// What a model is held against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Experiment,
    Pbe,
    R2Scan,
    /// Each model against the functional it was trained on.
    OwnFunctional,
}

impl Level {
    pub const ALL: [Self; 4] = [
        Self::Experiment,
        Self::OwnFunctional,
        Self::Pbe,
        Self::R2Scan,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Experiment => "Experiment",
            Self::OwnFunctional => "Its own functional",
            Self::Pbe => "PBE",
            Self::R2Scan => "r²SCAN",
        }
    }

    fn key(self, model: &Model) -> &str {
        match self {
            Self::Experiment => "experiment",
            Self::Pbe => "PBE",
            Self::R2Scan => "r2SCAN",
            Self::OwnFunctional => &model.functional,
        }
    }
}

/// An error and the parts that add up to it. A part is `None` when what it needs is not settled.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Split {
    pub total: f64,
    /// What the training functional itself gets wrong against the reference.
    pub functional: Option<f64>,
    /// The model rests at the wrong size, and that changes the answer.
    pub size: Option<f64>,
    /// The model answers wrongly even at its functional's size.
    pub response: Option<f64>,
}

impl Split {
    fn of(own: f64, at: Option<f64>, functional: Option<f64>, reference: f64) -> Self {
        let functional = functional.filter(|_| at.is_some());
        let at = at.filter(|_| functional.is_some());
        Self {
            total: own - reference,
            functional: functional.map(|f| f - reference),
            size: at.map(|a| own - a),
            response: at.zip(functional).map(|(a, f)| a - f),
        }
    }

    fn scaled(self, by: f64) -> Self {
        Self {
            total: self.total * by,
            functional: self.functional.map(|v| v * by),
            size: self.size.map(|v| v * by),
            response: self.response.map(|v| v * by),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Component {
    pub name: String,
    pub value: f64,
    pub reference: f64,
    /// How far the reference itself is uncertain.
    pub spread: f64,
    pub split: Split,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// The headline error as a fraction of the reference; positive means too stiff.
    Error(f64),
    /// The model's crystal is not stable, so there is no stiffness to compare.
    FallsApart,
    /// The reference is not good enough to judge anyone against.
    Unsettled(String),
    /// There is no reference, or the model could not be measured.
    Missing(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub verdict: Verdict,
    /// Parts of the headline error, as fractions of the reference.
    pub split: Option<Split>,
    pub components: Vec<Component>,
    /// Fractional error every ten degrees over half a turn, when the property has directions.
    pub around: Vec<f64>,
    /// Uncertainty of the reference headline, as a fraction.
    pub spread: f64,
    /// The share of the reference below which an error counts as right.
    pub near: f64,
}

impl Cell {
    fn blank(verdict: Verdict) -> Self {
        Self {
            verdict,
            split: None,
            components: Vec::new(),
            around: Vec::new(),
            spread: 0.0,
            near: 0.05,
        }
    }

    /// The error below which this cell counts as right.
    pub fn close(&self) -> f64 {
        self.spread.max(self.near)
    }
}

impl Atlas {
    pub fn property(&self, key: &str) -> &Property {
        self.properties
            .iter()
            .find(|p| p.key == key)
            .unwrap_or(&self.properties[0])
    }

    pub fn reference(&self, material: &str, property: &str, level: &str) -> Option<&Reference> {
        self.references.get(material)?.get(property)?.get(level)
    }

    /// C11, C12 and C44 of a cubic crystal at one level, if they are good enough to judge against.
    pub fn settled_cubic(&self, material: &str, level: &str) -> Option<[f64; 3]> {
        let r = self.reference(material, "stiffness", level)?;
        let c = |name: &str| r.values.get(name).copied();
        (r.settled && r.values.len() == 3)
            .then(|| Some([c("C11")?, c("C12")?, c("C44")?]))
            .flatten()
    }

    pub fn prediction(&self, model: &str, material: &str, property: &str) -> Option<&Prediction> {
        self.predictions.get(model)?.get(material)?.get(property)
    }

    pub fn cell(&self, model: &Model, material: &str, property: &str, level: Level) -> Cell {
        let Some(p) = self.prediction(&model.key, material, property) else {
            return Cell::blank(Verdict::Missing("Not run.".into()));
        };
        let Some(own) = &p.own else {
            return Cell::blank(Verdict::Missing(format!(
                "The model could not be measured: {}",
                p.missing.as_deref().unwrap_or("not run")
            )));
        };
        if level == Level::Experiment
            && !self.references.values().any(|p| {
                p.get(property)
                    .is_some_and(|l| l.contains_key("experiment"))
            })
        {
            return Cell::blank(Verdict::Missing(
                "This cannot be measured, because the other packing does not exist to weigh. Compare with a functional instead.".into(),
            ));
        }
        let Some(r) = self.reference(material, property, level.key(model)) else {
            return Cell::blank(Verdict::Missing(
                "There is no reference value for this yet.".into(),
            ));
        };
        let f = self
            .reference(material, property, &model.functional)
            .filter(|f| f.settled);
        let at = match model.functional.as_str() {
            "r2SCAN" => p.at_r2scan.as_ref(),
            _ => p.at_pbe.as_ref(),
        };
        let components = own
            .values
            .iter()
            .filter_map(|(name, &value)| {
                let reference = *r.values.get(name)?;
                Some(Component {
                    name: name.clone(),
                    value,
                    reference,
                    spread: r.spread.get(name).copied().unwrap_or(0.0),
                    split: Split::of(
                        value,
                        at.and_then(|a| a.values.get(name).copied()),
                        f.and_then(|f| f.values.get(name).copied()),
                        reference,
                    ),
                })
            })
            .collect();
        let mut cell = Cell {
            components,
            ..Cell::blank(Verdict::FallsApart)
        };
        if !r.settled {
            cell.verdict = Verdict::Unsettled(r.note.clone());
            return cell;
        }
        let (Some(base), Some(own_head)) = (r.headline, own.headline) else {
            return cell;
        };
        cell.near = self.property(property).near;
        cell.spread = (r.headline_spread.unwrap_or(0.0) / base).abs();
        let split = Split::of(
            own_head,
            at.and_then(|a| a.headline),
            f.and_then(|f| f.headline),
            base,
        )
        .scaled(1.0 / base.abs());
        cell.verdict = Verdict::Error(split.total);
        cell.split = Some(split);
        if let (Some(mine), Some(theirs)) = (&own.profile, &r.profile) {
            cell.around = mine.iter().zip(theirs).map(|(a, b)| a / b - 1.0).collect();
        }
        cell
    }

    /// How far the model's own number moves when the strain is halved, as a share of the reference.
    /// A large value means the model's energy surface is rough, not that its answer is precise.
    pub fn roughness(&self, model: &Model, material: &str, property: &str, level: Level) -> f64 {
        let Some(step) = self
            .prediction(&model.key, material, property)
            .and_then(|p| p.step.as_ref())
        else {
            return 0.0;
        };
        self.cell(model, material, property, level)
            .components
            .iter()
            .filter_map(|c| Some(step.get(&c.name)?.abs() / c.reference.abs().max(1e-9)))
            .fold(0.0, f64::max)
    }

    /// One or two plain sentences: how wrong, which way, and where it comes from.
    pub fn why(&self, model: &Model, material: &str, property: &str, level: Level) -> String {
        let cell = self.cell(model, material, property, level);
        let prop = self.property(property);
        let name = functional_label(&model.functional);
        let e = match &cell.verdict {
            Verdict::Unsettled(note) => {
                return format!(
                    "Not judged. The reference is not settled: {}.",
                    note.trim_end_matches('.')
                );
            }
            Verdict::Missing(note) => return note.clone(),
            Verdict::FallsApart => {
                return "In this model the crystal falls apart: some small strain lowers its energy, so it has no stiffness to compare. The numbers below show which shear fails.".into();
            }
            Verdict::Error(e) => *e,
        };
        let close = cell.close();
        let word = |v: f64| if v > 0.0 { &prop.high } else { &prop.low };
        if e < -1.0 && !prop.flip.is_empty() {
            return prop.flip.clone();
        }
        let head = if e.abs() <= close {
            format!("Right to within {}.", percent(e.abs().max(0.01)))
        } else {
            let mut w = word(e).to_string();
            if let Some(first) = w.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            format!("{w} by {}.", percent(e.abs()))
        };
        let Some(Split {
            functional: Some(functional),
            size: Some(size),
            response: Some(response),
            ..
        }) = cell.split
        else {
            let measured_at_its_size = self
                .prediction(&model.key, material, property)
                .is_some_and(|p| p.at_pbe.is_some() || p.at_r2scan.is_some());
            if !measured_at_its_size {
                return head;
            }
            return format!(
                "{head} Where the error comes from cannot be split, because {name} itself is not settled here."
            );
        };
        let parts = [
            (functional, format!("{name} itself")),
            (size, "the model's crystal resting at the wrong size".into()),
            (
                response,
                "the model's own answer at the right size".to_string(),
            ),
        ];
        let small = close.min(cell.near);
        let biggest = parts.iter().map(|p| p.0.abs()).fold(0.0, f64::max);
        if e.abs() <= close {
            return if biggest > 2.0 * close {
                let up = parts.iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                let down = parts.iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                format!(
                    "{head} But two errors cancel: {} from {} and {} from {}.",
                    signed(up.0),
                    up.1,
                    signed(down.0),
                    down.1
                )
            } else {
                head
            };
        }
        let mut same: Vec<_> = parts
            .iter()
            .filter(|p| p.0 * e > 0.0 && p.0.abs() > small)
            .collect();
        same.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
        let against: Vec<_> = parts
            .iter()
            .filter(|p| p.0 * e < 0.0 && p.0.abs() > small)
            .collect();
        let mut text = match same.as_slice() {
            [] => format!("{head} Several small parts add up; none stands out."),
            [one] => format!("{head} It comes from {} ({}).", one.1, signed(one.0)),
            [one, rest @ ..] => format!(
                "{head} Mostly {} ({}), then {}.",
                one.1,
                signed(one.0),
                rest.iter()
                    .map(|p| format!("{} ({})", p.1, signed(p.0)))
                    .collect::<Vec<_>>()
                    .join(" and ")
            ),
        };
        if let Some(a) = against.first() {
            text.push_str(&format!(
                " It would look worse without {}, which pulls the other way ({}).",
                a.1,
                signed(a.0)
            ));
        }
        text
    }
}

pub fn functional_label(key: &str) -> &str {
    if key == "r2SCAN" { "r²SCAN" } else { key }
}

pub fn percent(v: f64) -> String {
    if v.abs() < 0.0195 && v != 0.01 {
        format!("{:.1}%", v * 100.0)
    } else {
        format!("{:.0}%", v * 100.0)
    }
    .replace('-', "−")
}

pub fn signed(v: f64) -> String {
    let places = usize::from(v.abs() < 0.0195);
    if v.abs() < 0.0005 {
        return "0%".into();
    }
    format!("{:+.places$}%", v * 100.0).replace('-', "−")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_add_up_and_unsettled_references_judge_nobody() {
        let a = atlas();
        for model in &a.models {
            for material in &a.materials {
                for property in &a.properties {
                    for level in Level::ALL {
                        let c = a.cell(model, &material.key, &property.key, level);
                        for s in c.split.iter().chain(c.components.iter().map(|c| &c.split)) {
                            if let (Some(f), Some(z), Some(r)) = (s.functional, s.size, s.response)
                            {
                                assert!((f + z + r - s.total).abs() < 1e-9 * (1.0 + s.total.abs()));
                            }
                        }
                        let r = a.reference(&material.key, &property.key, level.key(model));
                        if r.is_some_and(|r| !r.settled) {
                            assert!(!matches!(c.verdict, Verdict::Error(_)));
                        }
                        assert!(!a.why(model, &material.key, &property.key, level).is_empty());
                    }
                }
            }
        }
    }
}
