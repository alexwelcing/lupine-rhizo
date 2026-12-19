//! Native Canvas drawings. Point picking uses the exact plot transformation.
//! Axes are fixed across rounding orders unless the user asks to magnify.

use super::*;
use crate::{
    desk::Series,
    geometry::{ElementGeometryRow, GeometryStudy},
    simulator::{SimulatorComparison, SimulatorTraceMetric},
    study::{Analysis, Measurement, Order},
};
use lupine_engines::Sample;
use nsh_core::canvas::{CanvasTextAlign as Align, CanvasTextBaseline as Baseline};
use std::f32::consts::TAU;

const GRID: Rgba = rgb(0x1e2c3b);
const GRID_ZERO: Rgba = rgb(0x3d5269);
const AXIS: Rgba = rgb(0xa7b4c4);

fn stroke(p: Painter, a: (f32, f32), b: (f32, f32), color: Rgba, width: f32) -> Painter {
    p.stroke_color(color)
        .line_width(width)
        .begin_path()
        .move_to(a.0, a.1)
        .line_to(b.0, b.1)
        .stroke()
}

fn grid(p: Painter, a: (f32, f32), b: (f32, f32)) -> Painter {
    stroke(p, a, b, GRID, 1.0)
}

fn label(p: Painter, text: &str, x: f32, y: f32, align: Align) -> Painter {
    p.font("500 13px system-ui")
        .fill_color(AXIS)
        .text_align(align)
        .text_baseline(Baseline::Middle)
        .fill_text(text, x, y)
}

fn dot(p: Painter, x: f32, y: f32, radius: f32, color: Rgba) -> Painter {
    p.fill_color(color)
        .begin_path()
        .arc(x, y, radius, 0.0, TAU)
        .fill()
}

fn ring(p: Painter, x: f32, y: f32, color: Rgba) -> Painter {
    let p = dot(p, x, y, 7.0, NIGHT);
    let p = dot(p, x, y, 3.5, color);
    p.stroke_color(ON_NIGHT)
        .line_width(1.8)
        .begin_path()
        .arc(x, y, 7.0, 0.0, TAU)
        .stroke()
}

#[derive(Debug, Clone, Copy)]
struct Scatter {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    range: f64,
    csv_rows: Option<usize>,
    order: Order,
}

impl Scatter {
    fn new(width: f32, height: f32, study: &Analysis, zoom: bool) -> Self {
        let order = study.settings.order;
        let zoom = zoom && order == Order::SubtractFirst;
        let csv_rows = study.local().then_some(study.rows.len());
        Self {
            left: if study.local() {
                73.0
            } else if zoom {
                60.0
            } else {
                36.0
            },
            right: width - 19.0,
            top: 14.0,
            bottom: height - 56.0,
            csv_rows,
            range: if study.local() {
                let peak = study.subtract_first.max_abs_error_mev;
                let span = if zoom {
                    peak.max(0.000002)
                } else {
                    peak.max(study.round_first.max_abs_error_mev)
                        .max(study.settings.tolerance_mev)
                };
                let decade = 10.0_f64.powf(span.log10().floor());
                (span * 1.12 / decade).ceil() * decade
            } else if zoom {
                0.002
            } else if study.round_first.max_abs_error_mev > 8.0 {
                16.0
            } else {
                8.0
            },
            order,
        }
    }

    fn y(self, v: f64) -> f32 {
        self.top + (self.bottom - self.top) * (0.5 - 0.5 * (v / self.range) as f32)
    }

    fn x(self, row: usize, count: usize) -> f32 {
        let t = if count == 1 {
            0.5
        } else {
            (row - 1) as f32 / (count - 1) as f32
        };
        self.left + (self.right - self.left) * t
    }

    fn point(self, r: &Measurement) -> (f32, f32) {
        let x = if let Some(count) = self.csv_rows {
            self.x(r.pair.frame_id as usize, count)
        } else {
            self.left + (self.right - self.left) * (r.reference_gap_mev.log10() / 5.0) as f32
        };
        (x, self.y(r.estimate(self.order).error_mev))
    }

