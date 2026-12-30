//! The elastic matrix: one disc for every model and crystal, and why the chosen one is wrong.
//!
//! Reading a disc: its colour is the overall error (blue too soft, red too stiff, gold right).
//! Its outline is the same error by direction, against the thin ring that marks no error.

use super::*;
use crate::response::{
    Atlas, Cell, Level, Material, Model, Property, Split, Verdict, atlas, functional_label,
    percent, signed,
};
use nsh_core::canvas::{CanvasTextAlign as Align, CanvasTextBaseline as Baseline};
use std::cell::Cell as Slot;
use std::f32::consts::{PI, TAU};

const RIGHT: Rgba = rgb(0xe3cd8b);
const SOFT_PALE: Rgba = rgb(0xb9d8e6);
const SOFT: Rgba = rgb(0x17648d);
const STIFF_PALE: Rgba = rgb(0xf0bea3);
const STIFF: Rgba = rgb(0xa92f19);

#[derive(Clone, Copy, PartialEq)]
struct Choice {
    property: usize,
    level: Level,
    model: usize,
    /// A crystal the 15-metal study does not know, kept until another metal is stepped to.
    beyond: Option<(usize, usize)>,
    /// Show earlier versions beside the newest of each family.
    older: bool,
}

thread_local! {
    /// The choice outlives the page, which is rebuilt when the window or the lens changes.
    static LAST: Slot<Choice> = const {
        Slot::new(Choice { property: 0, level: Level::Experiment, model: 0, beyond: None, older: false })
    };
}

#[derive(Clone, Copy)]
struct State {
    desk: Desk,
    choice: Signal<Choice>,
}

impl State {
    fn new(desk: Desk) -> Self {
        Self {
            desk,
            choice: signal(LAST.get()),
        }
    }

    fn change(self, f: impl FnOnce(&mut Choice)) {
        let mut next = self.choice.get_untracked();
        f(&mut next);
        LAST.set(next);
        self.choice.set(next);
    }

    /// The 36 entries of the chosen model and of the level it is compared with, if that is settled.
    fn grids(self) -> Option<(&'static [f64], &'static [f64])> {
        let (a, model, material) = (atlas(), self.model(), self.material());
        let level = match self.choice.get().level {
            Level::Experiment => "experiment",
            Level::Pbe => "PBE",
            Level::R2Scan => "r2SCAN",
            Level::OwnFunctional => &model.functional,
        };
        let mine = a.prediction(&model.key, &material.key, &self.property().key)?;
        let mine = mine.own.as_ref()?.grid.as_deref()?;
        let theirs = a.reference(&material.key, &self.property().key, level)?;
        let settled = theirs.settled;
        settled.then_some((mine, theirs.grid.as_deref()?))
    }

    fn property(self) -> &'static Property {
        &atlas().properties[self.choice.get().property]
    }

    fn model(self) -> &'static Model {
        &atlas().models[self.choice.get().model]
    }

    fn material_index(self) -> usize {
        let at = self.desk.selected_element.get();
        if let Some((m, from)) = self.choice.get().beyond
            && from == at
        {
            return m;
        }
        self.desk.geometry_study.with(|g| {
            g.elements
                .get(at)
                .and_then(|e| atlas().materials.iter().position(|m| m.key == e.element))
                .unwrap_or(0)
        })
    }

    fn material(self) -> &'static Material {
        &atlas().materials[self.material_index()]
    }

    fn choose(self, model: usize, material: usize) {
        let key = &atlas().materials[material].key;
        let known = self
            .desk
            .geometry_study
            .with_untracked(|g| g.index_of_element(key));
        if let Some(i) = known {
            self.desk.selected_element.set(i);
        }
        let from = self.desk.selected_element.get_untracked();
        self.change(|c| {
            c.model = model;
            c.beyond = known.is_none().then_some((material, from));
        });
    }

    fn cell(self) -> Cell {
        atlas().cell(
            self.model(),
            &self.material().key,
            &self.property().key,
            self.choice.get().level,
        )
    }
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let l = |x: f32, y: f32| x + (y - x) * t;
    Rgba {
        r: l(a.r, b.r),
        g: l(a.g, b.g),
        b: l(a.b, b.b),
        a: 1.0,
    }
}

/// Colours and sizes are drawn for a property where 5% counts as right; others are scaled to that.
fn stretch(cell: &Cell) -> f64 {
    0.05 / cell.near
}

fn tint(error: f64, close: f64) -> Rgba {
    if error.abs() <= close {
        return RIGHT;
    }
    let t = ((error.abs() - close) / 0.35).clamp(0.0, 1.0) as f32;
    if error > 0.0 {
        mix(STIFF_PALE, STIFF, t)
    } else {
        mix(SOFT_PALE, SOFT, t)
    }
}

fn words(p: Painter, s: &str, x: f32, y: f32, align: Align, size: u32, color: Rgba) -> Painter {
    p.font(&format!("600 {size}px system-ui"))
        .fill_color(color)
        .text_align(align)
        .text_baseline(Baseline::Middle)
        .fill_text(s, x, y)
}

fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Points> {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

/// Outline of a disc whose radius grows where the model is too stiff and shrinks where too soft.
fn outline(mut p: Painter, x: f32, y: f32, ring: f32, around: &[f64]) -> Painter {
    p = p.begin_path();
    let n = around.len() * 2;
    for i in 0..n {
        let e = around[i % around.len()] as f32;
        let r = ring * (1.0 + e * 1.15).clamp(0.34, 1.62);
        let t = i as f32 / n as f32 * TAU;
        let (px, py) = (x + r * t.sin(), y - r * t.cos());
        p = if i == 0 {
            p.move_to(px, py)
        } else {
            p.line_to(px, py)
        };
    }
    p.close_path()
}

fn disc(mut p: Painter, cell: &Cell, x: f32, y: f32, ring: f32) -> Painter {
    match &cell.verdict {
        Verdict::Error(e) => {
            let k = stretch(cell);
            p = p.fill_color(tint(*e * k, cell.close() * k));
            p = if cell.around.is_empty() {
                let r = ring * (1.0 + (*e * k) as f32 * 1.15).clamp(0.34, 1.62);
                p.begin_path().arc(x, y, r, 0.0, TAU).fill()
            } else {
                outline(p, x, y, ring, &cell.around).fill()
            };
            p.stroke_color(INK.alpha(0.55))
                .line_width(0.9)
                .begin_path()
                .arc(x, y, ring, 0.0, TAU)
                .stroke()
        }
        Verdict::FallsApart => {
            let d = ring * 0.70;
            p.stroke_color(RUST)
                .line_width(1.8)
                .begin_path()
                .arc(x, y, ring, 0.0, TAU)
                .stroke()
                .begin_path()
                .move_to(x - d, y + d)
                .line_to(x + d, y - d)
                .stroke()
        }
        Verdict::Unsettled(_) => {
            p = p.stroke_color(BORDER).line_width(0.9);
            for k in [-0.5_f32, 0.0, 0.5] {
                let h = ring * (1.0 - k * k).sqrt() * 0.707;
                let c = ring * k * 0.707;
                p = p
                    .begin_path()
                    .move_to(x + c - h, y + c + h)
                    .line_to(x + c + h, y + c - h)
                    .stroke();
            }
            p.begin_path().arc(x, y, ring, 0.0, TAU).stroke()
        }
        Verdict::Missing(_) => p
            .fill_color(BORDER)
            .begin_path()
            .arc(x, y, 1.6, 0.0, TAU)
            .fill(),
    }
}

/// Where every disc goes, for a given width.
struct Layout {
    left: f32,
    top: f32,
    step: f32,
    columns: Vec<f32>,
    rows: Vec<f32>,
    groups: Vec<(f32, String)>,
    right: f32,
    height: f32,
}

const TYPICAL: f32 = 58.0;

impl Layout {
    fn new(a: &Atlas, width: f32, older: bool) -> Self {
        let gap = |m: &Material, last: &Material| m.metal_block() != last.metal_block();
        let gaps = a.materials.windows(2).filter(|w| gap(&w[1], &w[0])).count() as f32;
        let left = if width < 620.0 { 118.0 } else { 144.0 };
        let step = ((width - left - TYPICAL - gaps * 10.0) / a.materials.len() as f32)
            .clamp(20.0, 44.0)
            .floor();
        let mut x = left;
        let mut columns = Vec::new();
        for (i, m) in a.materials.iter().enumerate() {
            if i > 0 && gap(m, &a.materials[i - 1]) {
                x += 10.0;
            }
            columns.push(x + step / 2.0);
            x += step;
        }
        let high = step.min(28.0); // thirty models on one screen
        let mut y = 40.0;
        let mut rows = Vec::new();
        let mut groups = Vec::new();
        for functional in ["PBE", "r2SCAN"] {
            groups.push((
                y + 9.0,
                format!("Trained on {}", functional_label(functional)),
            ));
            y += 20.0;
            for m in &a.models {
                if m.functional == functional && (older || !m.older) {
                    rows.push(y + high / 2.0);
                    y += high;
                }
            }
            y += 6.0;
        }
        Self {
            left,
            top: 40.0,
            step: high,
            columns,
            rows,
            groups,
            right: x,
            height: y,
        }
    }

    /// Model indices in the order they are drawn.
    fn order(a: &Atlas, older: bool) -> Vec<usize> {
        let of = |f: &str| {
            a.models
                .iter()
                .enumerate()
                .filter(|(_, m)| m.functional == f && (older || !m.older))
                .map(|(i, _)| i)
                .collect::<Vec<_>>()
        };
        [of("PBE"), of("r2SCAN")].concat()
    }

    fn nearest(at: &[f32], v: f32) -> usize {
        (0..at.len())
            .min_by(|&a, &b| (at[a] - v).abs().total_cmp(&(at[b] - v).abs()))
            .unwrap_or(0)
    }
}

impl Material {
    fn metal_block(&self) -> &'static str {
        match (self.metal, self.structure.as_str()) {
            (true, "fcc") => "fcc metals",
            (true, "bcc") => "bcc metals",
            _ => "beyond",
        }
    }
}

/// The middle size of error over the cells that can be judged. A crystal that falls apart counts
/// as worse than any number.
fn typical(a: &Atlas, model: &Model, property: &str, level: Level) -> Option<f64> {
    let mut e: Vec<f64> = a
        .materials
        .iter()
        .filter_map(|m| match a.cell(model, &m.key, property, level).verdict {
            Verdict::Error(e) => Some(e.abs()),
            Verdict::FallsApart => Some(f64::INFINITY),
            _ => None,
        })
        .collect();
    e.sort_by(f64::total_cmp);
    (!e.is_empty()).then(|| e[e.len() / 2])
}