    fn nearest(self, study: &Analysis, x: f32, y: f32) -> Option<usize> {
        if x < self.left - 5.0
            || x > self.right + 5.0
            || y < self.top - 5.0
            || y > self.bottom + 5.0
        {
            return None;
        }
        let distance = |m: &Measurement| {
            let (px, py) = self.point(m);
            (px - x).powi(2) + (py - y).powi(2)
        };
        study
            .rows
            .iter()
            .enumerate()
            .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))
            .map(|(i, _)| i)
    }

    /// Keep the frame label off the data whenever a nearby space is free.
    /// In particular the unmagnified subtract-first points all appear on zero.
    fn label_position(self, x: f32, y: f32, points: &[(f32, f32, bool)]) -> (f32, f32) {
        let mut best = (usize::MAX, x, y - 23.0);
        for dy in [0.0, -24.0, 24.0, -47.0, 47.0] {
            for dx in [39.0, -39.0] {
                let (cx, cy) = (x + dx, y + dy);
                if cx - 27.0 < self.left
                    || cx + 27.0 > self.right
                    || cy - 11.0 < self.top
                    || cy + 11.0 > self.bottom
                {
                    continue;
                }
                let covered = points
                    .iter()
                    .filter(|(px, py, _)| (px - cx).abs() <= 31.0 && (py - cy).abs() <= 15.0)
                    .count();
                if covered == 0 {
                    return (cx, cy);
                }
                if covered < best.0 {
                    best = (covered, cx, cy);
                }
            }
        }
        (best.1, best.2)
    }

    fn draw(self, study: &Analysis, selected: usize) -> Painter {
        let mut p = Painter::new();
        if self.right <= self.left {
            return p;
        }
        let tolerance = study.settings.tolerance_mev;
        let inside = tolerance.min(self.range);
        p = p.fill_color(rgb(0x122233)).fill_rect(
            self.left,
            self.y(inside),
            self.right - self.left,
            self.y(-inside) - self.y(inside),
        );
        for i in -2..=2 {
            let val = f64::from(i) * self.range / 2.0;
            let y = self.y(val);
            p = stroke(
                p,
                (self.left, y),
                (self.right, y),
                if i == 0 { GRID_ZERO } else { GRID },
                1.0,
            );
            let text = if val == 0.0 {
                "0".into()
            } else if self.csv_rows.is_some() && !(0.001..10_000.0).contains(&val.abs()) {
                format!("{val:.1e}")
            } else {
                format!("{val:.6}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_string()
            };
            p = label(
                p,
                &text.replace('-', "−"),
                self.left - 10.0,
                y,
                Align::Right,
            );
        }
        if let Some(n) = self.csv_rows {
            let divisions = n.saturating_sub(1).min(5);
            for i in 0..=divisions {
                let row = 1 + (n - 1) * i / divisions.max(1);
                let x = self.x(row, n);
                p = grid(p, (x, self.top), (x, self.bottom));
                p = label(p, &row.to_string(), x, self.bottom + 18.0, Align::Center);
            }
        } else {
            for (i, tick) in ["0.001", "0.01", "0.1", "1", "10", "100"]
                .iter()
                .enumerate()
            {
                let x = self.left + (self.right - self.left) * (i as f32 / 5.0);
                p = grid(p, (x, self.top), (x, self.bottom));
                p = label(p, tick, x, self.bottom + 18.0, Align::Center);
            }
        }
        p = label(
            p,
            if self.csv_rows.is_some() {
                "Data row in CSV"
            } else {
                "Energy gap (eV per cell, log scale)"
            },
            (self.right + self.left) * 0.5,
            self.bottom + 44.0,
            Align::Center,
        );
        if tolerance < self.range {
            p = p.save().line_dash(&[px(4.0), px(4.0)]);
            for y in [self.y(tolerance), self.y(-tolerance)] {
                p = stroke(p, (self.left, y), (self.right, y), rgb(0x617790), 1.0);
            }
            p = p.restore();
        }
        let points: Vec<_> = study
            .rows
            .iter()
            .map(|m| {
                let (x, y) = self.point(m);
                (x, y, m.estimate(self.order).error_mev.abs() > tolerance)
            })
            .collect();
        // Bound the cost of tessellating overlapping markers in Direct2D.
        // Draw by class so diamonds remain on top regardless of point order.
        let batch_size = if cfg!(target_os = "windows") {
            8
        } else {
            usize::MAX
        };
        for over in [false, true] {
            for batch in points.chunks(batch_size) {
                if !batch.iter().any(|&(_, _, outside)| outside == over) {
                    continue;
                }
                p = p.fill_color(if over { APRICOT } else { AQUA }).begin_path();
                for &(x, y, outside) in batch {
                    if outside != over {
                        continue;
                    }
                    p = if over {
                        p.move_to(x, y - 3.35)
                            .line_to(x + 3.35, y)
                            .line_to(x, y + 3.35)
                            .line_to(x - 3.35, y)
                            .close_path()
                    } else {
                        p.move_to(x + 2.05, y)
                            .arc(x, y, 2.05, 0.0, TAU)
                            .close_path()
                    };
                }
                p = p.fill();
            }
        }
        let selected = selected.min(points.len() - 1);
        let (x, y, outside) = points[selected];
        let color = if outside { APRICOT } else { AQUA };
        let (tx, ty) = self.label_position(x, y, &points);
        if ty != y {
            p = stroke(p, (x, y), (tx, ty), AXIS, 1.0);
        }
        let p = p
            .fill_color(NIGHT)
            .fill_rect(tx - 27.0, ty - 11.0, 54.0, 22.0)
            .font("600 13px system-ui")
            .fill_color(ON_NIGHT)
            .text_align(Align::Center)
            .fill_text(&format!("#{}", study.rows[selected].pair.frame_id), tx, ty);
        ring(p, x, y, color)
    }
}

// Keep the footer actions in view when the verification banner opens.
// Shorter windows and wrapped messages can scroll without shrinking the axes further.
fn plot_height(window_height: f32, has_notice: bool) -> f32 {
    let banner = if has_notice { 44.0 } else { 0.0 };
    (window_height - 495.0 - banner).clamp(245.0, 435.0)
}

pub fn study(desk: Desk) -> CanvasView {
    let size = signal((0.0_f32, 0.0_f32));
    let geometry = move |study: &Analysis| {
        let (w, h) = size.get();
        Scatter::new(w, h, study, desk.magnify.get())
    };
    canvas(move || {
        desk.analysis.with(|study| geometry(study).draw(study, desk.selected.get()))
    })
        .h(move || px(plot_height(window().height.0, desk.notice.with(Option::is_some))))
        .on_layout(move |b: &Bounds<Points>| size.set((b.size.width.0,b.size.height.0)))
        .cursor(Cursor::Crosshair)
        .focus_visible(|s| s.outline(px(2.0)).outline_color(LIME))
        .role(AccessibilityRole::Adjustable)
        .label(move || desk.analysis.with(|study| {
            let m = &study.rows[desk.selected.get().min(study.rows.len()-1)];
            format!("Energy error plot. {}. {} {}, signed error {:.7} millielectronvolts. Left and right arrows select other pairs.",
                study.settings.order.name(), if study.local() {"Row"} else {"Frame"}, m.pair.frame_id,m.estimate(study.settings.order).error_mev)
        }))
        .on_press(move |e: &PressEvent| {
            if e.clicks == 0 { desk.step_frame(1); return; }
            let nearest = desk.analysis.with_untracked(|study| {
                geometry(study).nearest(study,e.position.x.0,e.position.y.0)
            });
            if let Some(i) = nearest { desk.selected.set(i); }
        })
}

const MD_LEFT: f32 = 51.0;
const MD_RIGHT: f32 = 20.0;

fn trace(width: f32, height: f32, data: &[Sample], selected: usize, kind: Series) -> Painter {
    let mut p = Painter::new();
    if data.len() < 2 || width <= 90.0 {
        return p;
    }
    let top = 12.0;
    let bottom = height - 42.0;
    let left = MD_LEFT;
    let right = width - MD_RIGHT;
    let (low, high) = match kind {
        Series::Separation => (1.04, 1.20),
        Series::Energy => (-80.0, 80.0),
    };
    let x = |t: f64| left + (right - left) * (t / 2.0) as f32;
    let y = |v: f64| bottom - (bottom - top) * ((v - low) / (high - low)) as f32;
    let at = |m: &Sample| {
        (
            x(m.time),
            y(match kind {
                Series::Separation => m.separation,
                Series::Energy => (m.total - data[0].total) * 1e6,
            }),
        )
    };
    for i in 0..=4 {
        let t = f64::from(i) * 0.5;
        let v = low + (high - low) * (f64::from(i) / 4.0);
        p = grid(p, (x(t), top), (x(t), bottom));
        p = grid(p, (left, y(v)), (right, y(v)));
        p = label(p, &format!("{t:.1}"), x(t), bottom + 20.0, Align::Center);
        let name = if kind == Series::Separation {
            format!("{v:.2}")
        } else {
            format!("{v:.0}")
        };
        p = label(p, &name, left - 14.0, y(v), Align::Right);
    }
    let (sx, sy) = at(&data[0]);
    p = p.begin_path().move_to(sx, sy);
    for m in &data[1..] {
        let (x, y) = at(m);
        p = p.line_to(x, y);
    }
    p = p.stroke_color(AQUA).line_width(2.5).stroke();
    let (x, y) = at(&data[selected.min(data.len() - 1)]);
    p = stroke(p, (x, top), (x, bottom), rgb(0x5a7391), 1.0);
    ring(p, x, y, LIME)
}

pub fn trajectory(desk: Desk) -> CanvasView {
    let size = signal((0.0_f32, 0.0_f32));
    canvas(move || {
        let (w, h) = size.get();
        desk.with_samples(|series| trace(w, h, series, desk.step.get(), desk.series.get()))
    })
    .h(px(175.0))
    .on_layout(move |b: &Bounds<Points>| size.set((b.size.width.0, b.size.height.0)))
    .role(AccessibilityRole::Adjustable)
    .label(move || {
        format!(
            "Trajectory, sample {} of 81. Arrow keys move through samples.",
            desk.step.get() + 1
        )
    })
    .focus_visible(|s| s.outline(px(2.0)).outline_color(LIME))
    .cursor(Cursor::Crosshair)
    .on_press(move |e: &PressEvent| {
        if e.clicks == 0 {
            desk.move_sample(1);
            return;
        }
        let range = (size.get_untracked().0 - MD_LEFT - MD_RIGHT).max(1.0);
        let portion = ((e.position.x.0 - MD_LEFT) / range).clamp(0.0, 1.0);
        desk.playing.set(false);
        desk.step.set(
            desk.with_samples(|s| (s.len().saturating_sub(1) as f32 * portion).round() as usize),
        );
    })
}

/// The centers are placed using sampled separation. The two circles use the
/// same scale, with a diameter of one reduced length unit.
#[allow(dead_code)]
pub fn dimer(desk: Desk) -> CanvasView {
    let width = signal(0.0_f32);
    canvas(move || {
        let mut p = Painter::new();
        let width = width.get();
        let Some(m) = desk.with_samples(|s| s.get(desk.step.get()).copied()) else {
            return p;
        };
        let scale = (width / 3.0).min(94.0);
        let (cx, cy) = (width * 0.5, 55.0);
        let dx = 0.5 * scale * m.separation as f32;
        for a in -10..=10 {
            let x = cx + a as f32 * scale / 5.0;
            let len = if a % 5 == 0 { 7.0 } else { 3.0 };
            p = stroke(p, (x, cy - len), (x, cy + len), GRID_ZERO, 1.0);
        }
        for x in [cx - dx, cx + dx] {
            p = dot(p, x, cy, scale * 0.5, rgb(0x172b3f));
            p = p
                .stroke_color(AQUA)
                .line_width(1.6)
                .begin_path()
                .arc(x, cy, scale * 0.5, 0.0, TAU)
                .stroke();
            p = p
                .stroke_color(rgb(0x365270))
                .line_width(1.0)
                .begin_path()
                .arc(x, cy, scale * 0.41, 0.0, TAU)
                .stroke();
            p = dot(p, x, cy, 4.0, LIME);
        }
        stroke(p, (cx - dx, cy), (cx + dx, cy), LIME, 1.2)
    })
    .on_layout(move |b: &Bounds<Points>| width.set(b.size.width.0))
    .h(px(110.0))
    .role(AccessibilityRole::Image)
    .label("Two identical particles at the sampled separation, each drawn one sigma across")
}