fn matrix(s: State) -> CanvasView {
    let area = signal(760.0_f32);
    canvas(move || {
        let a = atlas();
        let at = Layout::new(a, area.get(), s.choice.get().older);
        let c = s.choice.get();
        let property = &s.property().key;
        let chosen = s.material_index();
        let mut p = Painter::new();
        let mut last = "";
        for (i, m) in a.materials.iter().enumerate() {
            let x = at.columns[i];
            let on = i == chosen;
            if on {
                p = p.fill_color(WASH).fill_rect(
                    px(x - at.step / 2.0),
                    px(at.top - 21.0),
                    px(at.step),
                    px(at.height - at.top + 18.0),
                );
            }
            if m.metal_block() != last {
                last = m.metal_block();
                p = words(p, last, x - at.step / 2.0, 8.0, Align::Left, 11, MUTED);
            }
            p = words(
                p,
                &m.key,
                x,
                at.top - 10.0,
                Align::Center,
                if at.step < 26.0 { 11 } else { 13 },
                if on { TEAL } else { INK },
            );
        }
        p = words(
            p,
            "typical",
            at.right + TYPICAL - 6.0,
            at.top - 10.0,
            Align::Right,
            11,
            MUTED,
        );
        for (y, text) in &at.groups {
            p = words(p, text, 0.0, *y, Align::Left, 11, MUTED);
            p = p
                .fill_color(LINE)
                .fill_rect(px(at.left), px(*y), px(at.right - at.left), px(1.0));
        }
        for (row, &model) in Layout::order(a, c.older).iter().enumerate() {
            let y = at.rows[row];
            let m = &a.models[model];
            let on = model == c.model;
            p = words(
                p,
                m.label.trim_end_matches(" PBE").trim_end_matches(" r2SCAN"),
                at.left - 10.0,
                y,
                Align::Right,
                12,
                if on { TEAL } else { INK },
            );
            for (i, material) in a.materials.iter().enumerate() {
                let cell = a.cell(m, &material.key, property, c.level);
                p = disc(p, &cell, at.columns[i], y, at.step * 0.29);
                if on && i == chosen {
                    p = p.stroke_color(TEAL).line_width(2.0).stroke_rect(bounds(
                        at.columns[i] - at.step / 2.0,
                        y - at.step / 2.0,
                        at.step,
                        at.step,
                    ));
                }
            }
            if let Some(t) = typical(a, m, property, c.level) {
                p = words(
                    p,
                    &if t.is_finite() {
                        percent(t)
                    } else {
                        "fails".into()
                    },
                    at.right + TYPICAL - 6.0,
                    y,
                    Align::Right,
                    12,
                    if on { TEAL } else { MUTED },
                );
            }
        }
        p
    })
    .w_full()
    .h(move || px(Layout::new(atlas(), area.get(), s.choice.get().older).height))
    .on_layout(move |b: &Bounds<Points>| area.set(b.size.width.0))
    .cursor(Cursor::Pointer)
    .role(AccessibilityRole::Adjustable)
    .label(move || {
        format!(
            "{} of {} in {}. {}",
            s.property().label,
            s.material().label,
            s.model().label,
            why(s)
        )
    })
    .on_press(move |e: &PressEvent| {
        if e.clicks == 0 {
            s.desk.step_element(1);
            return;
        }
        let a = atlas();
        let older = s.choice.get_untracked().older;
        let at = Layout::new(a, area.get_untracked(), older);
        let row = Layout::nearest(&at.rows, e.position.y.0);
        let model = if e.position.y.0 < at.top {
            s.choice.get_untracked().model
        } else {
            Layout::order(a, older)[row]
        };
        let column = if e.position.x.0 < at.left {
            s.material_index()
        } else {
            Layout::nearest(&at.columns, e.position.x.0)
        };
        s.choose(model, column);
    })
}

fn why(s: State) -> String {
    atlas().why(
        s.model(),
        &s.material().key,
        &s.property().key,
        s.choice.get().level,
    )
}

fn key_item(draw: impl Fn(Painter) -> Painter + 'static, label: impl Into<String>) -> View {
    row()
        .gap(px(6.0))
        .child(canvas(move || draw(Painter::new())).size(px(20.0)))
        .child(body(label.into(), 12.2, MUTED))
}

/// A cell with nothing but a verdict, for the key.
fn sample(verdict: Verdict) -> Cell {
    Cell {
        verdict,
        split: None,
        components: Vec::new(),
        around: Vec::new(),
        spread: 0.0,
        near: 0.05,
    }
}

/// Only a stiffness differs from one direction to the next, and only it can fail outright.
fn has_directions(property: &Property) -> bool {
    atlas()
        .predictions
        .values()
        .flat_map(|m| m.values())
        .filter_map(|p| p.get(&property.key)?.own.as_ref())
        .any(|r| r.profile.is_some())
}

fn key(s: State) -> AnyElement {
    dynamic(move || {
        let property = s.property();
        Some(
            row()
                .flex_wrap()
                .gap(px(14.0))
                .child(key_item(
                    move |p| disc(p, &sample(Verdict::Error(-0.35)), 10.0, 10.0, 7.0),
                    property.low.clone(),
                ))
                .child(key_item(
                    move |p| disc(p, &sample(Verdict::Error(0.0)), 10.0, 10.0, 7.0),
                    "right",
                ))
                .child(key_item(
                    move |p| disc(p, &sample(Verdict::Error(0.3)), 10.0, 10.0, 6.0),
                    property.high.clone(),
                ))
                .children(has_directions(property).then(|| {
                    key_item(
                        move |p| disc(p, &sample(Verdict::FallsApart), 10.0, 10.0, 7.0),
                        "crystal falls apart",
                    )
                }))
                .child(key_item(
                    move |p| {
                        disc(
                            p,
                            &sample(Verdict::Unsettled(String::new())),
                            10.0,
                            10.0,
                            7.0,
                        )
                    },
                    "reference not settled",
                )),
        )
    })
}

fn choices(s: State) -> View {
    let group = |name: &'static str| {
        row()
            .flex_wrap()
            .gap(px(4.0))
            .child(strong(name, 12.6, MUTED).pr(px(5.0)))
    };
    row()
        .flex_wrap()
        .gap(px(18.0))
        .child(
            group("Property").children(atlas().properties.iter().enumerate().map(|(i, p)| {
                switch(
                    p.label.as_str(),
                    move || s.choice.get().property == i,
                    move || s.change(|c| c.property = i),
                    false,
                )
            })),
        )
        .child(group("Compared with").children(Level::ALL.map(|level| {
            switch(
                level.label(),
                move || s.choice.get().level == level,
                move || {
                    use crate::geometry::GeometryReferenceAnchor as Anchor;
                    s.change(|c| c.level = level);
                    let anchor = match level {
                        Level::Experiment => Some(Anchor::UltrasonicExp300K),
                        Level::Pbe => Some(Anchor::Pbe0K),
                        Level::R2Scan => Some(Anchor::R2Scan0K),
                        Level::OwnFunctional => None,
                    };
                    if let Some(anchor) = anchor {
                        s.desk.configure_geometry(|g| g.reference_anchor = anchor);
                    }
                },
                false,
            )
        })))
}