#[derive(Debug, Clone, Copy)]
struct GeometryPlane {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

impl GeometryPlane {
    const X_MIN: f64 = 0.35;
    const X_MAX: f64 = 1.02;

    fn new(width: f32, height: f32) -> Self {
        Self {
            left: 52.0,
            right: (width - 22.0).max(56.0),
            top: 16.0,
            bottom: (height - 54.0).max(24.0),
        }
    }

    fn x(self, rank1_share: f64) -> f32 {
        let clamped = rank1_share.clamp(Self::X_MIN, Self::X_MAX);
        let t = ((clamped - Self::X_MIN) / (Self::X_MAX - Self::X_MIN)) as f32;
        self.left + (self.right - self.left) * t
    }

    fn y(self, cosine: f64) -> f32 {
        let clamped = cosine.clamp(-1.0, 1.0);
        let t = ((1.0 - clamped) * 0.5) as f32;
        self.top + (self.bottom - self.top) * t
    }

    fn point(self, row: &ElementGeometryRow) -> (f32, f32) {
        (self.x(row.rank1_share), self.y(row.mean_pairwise_cosine))
    }

    fn nearest(self, study: &GeometryStudy, x: f32, y: f32) -> Option<usize> {
        if x < self.left - 8.0
            || x > self.right + 8.0
            || y < self.top - 8.0
            || y > self.bottom + 8.0
        {
            return None;
        }
        study
            .elements
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let (ax, ay) = self.point(a);
                let (bx, by) = self.point(b);
                let da = (ax - x).powi(2) + (ay - y).powi(2);
                let db = (bx - x).powi(2) + (by - y).powi(2);
                da.total_cmp(&db)
            })
            .map(|(i, _)| i)
    }

    fn draw(self, study: &GeometryStudy, selected: usize) -> Painter {
        let mut p = Painter::new();
        if self.right <= self.left + 10.0 || self.bottom <= self.top + 10.0 {
            return p;
        }

        // Shade the Ribbon Confinement Zone (Rank-1 share >= 0.72).
        let x_ribbon = self.x(0.72);
        p = p.fill_color(rgb(0x122233)).fill_rect(
            x_ribbon,
            self.top,
            self.right - x_ribbon,
            self.bottom - self.top,
        );

        // Horizontal cosine grid lines (-1.0 .. +1.0)
        for (val, text) in [
            (-1.0, "−1.0"),
            (-0.5, "−0.5"),
            (0.0, "0"),
            (0.5, "+0.5"),
            (1.0, "+1.0"),
        ] {
            let y = self.y(val);
            p = stroke(
                p,
                (self.left, y),
                (self.right, y),
                if val == 0.0 { GRID_ZERO } else { GRID },
                1.0,
            );
            p = label(p, text, self.left - 10.0, y, Align::Right);
        }

        // Vertical Rank-1 share grid lines (0.4 .. 1.0)
        for (val, text) in [
            (0.4, "0.4"),
            (0.5, "0.5"),
            (0.6, "0.6"),
            (0.7, "0.7"),
            (0.8, "0.8"),
            (0.9, "0.9"),
            (1.0, "1.0"),
        ] {
            let x = self.x(val);
            p = grid(p, (x, self.top), (x, self.bottom));
            p = label(p, text, x, self.bottom + 18.0, Align::Center);
        }

        p = label(
            p,
            "Rank-1 ribbon share  λ₁ / Tr(M)",
            (self.left + self.right) * 0.5,
            self.bottom + 42.0,
            Align::Center,
        );

        // Dashed Ribbon & Consensus decision boundaries (Rank-1 = 0.72, Cosine = +0.50)
        let y_cons = self.y(0.50);
        p = p.save().line_dash(&[px(4.0), px(4.0)]);
        p = stroke(
            p,
            (x_ribbon, self.top),
            (x_ribbon, self.bottom),
            rgb(0x617790),
            1.0,
        );
        p = stroke(
            p,
            (x_ribbon, y_cons),
            (self.right, y_cons),
            rgb(0x617790),
            1.0,
        );
        p = p.restore();

        if self.right - x_ribbon > 115.0 {
            let zone_x = (x_ribbon + self.right) * 0.5;
            p = p
                .font("600 10.5px system-ui")
                .fill_color(rgb(0x8fa3ba))
                .text_align(Align::Center)
                .text_baseline(Baseline::Middle)
                .fill_text("CONSENSUS RIBBON", zone_x, self.top + 12.0)
                .fill_text("DECOUPLED / SIGN-FLIPPED", zone_x, self.bottom - 12.0);
        }

        let pts: Vec<(f32, f32, bool)> = study
            .elements
            .iter()
            .map(|row| {
                let (x, y) = self.point(row);
                (x, y, row.decoupled_ribbon)
            })
            .collect();

        // Draw markers by class (AQUA circles first, APRICOT diamonds on top)
        for decoupled in [false, true] {
            if !pts.iter().any(|&(_, _, d)| d == decoupled) {
                continue;
            }
            p = p
                .fill_color(if decoupled { APRICOT } else { AQUA })
                .begin_path();
            for &(x, y, d) in &pts {
                if d != decoupled {
                    continue;
                }
                p = if decoupled {
                    p.move_to(x, y - 5.2)
                        .line_to(x + 5.2, y)
                        .line_to(x, y + 5.2)
                        .line_to(x - 5.2, y)
                        .close_path()
                } else {
                    p.move_to(x + 4.1, y).arc(x, y, 4.1, 0.0, TAU).close_path()
                };
            }
            p = p.fill();
        }

        // Draw subtle chemical symbol callouts for unselected points where clear
        let selected = selected.min(pts.len().saturating_sub(1));
        let mut placed_labels: Vec<(f32, f32)> = Vec::with_capacity(pts.len());
        let (sel_x, sel_y, sel_decoupled) = pts[selected];
        placed_labels.push((sel_x, sel_y));

        for (idx, row) in study.elements.iter().enumerate() {
            if idx == selected {
                continue;
            }
            let (px_pt, py_pt, dec) = pts[idx];
            let candidates = [
                (px_pt + 13.0, py_pt - 1.0),
                (px_pt - 13.0, py_pt - 1.0),
                (px_pt, py_pt - 13.0),
                (px_pt, py_pt + 13.0),
            ];
            if let Some(&(lx, ly)) = candidates.iter().find(|&&(cx, cy)| {
                cx > self.left + 12.0
                    && cx < self.right - 12.0
                    && cy > self.top + 8.0
                    && cy < self.bottom - 8.0
                    && pts
                        .iter()
                        .enumerate()
                        .all(|(j, &(ox, oy, _))| j == idx || (ox - cx).hypot(oy - cy) > 13.0)
                    && placed_labels
                        .iter()
                        .all(|&(ox, oy)| (ox - cx).abs() > 19.0 || (oy - cy).abs() > 12.0)
            }) {
                placed_labels.push((lx, ly));
                p = p
                    .font("600 11.5px system-ui")
                    .fill_color(if dec { APRICOT } else { AXIS })
                    .text_align(Align::Center)
                    .text_baseline(Baseline::Middle)
                    .fill_text(&row.element, lx, ly);
            }
        }

        // Highlight active selected element
        let sel_row = &study.elements[selected];
        let badge = format!("{} · {}", sel_row.element, sel_row.structure.to_uppercase());
        let dx = if sel_x > (self.left + self.right) * 0.62 {
            -46.0
        } else {
            46.0
        };
        let dy = if sel_y < self.top + 34.0 { 22.0 } else { -22.0 };
        let tx = (sel_x + dx).clamp(self.left + 38.0, self.right - 38.0);
        let ty = (sel_y + dy).clamp(self.top + 14.0, self.bottom - 14.0);
        p = stroke(p, (sel_x, sel_y), (tx, ty), AXIS, 1.1);
        let p = p
            .fill_color(NIGHT)
            .fill_rect(tx - 35.0, ty - 11.0, 70.0, 22.0)
            .stroke_color(if sel_decoupled { APRICOT } else { AQUA })
            .line_width(1.2)
            .begin_path()
            .move_to(tx - 35.0, ty - 11.0)
            .line_to(tx + 35.0, ty - 11.0)
            .line_to(tx + 35.0, ty + 11.0)
            .line_to(tx - 35.0, ty + 11.0)
            .close_path()
            .stroke()
            .font("600 12.5px system-ui")
            .fill_color(ON_NIGHT)
            .text_align(Align::Center)
            .text_baseline(Baseline::Middle)
            .fill_text(&badge, tx, ty);
        ring(p, sel_x, sel_y, if sel_decoupled { APRICOT } else { AQUA })
    }
}

pub fn error_geometry(desk: Desk) -> CanvasView {
    let size = signal((0.0_f32, 0.0_f32));
    canvas(move || {
        let (w, h) = size.get();
        desk.geometry_study.with(|study| {
            GeometryPlane::new(w, h).draw(study, desk.selected_element.get())
        })
    })
    .h(move || px(plot_height(window().height.0, desk.notice.with(Option::is_some))))
    .on_layout(move |b: &Bounds<Points>| size.set((b.size.width.0, b.size.height.0)))
    .cursor(Cursor::Crosshair)
    .focus_visible(|s| s.outline(px(2.0)).outline_color(LIME))
    .role(AccessibilityRole::Adjustable)
    .label(move || {
        desk.geometry_study.with(|study| {
            let idx = desk
                .selected_element
                .get()
                .min(study.elements.len().saturating_sub(1));
            let row = &study.elements[idx];
            format!(
                "Elastic error geometry decoupling plane. {} ({}), Rank-1 share {:.3}, participation ratio {:.2}, mean signed cosine {:+.3}. Left and right arrows select other cubic metals.",
                row.element,
                row.structure.to_uppercase(),
                row.rank1_share,
                row.participation_ratio,
                row.mean_pairwise_cosine
            )
        })
    })
    .on_press(move |e: &PressEvent| {
        if e.clicks == 0 {
            desk.step_element(1);
            return;
        }
        let (w, h) = size.get_untracked();
        let nearest = desk.geometry_study.with_untracked(|study| {
            GeometryPlane::new(w, h).nearest(study, e.position.x.0, e.position.y.0)
        });
        if let Some(i) = nearest {
            desk.selected_element.set(i);
        }
    })
}

#[derive(Debug, Clone, Copy)]
struct SimulatorDualPlot {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    max_step: usize,
    y_min: f64,
    y_max: f64,
    log_scale: bool,
}