/// Earlier versions stay in the matrix, out of the way until asked for.
fn versions(s: State) -> AnyElement {
    let any = atlas().models.iter().any(|m| m.older);
    dynamic(move || {
        let shown = s.choice.get().older;
        let label = if shown {
            "Show only the newest versions"
        } else {
            "Show earlier versions too"
        };
        any.then(|| {
            link(label, move || {
                s.change(|c| {
                    c.older = !shown;
                    let models = &atlas().models;
                    if shown && models[c.model].older {
                        c.model = Layout::order(atlas(), false)
                            .into_iter()
                            .find(|&i| models[i].functional == models[c.model].functional)
                            .unwrap_or(0);
                    }
                })
            })
        })
    })
}

/// The disc at reading size, with the directions named.
fn rose(s: State) -> CanvasView {
    canvas(move || {
        let cell = s.cell();
        let (x, y, ring) = (92.0, 88.0, 46.0);
        let mut p = Painter::new();
        if cell.around.is_empty() {
            return disc(p, &cell, x, y, ring);
        }
        for r in [0.5_f32, 1.5] {
            p = p
                .stroke_color(LINE)
                .line_width(1.0)
                .begin_path()
                .arc(x, y, ring * (1.0 + (r - 1.0) * 1.15), 0.0, TAU)
                .stroke();
        }
        p = disc(p, &cell, x, y, ring);
        let hex = s.material().structure == "hcp";
        let names: &[(&str, f32)] = if hex {
            &[("c", 0.0), ("a", PI / 2.0)]
        } else {
            &[("[001]", 0.0), ("[111]", 0.9553), ("[110]", PI / 2.0)]
        };
        for (name, t) in names {
            let (dx, dy) = (t.sin(), -t.cos());
            p = p
                .stroke_color(INK.alpha(0.35))
                .line_width(1.0)
                .begin_path()
                .move_to(x, y)
                .line_to(x + dx * ring * 1.6, y + dy * ring * 1.6)
                .stroke();
            let align = if *t == 0.0 {
                Align::Center
            } else {
                Align::Left
            };
            p = words(
                p,
                name,
                x + dx * ring * 1.68,
                y + dy * ring * 1.72,
                align,
                11,
                MUTED,
            );
        }
        p
    })
    .w(px(205.0))
    .h(px(172.0))
    .flex_none()
}

/// The parts of the error laid end to end, so they visibly add up to the total.
fn parts(s: State) -> CanvasView {
    let wide = signal(300.0_f32);
    canvas(move || {
        let cell = s.cell();
        let Some(split) = cell.split else {
            return Painter::new();
        };
        let Split {
            total,
            functional,
            size,
            response,
        } = split;
        let name = functional_label(&s.model().functional);
        let mut bars: Vec<(String, f64, f64)> = Vec::new();
        if let (Some(f), Some(z), Some(r)) = (functional, size, response) {
            if s.choice.get().level != Level::OwnFunctional {
                bars.push((format!("{name} itself"), 0.0, f));
            }
            bars.push(("Model's wrong size".into(), f, f + z));
            bars.push(("Model's own answer".into(), f + z, f + z + r));
        }
        bars.push(("Total".into(), 0.0, total));
        let label = 128.0;
        let room = (wide.get() - label - 44.0).max(60.0);
        let lo = bars.iter().map(|b| b.1.min(b.2)).fold(-cell.near, f64::min);
        let hi = bars.iter().map(|b| b.1.max(b.2)).fold(cell.near, f64::max);
        let at = |v: f64| label + 4.0 + ((v - lo) / (hi - lo)) as f32 * room;
        let close = cell.close();
        let tall = bars.len() as f32 * 25.0;
        let (l, r) = (at((-close).max(lo)), at(close.min(hi)));
        let mut p = Painter::new().fill_color(RIGHT.alpha(0.42)).fill_rect(
            px(l),
            px(0.0),
            px(r - l),
            px(tall),
        );
        for (i, (text, from, to)) in bars.iter().enumerate() {
            let y = i as f32 * 25.0 + 12.5;
            let last = i + 1 == bars.len();
            p = words(
                p,
                text,
                0.0,
                y,
                Align::Left,
                12,
                if last { INK } else { MUTED },
            );
            let v = to - from;
            let (x0, x1) = (at(*from).min(at(*to)), at(*from).max(at(*to)));
            let color = if v > 0.0 { STIFF } else { SOFT };
            p = p
                .fill_color(if last { color } else { color.alpha(0.62) })
                .fill_rect(px(x0), px(y - 7.0), px((x1 - x0).max(1.5)), px(14.0));
            p = words(p, &signed(v), x1 + 6.0, y, Align::Left, 12, INK);
        }
        p.fill_color(INK)
            .fill_rect(px(at(0.0) - 0.5), px(0.0), px(1.0), px(tall))
    })
    .w_full()
    .h(move || {
        let split = s.cell().split;
        let n = match split {
            None => 0,
            Some(x) if x.response.is_none() => 1,
            Some(_) if s.choice.get().level == Level::OwnFunctional => 3,
            Some(_) => 4,
        };
        px(n as f32 * 25.0)
    })
    .on_layout(move |b: &Bounds<Points>| wide.set(b.size.width.0))
}

fn small(name: &str) -> String {
    match name {
        "L" => return "along".into(),
        "T" => return "across".into(),
        _ => {}
    }
    let mut out = String::new();
    for c in name.chars() {
        match c.to_digit(10) {
            Some(d) if name.starts_with('C') => {
                out.push(char::from_u32('₀' as u32 + d).unwrap_or(c))
            }
            _ => out.push(c),
        }
    }
    out
}

fn number(v: f64) -> String {
    beside(v, v)
}

/// `v` with as many decimals as suit `scale`, so that a value and its uncertainty line up.
fn beside(v: f64, scale: f64) -> String {
    let places = match scale.abs() {
        x if x < 20.0 => 2,
        x if x < 100.0 => 1,
        _ => 0,
    };
    format!("{v:.places$}").replace('-', "−")
}

fn table(s: State) -> AnyElement {
    dynamic(move || {
        let cell = s.cell();
        if cell.components.is_empty() {
            return None;
        }
        let judged = !matches!(cell.verdict, Verdict::Unsettled(_));
        let line_of = |a: String, b: String, c: String, d: String, color: Rgba, tone: Rgba| {
            row()
                .w_full()
                .gap(px(8.0))
                .child(strong(a, 12.6, color).w(px(72.0)))
                .child(strong(b, 12.6, color).flex_1().text_right().tabular_nums())
                .child(
                    strong(c, 12.6, color)
                        .w(px(108.0))
                        .text_right()
                        .tabular_nums(),
                )
                .child(
                    strong(d, 12.6, tone)
                        .w(px(54.0))
                        .text_right()
                        .tabular_nums(),
                )
        };
        Some(
            view()
                .w_full()
                .gap(px(3.0))
                .child(line_of(
                    s.property().unit.clone(),
                    "Model".into(),
                    s.choice.get().level.label().replace("Its own ", "Its "),
                    "Error".into(),
                    MUTED,
                    MUTED,
                ))
                .child(line())
                .children(cell.components.iter().map(|c| {
                    let e = c.split.total / c.reference.abs().max(1e-9);
                    let near = c.split.total.abs() <= c.spread.max(cell.near * c.reference.abs());
                    line_of(
                        small(&c.name),
                        beside(c.value, c.reference),
                        if c.spread > 0.0 {
                            format!(
                                "{} ± {}",
                                number(c.reference),
                                beside(c.spread, c.reference)
                            )
                        } else {
                            number(c.reference)
                        },
                        if judged { signed(e) } else { "–".into() },
                        INK,
                        if near || !judged {
                            MUTED
                        } else if e > 0.0 {
                            STIFF
                        } else {
                            SOFT
                        },
                    )
                })),
        )
    })
}

/// The whole 6×6 table: which entries symmetry ties together, and how each one is wrong.
fn six_by_six(s: State) -> AnyElement {
    dynamic(move || {
        let c = s.choice.get();
        let (material, property, model) = (s.material(), s.property(), s.model());
        let level = match c.level {
            Level::Experiment => "experiment",
            Level::Pbe => "PBE",
            Level::R2Scan => "r2SCAN",
            Level::OwnFunctional => &model.functional,
        };
        let a = atlas();
        let mine = a
            .prediction(&model.key, &material.key, &property.key)?
            .own
            .as_ref()?
            .grid
            .as_ref()?;
        let r = a.reference(&material.key, &property.key, level)?;
        let theirs = r.grid.as_ref()?;
        let settled = r.settled;
        let step = 38.0;
        Some(
            view()
                .gap(px(6.0))
                .min_w(px(0.0))
                .child(strong("All 36 entries", 13.0, INK))
                .child(
                    canvas(move || {
                        let mut p = Painter::new();
                        let largest = theirs.iter().fold(1.0_f64, |m, v| m.max(v.abs()));
                        for i in 0..6 {
                            for j in 0..6 {
                                let (x, y) = (j as f32 * step, i as f32 * step);
                                let (a, b) = (mine[i * 6 + j], theirs[i * 6 + j]);
                                if b.abs() < 0.01 * largest {
                                    p = p
                                        .fill_color(LINE)
                                        .begin_path()
                                        .arc(x + step / 2.0, y + step / 2.0, 1.8, 0.0, TAU)
                                        .fill();
                                    continue;
                                }
                                let e = a / b - 1.0;
                                let color = if settled { tint(e, 0.05) } else { PAPER_WASH };
                                p = p.fill_color(color).fill_rect(
                                    px(x + 1.0),
                                    px(y + 1.0),
                                    px(step - 2.0),
                                    px(step - 2.0),
                                );
                                let dark = settled && e.abs() > 0.24;
                                p = words(
                                    p,
                                    &format!("{a:.0}").replace('-', "−"),
                                    x + step / 2.0,
                                    y + step / 2.0,
                                    Align::Center,
                                    12,
                                    if dark { PANEL } else { INK },
                                );
                            }
                        }
                        p
                    })
                    .size(px(step * 6.0)),
                )
                .child(body(
                    "The model's stiffness in GPa, coloured by its error. Dots are zero by symmetry.",
                    12.0,
                    MUTED,
                )),
        )
    })
}

/// Atoms of the usual box, in fractions of its edges.
fn basis(structure: &str) -> &'static [[f32; 3]] {
    match structure {
        "bcc" => &[[0.0; 3], [0.5; 3]],
        "hcp" => &[[0.0; 3], [1.0 / 3.0, 2.0 / 3.0, 0.5]],
        "diamond" => &[
            [0.0; 3],
            [0.0, 0.5, 0.5],
            [0.5, 0.0, 0.5],
            [0.5, 0.5, 0.0],
            [0.25; 3],
            [0.25, 0.75, 0.75],
            [0.75, 0.25, 0.75],
            [0.75, 0.75, 0.25],
        ],
        "rocksalt" => &[
            [0.0; 3],
            [0.0, 0.5, 0.5],
            [0.5, 0.0, 0.5],
            [0.5, 0.5, 0.0],
            [0.5; 3],
            [0.5, 0.0, 0.0],
            [0.0, 0.5, 0.0],
            [0.0, 0.0, 0.5],
        ],
        _ => &[[0.0; 3], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5], [0.5, 0.5, 0.0]],
    }
}

/// The two ways of shearing the crystal: stretch one side while the other shrinks, or slide.
#[derive(Clone, Copy, PartialEq)]
enum Push {
    Stretch,
    Slide,
}

impl Push {
    fn modulus(self, grid: &[f64]) -> f64 {
        match self {
            Push::Stretch => (grid[0] - grid[1]) / 2.0,
            Push::Slide => grid[21],
        }
    }