impl SimulatorDualPlot {
    fn new(
        width: f32,
        height: f32,
        comp: &SimulatorComparison,
        metric: SimulatorTraceMetric,
    ) -> Self {
        let max_step = comp.max_steps().max(1);
        let all_vals: Vec<f64> = comp
            .doc
            .passive_run
            .frames
            .iter()
            .chain(comp.doc.active_run.frames.iter())
            .map(|f| metric.value(comp, f))
            .filter(|v| v.is_finite())
            .collect();

        let mut raw_min = all_vals.iter().copied().fold(f64::INFINITY, f64::min);
        let mut raw_max = all_vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if metric == SimulatorTraceMetric::Primary && comp.doc.target_threshold.is_finite() {
            raw_min = raw_min.min(comp.doc.target_threshold);
            raw_max = raw_max.max(comp.doc.target_threshold);
        }
        if !raw_min.is_finite() || !raw_max.is_finite() {
            raw_min = 0.0;
            raw_max = 1.0;
        }

        let pos_min = all_vals
            .iter()
            .copied()
            .filter(|&v| v > 1e-9)
            .fold(f64::INFINITY, f64::min);
        let use_log = metric == SimulatorTraceMetric::Primary
            && comp.doc.lower_is_better
            && pos_min.is_finite()
            && raw_max / pos_min > 25.0;

        let (y_min, y_max) = if use_log {
            let lo = (pos_min * 0.65)
                .log10()
                .floor()
                .min((comp.doc.target_threshold.max(1e-8) * 0.65).log10());
            let hi = (raw_max * 1.35).log10().ceil();
            (lo, (hi).max(lo + 1.0))
        } else {
            let lo = if metric == SimulatorTraceMetric::MinPairDistance {
                (raw_min - 0.12).max(0.0)
            } else {
                raw_min.min(0.0)
            };
            let span = (raw_max - lo).max(1e-6);
            (lo, lo + span * 1.12)
        };

        Self {
            left: 68.0,
            right: (width - 22.0).max(120.0),
            top: 20.0,
            bottom: (height - 46.0).max(70.0),
            max_step,
            y_min,
            y_max,
            log_scale: use_log,
        }
    }

    fn x(self, step: usize) -> f32 {
        let t = (step.min(self.max_step) as f32) / (self.max_step as f32);
        self.left + (self.right - self.left) * t
    }

    fn y(self, raw_val: f64) -> f32 {
        let mapped = if self.log_scale {
            raw_val.max(10.0_f64.powf(self.y_min)).log10()
        } else {
            raw_val
        };
        let frac = ((mapped - self.y_min) / (self.y_max - self.y_min).max(1e-9)).clamp(0.0, 1.0);
        self.bottom - (self.bottom - self.top) * (frac as f32)
    }

    fn step_at_x(self, px_x: f32) -> Option<usize> {
        if px_x < self.left - 12.0 || px_x > self.right + 12.0 {
            return None;
        }
        let t = ((px_x - self.left) / (self.right - self.left).max(1.0)).clamp(0.0, 1.0);
        Some(((t * (self.max_step as f32)).round() as usize).min(self.max_step))
    }

    fn fmt_tick(self, mapped_val: f64) -> String {
        let v = if self.log_scale {
            10.0_f64.powf(mapped_val)
        } else {
            mapped_val
        };
        if v == 0.0 {
            "0".into()
        } else if v.abs() >= 10.0 {
            format!("{v:.1}")
        } else if v.abs() >= 0.1 {
            format!("{v:.2}")
        } else if v.abs() >= 0.001 {
            format!("{v:.4}")
        } else {
            format!("{v:.1e}")
        }
    }