    fn name(self) -> &'static str {
        match self {
            Push::Stretch => "C′",
            Push::Slide => "C₄₄",
        }
    }

    fn deform(self, v: [f32; 3], by: f32) -> [f32; 3] {
        match self {
            Push::Stretch => [v[0] * (1.0 + by / 2.0), v[1] * (1.0 - by / 2.0), v[2]],
            Push::Slide => [v[0] + by * (v[2] + 0.5), v[1], v[2]],
        }
    }

    /// Looks almost straight at the face that changes shape.
    fn camera(self) -> [f32; 4] {
        use crate::molecule::{quat_from_axis_angle as turn, quat_mul};
        match self {
            Push::Stretch => quat_mul(turn([1.0, 0.0, 0.0], -0.26), turn([0.0, 1.0, 0.0], 0.24)),
            Push::Slide => quat_mul(turn([1.0, 0.0, 0.0], -1.32), turn([0.0, 0.0, 1.0], -0.24)),
        }
    }
}

const PUSHED: f32 = 0.34;

/// The chosen crystal and its reference under one and the same push.
fn shear(s: State, push: Signal<Push>, camera: Signal<[f32; 4]>) -> View {
    let drag = signal(None::<((f32, f32), [f32; 4])>);
    let extent = signal((0.0_f32, 0.0_f32));
    let pair = move || {
        let grids = s.grids()?;
        let way = push.get();
        Some((way.modulus(grids.0), way.modulus(grids.1)))
    };
    let size = |v: f64| {
        let places = usize::from(v.abs() < 20.0);
        format!("{v:.places$}").replace('-', "−")
    };
    let says = move || {
        let Some((mine, theirs)) = pair() else {
            return String::new();
        };
        let name = push.get().name();
        if mine <= 0.0 {
            return format!(
                "The model's crystal does not push back at all ({name} {}), so it would not stop.",
                size(mine)
            );
        }
        let ratio = theirs / mine;
        let gives = if (ratio - 1.0).abs() < 0.05 {
            "gives as much as it should".to_owned()
        } else if ratio >= 2.0 {
            format!("gives {ratio:.1} times as much as it should")
        } else if ratio > 1.0 {
            format!("gives {:.0}% more than it should", (ratio - 1.0) * 100.0)
        } else {
            format!("gives {:.0}% less than it should", (1.0 - ratio) * 100.0)
        };
        format!(
            "The model {gives}: {name} is {} GPa, not {}.",
            size(mine),
            size(theirs)
        )
    };
    let picture = canvas(move || {
        let (w, h) = extent.get();
        let mut p = Painter::new();
        let Some((mine, theirs)) = pair() else {
            return p;
        };
        if w < 60.0 {
            return p;
        }
        let way = push.get();
        let q = camera.get();
        let hex = s.material().structure == "hcp";
        // Box edges, in units of the box, centred on the origin.
        let place = |f: [f32; 3]| {
            let v = [f[0] - 0.5, f[1] - 0.5, f[2] - 0.5];
            if hex {
                [v[0] - 0.5 * v[1], 0.866 * v[1], 1.2 * v[2]]
            } else {
                v
            }
        };
        let given = if mine > 0.0 {
            (PUSHED * (theirs / mine) as f32).min(0.95)
        } else {
            0.95
        };
        let turned =
            |f: [f32; 3], by: f32| crate::molecule::quat_rotate_vec3(q, way.deform(place(f), by));
        // Both boxes always fit the frame.
        let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
        for corner in 0..8 {
            let f = [0, 1, 2].map(|k| (corner >> k & 1) as f32);
            for v in [turned(f, given), turned(f, PUSHED)] {
                for k in 0..2 {
                    low[k] = low[k].min(v[k]);
                    high[k] = high[k].max(v[k]);
                }
            }
        }
        let fit = |k: usize, room: f32| (room - 30.0) / (high[k] - low[k] + 0.14);
        let scale = fit(0, w).min(fit(1, h));
        let middle = [0, 1].map(|k| (low[k] + high[k]) / 2.0);
        let show = |f: [f32; 3], by: f32| {
            let v = turned(f, by);
            (
                w / 2.0 + (v[0] - middle[0]) * scale,
                h / 2.0 - (v[1] - middle[1]) * scale,
                v[2],
            )
        };
        let edges = |mut p: Painter, by: f32| {
            for axis in 0..3 {
                for corner in 0..4 {
                    let mut a = [0.0_f32; 3];
                    a[(axis + 1) % 3] = (corner & 1) as f32;
                    a[(axis + 2) % 3] = (corner >> 1) as f32;
                    let mut b = a;
                    b[axis] = 1.0;
                    let (a, b) = (show(a, by), show(b, by));
                    p = p.begin_path().move_to(a.0, a.1).line_to(b.0, b.1).stroke();
                }
            }
            p
        };
        let error = mine / theirs - 1.0;
        let color = tint(error, 0.05);
        let mut atoms = Vec::new();
        for (n, b) in basis(&s.material().structure).iter().enumerate() {
            // Atoms on a face are drawn on the opposite face as well.
            let ends = b.map(|v| if v == 0.0 { 2 } else { 1 });
            for i in 0..ends[0] {
                for j in 0..ends[1] {
                    for k in 0..ends[2] {
                        let at = [b[0] + i as f32, b[1] + j as f32, b[2] + k as f32];
                        atoms.push((show(at, given), n));
                    }
                }
            }
        }
        atoms.sort_by(|a, b| a.0.2.total_cmp(&b.0.2));
        p = edges(p.stroke_color(color).line_width(2.2), given);
        let other = s.material().structure == "rocksalt";
        for ((x, y, _), n) in atoms {
            let r = scale * if other && n >= 4 { 0.045 } else { 0.07 };
            p = p
                .fill_color(color)
                .begin_path()
                .arc(x, y, r, 0.0, TAU)
                .fill()
                .stroke_color(PANEL)
                .line_width(1.0)
                .begin_path()
                .arc(x, y, r, 0.0, TAU)
                .stroke();
        }
        edges(p.stroke_color(INK).line_width(1.2), PUSHED)
    })
    .w_full()
    .h(px(240.0))
    .on_layout(move |b: &Bounds<Points>| extent.set((b.size.width.0, b.size.height.0)))
    .cursor(move || {
        if drag.get().is_some() {
            Cursor::Grabbing
        } else {
            Cursor::Grab
        }
    })
    .label(says)
    .on_press_down(move |e: &PressEvent| {
        drag.set(Some((
            (e.position.x.0, e.position.y.0),
            camera.get_untracked(),
        )));
    })
    .on_mouse_move(move |e: &MouseEvent| {
        let Some((start, from)) = drag.get_untracked() else {
            return;
        };
        if e.pressed_button.is_none() && e.pressure <= 0.0 {
            drag.set(None);
            return;
        }
        let (w, h) = extent.get_untracked();
        let to = (e.position.x.0, e.position.y.0);
        camera.set(crate::molecule::arcball_drag_quat(start, to, w, h, from));
    })
    .on_press_up(move |_: &PressEvent| drag.set(None));
    let way = move |label: &'static str, to: Push| {
        switch(
            label,
            move || push.get() == to,
            move || {
                push.set(to);
                camera.set(to.camera());
            },
            false,
        )
    };
    surface()
        .p(px(18.0))
        .gap(px(10.0))
        .child(strong("The same push on both", 14.6, INK))
        .child(
            row()
                .gap(px(4.0))
                .child(way("Stretch", Push::Stretch))
                .child(way("Slide", Push::Slide)),
        )
        .child(picture)
        .child(body(says, 13.0, INK).min_w(px(0.0)))
        .child(
            body(
                "Coloured crystal: the model. Black box: the reference. Drawn far larger than real; drag to turn.",
                12.0,
                MUTED,
            )
            .min_w(px(0.0)),
        )
}

/// How far the numbers themselves can be trusted.
fn footing(s: State) -> AnyElement {
    dynamic(move || {
        let c = s.choice.get();
        let (material, property, model) = (s.material(), s.property(), s.model());
        let a = atlas();
        let p = a.prediction(&model.key, &material.key, &property.key)?;
        let largest = |v: &Option<std::collections::BTreeMap<String, f64>>| {
            v.as_ref()
                .map(|v| v.values().fold(0.0_f64, |m, x| m.max(x.abs())))
        };
        let mut lines = Vec::new();
        let mut arithmetic = Vec::new();
        if let Some(v) = largest(&p.fp32) {
            arithmetic.push(format!(
                "32-bit arithmetic moves it by {v:.2} {}",
                property.unit
            ));
        }
        if let Some(v) = largest(&p.step) {
            arithmetic.push(format!("a shorter strain step by {v:.2} {}", property.unit));
        }
        if !arithmetic.is_empty() {
            lines.push(format!("Numerical error: {}.", arithmetic.join(", ")));
        }
        if a.roughness(model, &material.key, &property.key, c.level) > 0.1 {
            lines.push("This model's energy surface is rough here: its answer depends on how small the nudge is, so read it as approximate.".into());
        }
        let level = match c.level {
            Level::Experiment => "experiment",
            Level::Pbe => "PBE",
            Level::R2Scan => "r2SCAN",
            Level::OwnFunctional => &model.functional,
        };
        if let Some(r) = a.reference(&material.key, &property.key, level) {
            lines.push(format!("Reference: {} ({}).", r.source, r.note));
        }
        Some(
            view().gap(px(5.0)).min_w(px(0.0)).children(
                lines
                    .into_iter()
                    .map(|l| body(l, 12.2, MUTED).min_w(px(0.0))),
            ),
        )
    })
}

fn panel(s: State, stacked: bool) -> View {
    surface()
        .p(px(18.0))
        .gap(px(13.0))
        .selectable(true)
        .child(
            view()
                .gap(px(2.0))
                .min_w(px(0.0))
                .child(
                    strong(
                        move || format!("{} in {}", s.material().label, s.model().label),
                        20.0,
                        INK,
                    )
                    .role(AccessibilityRole::Header)
                    .min_w(px(0.0)),
                )
                .child(body(
                    move || {
                        let m = s.model();
                        format!(
                            "{} · trained on {}, computed with {}",
                            s.material().structure,
                            m.data,
                            functional_label(&m.functional)
                        )
                    },
                    12.6,
                    MUTED,
                ))
                .child(body(move || s.model().origin(), 12.6, MUTED).min_w(px(0.0)))
                .child(dynamic(move || {
                    let m = s.model();
                    let mut notes = Vec::new();
                    if m.bits == 32 {
                        notes.push("Runs in 32-bit arithmetic only.");
                    }
                    if !m.note.is_empty() {
                        notes.push(&m.note);
                    }
                    (!notes.is_empty()).then(|| body(notes.join(" "), 12.6, MUTED).min_w(px(0.0)))
                })),
        )
        .child(body(move || why(s), 15.0, INK).min_w(px(0.0)))
        .child(parts(s))
        .child(if stacked {
            row()
                .flex_wrap()
                .items_start()
                .gap(px(34.0))
                .child(
                    view()
                        .w(px(360.0))
                        .gap(px(13.0))
                        .child(rose(s))
                        .child(table(s)),
                )
                .child(six_by_six(s))
        } else {
            view()
                .gap(px(13.0))
                .min_w(px(0.0))
                .child(rose(s))
                .child(table(s))
                .child(six_by_six(s))
        })
        .child(line())
        .child(footing(s))
}

/// For every model: its average error over the metals against experiment, and against its functional.
fn yardsticks(s: State) -> Vec<(&'static Model, f64, f64)> {
    let a = atlas();
    let property = &s.property().key;
    Layout::order(a, s.choice.get().older)
        .into_iter()
        .filter_map(|i| {
            let m = &a.models[i];
            let (mut e, mut f, mut n) = (0.0, 0.0, 0);
            for x in a.materials.iter().filter(|x| x.metal) {
                let one = a.cell(m, &x.key, property, Level::Experiment);
                let two = a.cell(m, &x.key, property, Level::OwnFunctional);
                let judged =
                    |c: &Cell| !matches!(c.verdict, Verdict::Unsettled(_) | Verdict::Missing(_));
                if judged(&one) && judged(&two) {
                    for (p, q) in one.components.iter().zip(&two.components) {
                        e += p.split.total.abs();
                        f += q.split.total.abs();
                        n += 1;
                    }
                }
            }
            (n > 0).then(|| (m, e / f64::from(n), f / f64::from(n)))
        })
        .collect::<Vec<_>>()
}