    fn draw(
        self,
        comp: &SimulatorComparison,
        metric: SimulatorTraceMetric,
        selected_step: usize,
    ) -> Painter {
        let mut p = Painter::new();
        for i in 0..=3 {
            let frac = (i as f64) / 3.0;
            let mv = self.y_min + (self.y_max - self.y_min) * frac;
            let py = self.bottom - (self.bottom - self.top) * (frac as f32);
            p = grid(p, (self.left, py), (self.right, py));
            p = label(p, &self.fmt_tick(mv), self.left - 9.0, py, Align::Right);
        }

        for i in 0..=4 {
            let st = (self.max_step * i) / 4;
            let px_x = self.x(st);
            p = stroke(
                p,
                (px_x, self.bottom),
                (px_x, self.bottom + 5.0),
                GRID_ZERO,
                1.0,
            );
            p = label(
                p,
                &format!("step {st}"),
                px_x,
                self.bottom + 18.0,
                if i == 0 {
                    Align::Left
                } else if i == 4 {
                    Align::Right
                } else {
                    Align::Center
                },
            );
        }

        // Target threshold line on primary metric
        if metric == SimulatorTraceMetric::Primary && comp.doc.target_threshold > 0.0 {
            let ty = self.y(comp.doc.target_threshold);
            if (self.top..=self.bottom).contains(&ty) {
                p = stroke(p, (self.left, ty), (self.right, ty), LIME, 1.25);
                let op = if comp.doc.lower_is_better { "≤" } else { ">" };
                let target_txt = format!(
                    "target {op} {} {}",
                    self.fmt_tick(if self.log_scale {
                        comp.doc.target_threshold.log10()
                    } else {
                        comp.doc.target_threshold
                    }),
                    comp.doc.primary_metric_unit
                );
                let badge_y = if ty > self.top + 16.0 {
                    ty - 9.0
                } else {
                    ty + 10.0
                };
                p = p
                    .font("600 11.5px system-ui")
                    .fill_color(LIME)
                    .text_align(Align::Right)
                    .text_baseline(Baseline::Middle)
                    .fill_text(&target_txt, self.right - 4.0, badge_y);
            }
        }

        // Draw Passive (Baseline) polyline in APRICOT
        if let Some(first) = comp.doc.passive_run.frames.first() {
            let mut path = p
                .stroke_color(APRICOT)
                .line_width(2.1)
                .begin_path()
                .move_to(self.x(first.step), self.y(metric.value(comp, first)));
            for f in comp.doc.passive_run.frames.iter().skip(1) {
                path = path.line_to(self.x(f.step), self.y(metric.value(comp, f)));
            }
            p = path.stroke();
        }

        // Draw Active (With Lupine) polyline in AQUA
        if let Some(first) = comp.doc.active_run.frames.first() {
            let mut path = p
                .stroke_color(AQUA)
                .line_width(2.6)
                .begin_path()
                .move_to(self.x(first.step), self.y(metric.value(comp, first)));
            for f in comp.doc.active_run.frames.iter().skip(1) {
                path = path.line_to(self.x(f.step), self.y(metric.value(comp, f)));
            }
            p = path.stroke();
        }

        // Draw LIME diamond pins at Active intervention steps
        for iv in &comp.doc.active_run.interventions {
            let f = comp.active_frame_at_or_before(iv.step);
            let ix = self.x(iv.step);
            let iy = self.y(metric.value(comp, f));
            p = p
                .fill_color(LIME)
                .begin_path()
                .move_to(ix, iy - 6.0)
                .line_to(ix + 6.0, iy)
                .line_to(ix, iy + 6.0)
                .line_to(ix - 6.0, iy)
                .close_path()
                .fill();
        }

        // Synchronized step cursor across both traces
        let clamped_step = selected_step.min(self.max_step);
        let cx = self.x(clamped_step);
        p = stroke(p, (cx, self.top), (cx, self.bottom), GRID_ZERO, 1.2);
        let pf = comp.passive_frame_at_or_before(clamped_step);
        let af = comp.active_frame_at_or_before(clamped_step);
        let py_pass = self.y(metric.value(comp, pf));
        let py_act = self.y(metric.value(comp, af));
        p = ring(p, cx, py_pass, APRICOT);
        p = ring(p, cx, py_act, AQUA);

        p.font("500 12px system-ui")
            .fill_color(AXIS)
            .text_align(Align::Center)
            .text_baseline(Baseline::Middle)
            .fill_text(
                &format!(
                    "Simulation trajectory ({} · {})",
                    metric.tab_label(comp),
                    metric.unit(comp)
                ),
                (self.left + self.right) * 0.5,
                self.bottom + 35.0,
            )
    }
}