/// For every model: its error against experiment, and against the functional it was trained on.
fn two_yardsticks(s: State) -> View {
    let wide = signal(700.0_f32);
    let rows = move || yardsticks(s);
    let heading = move || {
        let r = rows();
        let nearer = r.iter().filter(|(_, e, f)| f < e).count();
        format!(
            "Held against their own functional, {nearer} of {} models look better and {} look worse",
            r.len(),
            r.len() - nearer
        )
    };
    surface()
        .p(px(16.0))
        .gap(px(10.0))
        .child(strong(heading, 15.0, INK).min_w(px(0.0)))
        .child(
            canvas(move || {
                let r = rows();
                let left = 150.0;
                let room = (wide.get() - left - 118.0).max(80.0);
                let top = r
                    .iter()
                    .flat_map(|x| [x.1, x.2])
                    .fold(1e-6_f64, f64::max);
                let at = |v: f64| left + (v / top) as f32 * room;
                let mut p = Painter::new();
                for (i, (m, e, f)) in r.iter().enumerate() {
                    let y = i as f32 * 21.0 + 11.0;
                    let better = f < e;
                    let color = if better { SAGE } else { RUST };
                    p = words(p, &m.label.replace("r2SCAN", "r²SCAN"), left - 12.0, y, Align::Right, 12, INK);
                    p = p
                        .fill_color(LINE)
                        .fill_rect(px(left), px(y), px(room), px(1.0))
                        .fill_color(color)
                        .fill_rect(
                            px(at(e.min(*f))),
                            px(y - 1.0),
                            px((at(e.max(*f)) - at(e.min(*f))).max(1.0)),
                            px(3.0),
                        )
                        .fill_color(PANEL)
                        .stroke_color(INK)
                        .line_width(1.4)
                        .begin_path()
                        .arc(at(*e), y + 0.5, 4.2, 0.0, TAU)
                        .fill()
                        .begin_path()
                        .arc(at(*e), y + 0.5, 4.2, 0.0, TAU)
                        .stroke()
                        .fill_color(color)
                        .begin_path()
                        .arc(at(*f), y + 0.5, 4.8, 0.0, TAU)
                        .fill();
                    p = words(
                        p,
                        &format!("{} → {}", beside(*e, top), beside(*f, top)),
                        left + room + 110.0,
                        y,
                        Align::Right,
                        12,
                        color,
                    );
                }
                p
            })
            .w_full()
            .h(move || px(rows().len() as f32 * 21.0 + 2.0))
            .on_layout(move |b: &Bounds<Points>| wide.set(b.size.width.0)),
        )
        .child(body(
            move || {
                format!(
                    "Average size of error over the metals, in {}. Open circle: against experiment. Filled: against the functional the model was trained on. Only metals settled at both levels count.",
                    s.property().unit
                )
            },
            12.2,
            MUTED,
        ).min_w(px(0.0)))
}

/// How to read a disc, until the reader has had enough of it.
fn reading(s: State) -> View {
    let open = s.desk.geometry_guide_open;
    view()
        .items_start()
        .gap(px(2.0))
        .min_w(px(0.0))
        .child(dynamic(move || {
            let directional = has_directions(s.property());
            open.get().then(|| {
            body(
                if directional { "The thin ring marks no error. Where the shape bulges past it the model is too high along that direction, where it falls short too low. Up is [001], right is [110]; for titanium up is c, right is a." } else { "The thin ring marks no error. A disc larger than its ring is too high, a smaller one too low, by as much as it differs." },
                12.2,
                MUTED,
            )
            .min_w(px(0.0))
            })
        }))
        .child(dynamic(move || {
            let label = if open.get() { "Got it" } else { "How to read a disc" };
            Some(link(label, move || open.set(!open.get_untracked())))
        }))
}

/// In a narrow window the reasons sit below the matrix, so the chosen cell is answered above it too.
fn answer(s: State) -> View {
    view()
        .gap(px(2.0))
        .min_w(px(0.0))
        .child(
            strong(
                move || format!("{} in {}", s.material().label, s.model().label),
                16.0,
                INK,
            )
            .min_w(px(0.0)),
        )
        .child(body(move || why(s), 13.6, INK).min_w(px(0.0)))
}

/// The matrix, the reason panel beside or below it, and the re-referencing comparison.
pub fn view_of(desk: Desk, stacked: bool) -> View {
    let s = State::new(desk);
    let discs = surface()
        .p(px(16.0))
        .gap(px(12.0))
        .when(stacked, |v| v.child(answer(s)).child(line()))
        .child(key(s))
        .child(matrix(s))
        .child(view().items_start().min_w(px(0.0)).child(versions(s)))
        .child(reading(s));
    let yardsticks =
        dynamic(move || (!yardsticks(s).is_empty()).then(|| two_yardsticks(s).into_element()));
    let push = signal(Push::Stretch);
    let camera = signal(Push::Stretch.camera());
    let stage = dynamic(move || {
        s.grids()
            .is_some()
            .then(|| shear(s, push, camera).into_element())
    });
    let column = || view().gap(px(14.0)).min_w(px(0.0));
    let page = column().child(choices(s));
    if stacked {
        page.child(discs)
            .child(panel(s, true))
            .child(yardsticks)
            .child(stage)
    } else {
        page.child(
            view()
                .gap(px(14.0))
                .min_w(px(0.0))
                .flex_row()
                .items_start()
                .child(column().flex_1().child(discs).child(yardsticks))
                .child(
                    column()
                        .w(px(372.0))
                        .flex_none()
                        .child(panel(s, false))
                        .child(stage),
                ),
        )
    }
}