pub fn simulator_comparison(desk: Desk) -> CanvasView {
    let size = signal((0.0_f32, 0.0_f32));
    canvas(move || {
        let (w, h) = size.get();
        let metric = desk.simulator_metric.get();
        let step = desk.selected_sim_step.get();
        desk.simulator_comparison.with(|comp| {
            SimulatorDualPlot::new(w, h, comp, metric).draw(comp, metric, step)
        })
    })
    .h(move || px(plot_height(window().height.0, desk.notice.with(Option::is_some))))
    .on_layout(move |b: &Bounds<Points>| size.set((b.size.width.0, b.size.height.0)))
    .cursor(Cursor::Crosshair)
    .focus_visible(|s| s.outline(px(2.0)).outline_color(LIME))
    .role(AccessibilityRole::Adjustable)
    .label(move || {
        let step = desk.selected_sim_step.get();
        let metric = desk.simulator_metric.get();
        desk.simulator_comparison.with(|comp| {
            let pf = comp.passive_frame_at_or_before(step);
            let af = comp.active_frame_at_or_before(step);
            format!(
                "Side-by-side {} trajectory at step {step}. Passive baseline {:.5} {}, With Lupine active {:.5} {}. Left and right arrows scrub steps.",
                comp.simulator_badge(),
                metric.value(comp, pf),
                metric.unit(comp),
                metric.value(comp, af),
                metric.unit(comp)
            )
        })
    })
    .on_press(move |e: &PressEvent| {
        if e.clicks == 0 {
            desk.step_sim_frame(1);
            return;
        }
        let (w, h) = size.get_untracked();
        let metric = desk.simulator_metric.get_untracked();
        let picked = desk.simulator_comparison.with_untracked(|comp| {
            SimulatorDualPlot::new(w, h, comp, metric).step_at_x(e.position.x.0)
        });
        if let Some(st) = picked {
            desk.selected_sim_step.set(st);
        }
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn verification_preserves_action_positions_on_a_laptop() {
        for height in [790.0, 846.0, 900.0] {
            assert_eq!(plot_height(height, true) + 44.0, plot_height(height, false));
        }
        assert_eq!(plot_height(500.0, true), 245.0);
        assert_eq!(plot_height(1200.0, false), 435.0);
    }

    use super::*;
    use crate::study::{EXAMPLE_FRAME, OFFSETS, Settings};

    #[test]
    fn scatter_draws_every_marker_in_order_and_bounds_windows_path_size() {
        use nsh_core::canvas::{CanvasOp, PathOp};

        for order in Order::BOTH {
            let study = Analysis::evaluate(Settings {
                order,
                ..Settings::default()
            })
            .unwrap();
            let plot = Scatter::new(600.0, 300.0, &study, true);
            let drawing = plot.draw(&study, 0).finish();
            let (mut circles, mut diamonds) = (0, 0);
            let (mut closed, mut arcs) = (0, 0);
            for op in drawing.ops {
                match op {
                    CanvasOp::BeginPath => (closed, arcs) = (0, 0),
                    CanvasOp::Path(PathOp::Arc { .. }) => arcs += 1,
                    CanvasOp::Path(PathOp::Close) => closed += 1,
                    CanvasOp::Fill(..) if closed != 0 => {
                        if cfg!(target_os = "windows") {
                            assert!(closed <= 8, "Direct2D path contains {closed} markers");
                        }
                        if arcs == 0 {
                            diamonds += closed;
                        } else {
                            assert_eq!(diamonds, 0, "circles must precede diamonds");
                            assert_eq!(arcs, closed);
                            circles += closed;
                        }
                    }
                    _ => {}
                }
            }
            assert_eq!(circles + diamonds, 1_238);
            assert_eq!(
                diamonds,
                if order == Order::SubtractFirst {
                    0
                } else {
                    174
                }
            );
        }
    }

    #[test]
    fn selection_label_leaves_a_flat_trace_visible() {
        let a = Analysis::evaluate(Settings {
            order: Order::SubtractFirst,
            ..Settings::default()
        })
        .unwrap();
        let plot = Scatter::new(361.0, 270.0, &a, false);
        let points: Vec<_> = a
            .rows
            .iter()
            .map(|m| {
                let (x, y) = plot.point(m);
                (x, y, false)
            })
            .collect();
        for &(x, y, _) in &points {
            let (tx, ty) = plot.label_position(x, y, &points);
            assert!(
                points
                    .iter()
                    .all(|(px, py, _)| (px - tx).abs() > 31.0 || (py - ty).abs() > 15.0)
            );
        }
    }

    #[test]
    fn every_csv_row_is_selectable_even_with_negative_and_zero_gaps() {
        for input in [
            crate::study::EXAMPLE_CSV,
            b"base_ev,frame_ev\n0,0",
            b"base_ev,frame_ev\n1e-34,-1e-34\n1e28,1.01e28",
        ] {
            for order in Order::BOTH {
                let study = Analysis::from_csv(
                    input,
                    Settings {
                        order,
                        ..Default::default()
                    },
                )
                .unwrap();
                for zoom in [false, true] {
                    let plot = Scatter::new(400.0, 270.0, &study, zoom);
                    for (i, row) in study.rows.iter().enumerate() {
                        let (x, y) = plot.point(row);
                        assert!((plot.left..=plot.right).contains(&x));
                        assert!((plot.top..=plot.bottom).contains(&y));
                        assert_eq!(plot.nearest(&study, x, y), Some(i));
                    }
                }
            }
        }
    }

    #[test]
    fn transforms_keep_data_in_bounds_and_allow_point_selection() {
        for offset_ev in OFFSETS {
            for order in Order::BOTH {
                let analysis = Analysis::evaluate(Settings {
                    offset_ev,
                    order,
                    ..Settings::default()
                })
                .unwrap();
                for zoom in [false, true] {
                    let plot = Scatter::new(563.0, 290.0, &analysis, zoom);
                    for m in &analysis.rows {
                        let (x, y) = plot.point(m);
                        assert!(
                            (plot.left..=plot.right).contains(&x)
                                && (plot.top..=plot.bottom).contains(&y)
                        );
                    }
                    let i = analysis.index_of(EXAMPLE_FRAME).unwrap();
                    let (x, y) = plot.point(&analysis.rows[i]);
                    assert_eq!(plot.nearest(&analysis, x, y), Some(i));
                    assert!(plot.nearest(&analysis, 0.0, 0.0).is_none());
                }
            }
        }
    }

    #[test]
    fn geometry_plane_keeps_all_15_cubic_metals_in_bounds_and_selectable() {
        use crate::geometry::{GeometryCohort, GeometryGauge, GeometrySettings};
        for gauge in GeometryGauge::ALL {
            for cohort in GeometryCohort::ALL {
                let study = GeometryStudy::evaluate(GeometrySettings {
                    gauge,
                    cohort,
                    ..GeometrySettings::default()
                })
                .unwrap();
                let plane = GeometryPlane::new(620.0, 320.0);
                assert_eq!(study.elements.len(), 15);
                for (idx, row) in study.elements.iter().enumerate() {
                    let (x, y) = plane.point(row);
                    assert!((plane.left..=plane.right).contains(&x));
                    assert!((plane.top..=plane.bottom).contains(&y));
                    let picked = plane.nearest(&study, x, y).unwrap();
                    let (px_picked, py_picked) = plane.point(&study.elements[picked]);
                    assert!(
                        (px_picked - x).hypot(py_picked - y) < 1e-4,
                        "element {idx} ({}) point pick mismatch",
                        row.element
                    );
                }
                assert!(plane.nearest(&study, 0.0, 0.0).is_none());
            }
        }
    }

    #[test]
    fn simulator_dual_plot_keeps_both_bundled_studies_in_bounds_and_scrubbable() {
        for comp in [
            SimulatorComparison::bundled_torchsim_a100().unwrap(),
            SimulatorComparison::bundled_lammps_cascade().unwrap(),
        ] {
            for metric in SimulatorTraceMetric::ALL {
                let plot = SimulatorDualPlot::new(640.0, 310.0, &comp, metric);
                for f in comp
                    .doc
                    .passive_run
                    .frames
                    .iter()
                    .chain(comp.doc.active_run.frames.iter())
                {
                    let px_x = plot.x(f.step);
                    let py_y = plot.y(metric.value(&comp, f));
                    assert!((plot.left..=plot.right).contains(&px_x));
                    assert!((plot.top..=plot.bottom).contains(&py_y));
                    assert_eq!(plot.step_at_x(px_x), Some(f.step));
                }
            }
        }
    }
}
