//! Reciprocal-space inspection of the archived periodic force calculations.
use super::*;
use crate::periodic::{
    self as modes, Decision, Point, Selection, column, fine, fractions, images, signed,
};
use nsh_core::canvas::{CanvasTextAlign as Align, CanvasTextBaseline as Baseline};
use std::f32::consts::TAU;

const NEG: Rgba = rgb(0xff9369);
const POS: Rgba = rgb(0x71d6d0);
const ACCENT: Rgba = rgb(0xffda83);

fn mark(p: Painter, x: f32, y: f32, value: &str, color: Rgba, font: &str) -> Painter {
    p.font(font)
        .fill_color(color)
        .text_align(Align::Center)
        .text_baseline(Baseline::Middle)
        .fill_text(value, x, y)
}

fn rule(p: Painter, a: (f32, f32), b: (f32, f32), color: Rgba) -> Painter {
    p.stroke_color(color)
        .line_width(1.)
        .begin_path()
        .move_to(a.0, a.1)
        .line_to(b.0, b.1)
        .stroke()
}

#[derive(Clone, Copy)]
struct Map {
    left: f32,
    bottom: f32,
    step: f32,
}

impl Map {
    fn new(width: f32, height: f32) -> Self {
        let side = (width - 62.).min(height - 46.).max(8.);
        Self {
            left: (width - side) * 0.5 + 16.,
            bottom: (height + side) * 0.5 - 11.,
            step: side / 8.,
        }
    }
    fn center(self, i: usize, j: usize) -> (f32, f32) {
        (
            self.left + (i as f32 + 0.5) * self.step,
            self.bottom - (j as f32 + 0.5) * self.step,
        )
    }
    fn pick(self, s: Selection, x: f32, y: f32) -> Option<Point> {
        let i = ((x - self.left) / self.step).floor();
        let j = ((self.bottom - y) / self.step).floor();
        if [i, j]
            .iter()
            .all(|v| (0.0..8.0).contains(v) && (*v as usize).is_multiple_of(8 / s.grid))
        {
            Some(column(s, i as usize, j as usize))
        } else {
            None
        }
    }
    fn draw(self, s: Selection) -> Painter {
        let mut p = Painter::new();
        let mono = "500 11px monospace";
        let step = self.step;
        let (cx, cy) = self.center(s.q[0], s.q[1]);
        for k in 0..8 {
            let (x, y) = self.center(k, k);
            let label = if k == 0 {
                "0".to_owned()
            } else {
                format!("{k}/8")
            };
            let tint = if k % (8 / s.grid) == 0 {
                ON_NIGHT
            } else {
                rgb(0x708298)
            };
            p = mark(p, x, self.bottom + 11., &label, tint, mono);
            p = mark(p, self.left - 17., y, &label, tint, mono);
            p = rule(
                p,
                (x, self.bottom),
                (x, self.bottom - 8. * step),
                if k == s.q[0] {
                    rgb(0x675838)
                } else {
                    NIGHT_MULLION
                },
            );
            p = rule(
                p,
                (self.left, y),
                (self.left + 8. * step, y),
                if k == s.q[1] {
                    rgb(0x675838)
                } else {
                    NIGHT_MULLION
                },
            );
        }
        for i in 0..8 {
            for j in 0..8 {
                let (x, y) = self.center(i, j);
                if i % (8 / s.grid) != 0 || j % (8 / s.grid) != 0 {
                    p = p
                        .fill_color(rgb(0x435469))
                        .fill_rect(x - 1.5, y - 1.5, 3., 3.);
                    continue;
                }
                let f = fine(s.row, column(s, i, j));
                let r = step * 0.235;
                if f < -0.05 {
                    p = p
                        .fill_color(NEG)
                        .begin_path()
                        .move_to(x, y - r * 1.25)
                        .line_to(x + r * 1.25, y)
                        .line_to(x, y + r * 1.25)
                        .line_to(x - r * 1.25, y)
                        .close_path()
                        .fill();
                    p = rule(p, (x - r * 0.45, y), (x + r * 0.45, y), NIGHT);
                } else {
                    let col = if f > 0.05 { POS } else { FAINT };
                    p = p.fill_color(col).begin_path().arc(x, y, r, 0., TAU).fill();
                }
            }
        }
        p = p
            .stroke_color(ACCENT)
            .line_width(2.)
            .begin_path()
            .arc(cx, cy, step * 0.4, 0., TAU)
            .stroke();
        mark(
            p,
            self.left + 4. * step,
            self.bottom + 27.,
            "qₓ   /   reciprocal cell",
            FAINT,
            "500 11px system-ui",
        )
    }
}

fn map(desk: Desk) -> CanvasView {
    let size = signal((0., 0.));
    let area = move || {
        let (w, h) = size.get();
        Map::new(w, h)
    };
    canvas(move || area().draw(desk.mode.get()))
        .w_full()
        .h(px(318.))
        .flex_none()
        .on_layout(move |b: &Bounds<Points>| size.set((b.size.width.0, b.size.height.0)))
        .cursor(Cursor::Crosshair)
        .role(AccessibilityRole::Adjustable)
        .label(move || {
            format!(
                "Minimum over q z. Selected q {}. Press to inspect the next sampled column.",
                fractions(desk.mode.get().q)
            )
        })
        .on_press(move |e: &PressEvent| {
            let s = desk.mode.get_untracked();
            if e.clicks == 0 {
                step_column(desk, 1);
            } else if let Some(q) = area().pick(s, e.position.x.0, e.position.y.0) {
                desk.mode.set(Selection { q, ..s });
            }
        })
}

fn step_column(desk: Desk, by: isize) {
    let s = desk.mode.get_untracked();
    let n = s.grid;
    let stride = 8 / n;
    let i = s.q[0] / stride + s.q[1] / stride * n;
    let next = (i as isize + by).rem_euclid((n * n) as isize) as usize;
    desk.mode.set(Selection {
        q: column(s, next % n * stride, next / n * stride),
        ..s
    });
}

// Display the phase factor alone. The archive has no eigenvectors.
fn phases(desk: Desk) -> CanvasView {
    let width = signal(0f32);
    canvas(move || {
        let q = desk.mode.get().q;
        let w = width.get();
        let mut p = Painter::new();
        if w < 100. {
            return p;
        }
        for (i, k) in q.into_iter().enumerate() {
            let y = 18. + i as f32 * 35.;
            p = mark(p, 9., y, ["x", "y", "z"][i], FAINT, "500 12px monospace");
            let x0 = 31.;
            let dx = (w - 46.) / 7.;
            p = rule(p, (x0, y), (w - 15., y), NIGHT_MULLION);
            for j in 0..8 {
                let x = x0 + j as f32 * dx;
                let r = (dx * 0.36).min(11.);
                let phase = TAU * ((j * k) % 8) as f32 / 8.;
                let col = if j == 0 { ACCENT } else { POS };
                p = p
                    .stroke_color(rgb(0x3f556b))
                    .line_width(1.)
                    .begin_path()
                    .arc(x, y, r, 0., TAU)
                    .stroke();
                let (u, v) = (x + r * phase.cos(), y - r * phase.sin());
                p = rule(p, (x, y), (u, v), col);
                p = p
                    .fill_color(col)
                    .begin_path()
                    .arc(u, v, 2.3, 0., TAU)
                    .fill();
                if i == 2 {
                    p = mark(p, x, 114., &j.to_string(), FAINT, "500 10px monospace");
                }
            }
        }
        p
    })
    .h(px(124.))
    .w_full()
    .flex_none()
    .label(move || {
        format!(
            "Phase at translations zero through seven on x, y and z for q {}",
            fractions(desk.mode.get().q)
        )
    })
    .on_layout(move |b: &Bounds<Points>| width.set(b.size.width.0))
}

fn chart(desk: Desk, stack: bool) -> View {
    let select = desk.mode;
    let plot = view()
        .min_w(px(0.))
        .gap(px(4.))
        .when(!stack, |v| v.flex_1())
        .child(caption("RECIPROCAL MAP   /   qᵧ ↑", AQUA))
        .child(map(desk))
        .child(
            body(
                "Select a marker to inspect the lowest frequency along qz. One marker can cover several negative waves.",
                12.3,
                FAINT,
            )
            .whitespace_normal(),
        );
    let inspect = view().min_w(px(0.)).gap(px(9.)).when(!stack,|v|v.flex_1())
        .child(caption("SELECTED WAVE",ACCENT))
        .child(strong(move || format!("q = {}",fractions(select.get().q)),19.,ON_NIGHT).tabular_nums())
        .child(body(move || {
            let s = select.get();
            let k = images(s.q);
            let units = if k == 1 { "cell" } else { "cells" };
            let count = k * desk.periodic.cases[s.row].atoms;
            format!("{}   ·   {k} {units}   ·   {count} atoms", signed(fine(s.row,s.q)))
        },13.,ON_NIGHT).tabular_nums().whitespace_normal())
        .child(row().flex_wrap().gap(px(5.))
            .child(symbol("Previous column",Glyph::Back,move || step_column(desk,-1)).bg(PAPER))
            .child(symbol("Next column",Glyph::Forward,move || step_column(desk,1)).bg(PAPER))
            .child(action("Weakest wave",false,None,move || {
                let s=select.get_untracked();
                select.set(desk.periodic.select(s.row,s.grid));
            })))
        .child(view().h(px(1.)).bg(NIGHT_MULLION))
        .child(caption("PHASE BY TRANSLATION",AQUA))
        .child(phases(desk))
        .child(body("Read left to right, one cell at a time. The dial angle shows the phase of the wave.",12.3,FAINT).whitespace_normal());
    obsidian_surface()
        .p(px(17.))
        .gap(px(14.))
        .child(
            view()
                .gap(px(18.))
                .min_w(px(0.))
                .when(!stack, |v| v.flex_row())
                .child(plot)
                .child(inspect),
        )
        .child(
            row()
                .flex_wrap()
                .gap(px(14.))
                .child(strong("●   Positive", 12., POS))
                .child(strong("◆   Negative", 12., NEG))
                .child(strong("·   Skipped", 12., FAINT))
                .child(strong("◎   Selected", 12., ACCENT)),
        )
}

fn readout(desk: Desk) -> View {
    let p = desk.periodic;
    let select = desk.mode;
    let result = computed(move || p.scan(select.get()));
    let tint = move || match result.get().decision {
        Decision::Negative => RUST,
        Decision::Positive => TEAL,
        Decision::Unresolved => MUTED,
    };
    let hint = move || {
        let s = select.get();
        if s.row == p.example && s.grid == 2 {
            "Small residual forces can hide a downhill direction. Select 4³ to test waves that repeat every four cells."
        } else if s.row == p.example {
            "This wave was absent from 2³. Compare the later AgCu structure after two further relaxations."
        } else if s.row == p.later {
            "The 16-atom structure passed the sampled test. Other periods and physical models remain open."
        } else {
            "Change the grid to test different periods. Use the arrows beside the counter to change structures."
        }
    };
    surface()
        .p(px(17.))
        .gap(px(10.))
        .child(caption("SAMPLING GRID", MUTED))
        .child(
            row()
                .gap(px(6.))
                .children(modes::GRIDS.into_iter().zip(["2³", "4³", "8³"]).map(
                    move |(grid, title)| {
                        switch(
                            title,
                            move || select.get().grid == grid,
                            move || {
                                select.set(p.select(select.get_untracked().row, grid));
                            },
                            false,
                        )
                        .flex_1()
                    },
                )),
        )
        .child(body(
            move || {
                format!(
                    "{} wavevectors from the stored 8³ grid",
                    select.get().grid.pow(3)
                )
            },
            12.3,
            MUTED,
        ))
        .child(line())
        .child(caption("LOWEST SIGNED FREQUENCY", MUTED))
        .child(
            strong(move || signed(result.get().minimum_thz[1]), 30., INK)
                .tabular_nums()
                .text_color(tint),
        )
        .child(
            strong(
                move || match result.get().decision {
                    Decision::Negative => "Negative mode detected",
                    Decision::Positive => "No negative mode sampled",
                    Decision::Unresolved => "Step check unresolved",
                },
                15.,
                INK,
            )
            .text_color(tint),
        )
        .child(
            body(
                move || {
                    format!(
                        "q = {}   ·   {} negative wavevectors",
                        fractions(result.get().weakest_eighths),
                        result.get().negative_points_fine
                    )
                },
                12.5,
                MUTED,
            )
            .whitespace_normal(),
        )
        .child(line())
        .child(body(hint, 13., INK).whitespace_normal())
        .child(
            row()
                .gap(px(6.))
                .flex_wrap()
                .child(action("Later AgCu", true, None, move || {
                    select.set(p.select(p.later, 8))
                }))
                .child(action("Reset example", false, None, move || {
                    select.set(p.initial())
                })),
        )
}

pub fn page(desk: Desk) -> View {
    let p = desk.periodic;
    let select = desk.mode;
    let wide = window().width.0 >= 975.;
    let stack = window().width.0 < 680.;
    let catalog = signal(false);
    let summary = format!(
        "{} of {} first relaxations had a negative mode on 8³. All {} structures reproduced their \
         archived 4³ and 8³ labels. Negative values denote imaginary frequencies. These finite \
         samples from one model cannot establish physical stability.",
        p.first_negatives,
        p.first_total,
        p.cases.len()
    );
    let evidence = move || {
        let s = select.get();
        let c = &p.cases[s.row];
        let [a, b] = p.scan(s).minimum_thz;
        let origin = if c.id.starts_with("second-") {
            "first guided structure"
        } else {
            "parent"
        };
        let delta = c.delta.map_or_else(String::new, |v| {
            format!("   ·   ΔE {v:+.3} meV/atom from {origin}")
        });
        format!(
            "{} atoms   ·   Peak force {:.6} eV/Å   ·   Minima at 0.00025 and 0.000125 Å   \
             {a:+.5} / {b:+.5} THz{delta}",
            c.atoms, c.force
        )
    };
    view()
        .gap(px(13.))
        .min_w(px(0.))
        .child(
            row()
                .flex_wrap()
                .justify_between()
                .gap(px(9.))
                .child(
                    view()
                        .min_w(px(0.))
                        .gap(px(1.))
                        .child(caption("PERIODIC MODES    /    FOILES EAM", TEAL))
                        .child(
                            strong(move || p.cases[select.get().row].label(), 20.5, INK)
                                .whitespace_normal()
                                .role(AccessibilityRole::Header),
                        ),
                )
                .child(
                    row()
                        .gap(px(7.))
                        .flex_wrap()
                        .child(
                            symbol("Previous structure", Glyph::Back, move || {
                                desk.step_mode(-1)
                            })
                            .bg(PANEL),
                        )
                        .child(
                            press("Browse structures", move || catalog.update(|v| *v = !*v))
                                .bg(PANEL)
                                .px(px(10.))
                                .min_h(px(32.))
                                .child(
                                    strong(
                                        move || {
                                            format!("{} / {}", select.get().row + 1, p.cases.len())
                                        },
                                        13.,
                                        TEAL,
                                    )
                                    .tabular_nums(),
                                )
                                .child(glyph(Glyph::Down, TEAL, 14.)),
                        )
                        .child(
                            symbol("Next structure", Glyph::Forward, move || desk.step_mode(1))
                                .bg(PANEL),
                        ),
                ),
        )
        .child(dynamic(move || {
            catalog.get().then(|| {
                surface()
                    .p(px(12.))
                    .gap(px(8.))
                    .child(caption("STRUCTURES   /   8³ REFERENCE", MUTED))
                    .child(
                        row()
                            .flex_wrap()
                            .gap(px(5.))
                            .children(p.cases.iter().enumerate().map(move |(i, c)| {
                                let color = if c.eight == "negative" { RUST } else { TEAL };
                                press(c.id.clone(), move || {
                                    select.set(p.select(i, select.get_untracked().grid));
                                    catalog.set(false);
                                })
                                .px(px(8.))
                                .py(px(6.))
                                .border_1()
                                .border_color(color)
                                .child(strong(
                                    format!(
                                        "{}  {}",
                                        if c.eight == "negative" { "−" } else { "+" },
                                        c.id
                                    ),
                                    11.8,
                                    color,
                                ))
                            })),
                    )
            })
        }))
        .child(
            view()
                .gap(px(13.))
                .min_w(px(0.))
                .when(wide, |v| v.flex_row().items_stretch())
                .child(readout(desk).when(wide, |v| v.w(px(327.)).flex_none()))
                .child(chart(desk, stack).when(wide, |v| v.flex_1())),
        )
        .child(
            surface()
                .gap(px(8.))
                .p(px(15.))
                .child(
                    row()
                        .flex_wrap()
                        .gap(px(12.))
                        .justify_between()
                        .child(caption("EVIDENCE   /   LOCAL REPLAY", MUTED))
                        .child(
                            row()
                                .flex_wrap()
                                .gap(px(6.))
                                .child(action("Open study", false, Some(Glyph::Open), move || {
                                    desk.open_study()
                                }))
                                .child(action(
                                    "Save mode study",
                                    false,
                                    Some(Glyph::Save),
                                    move || desk.save(),
                                )),
                        ),
                )
                .child(body(evidence, 12.8, INK).whitespace_normal().tabular_nums())
                .child(body(summary, 12.8, MUTED).whitespace_normal()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn map_picks_only_sampled_columns_at_all_sizes() {
        let p = modes::panel().unwrap();
        for width in [196., 336., 650.] {
            let m = Map::new(width, 318.);
            for grid in modes::GRIDS {
                let s = p.select(p.example, grid);
                for i in 0..8 {
                    for j in 0..8 {
                        let (x, y) = m.center(i, j);
                        let point = m.pick(s, x, y);
                        assert_eq!(point.is_some(), i % (8 / grid) == 0 && j % (8 / grid) == 0);
                        if let Some(q) = point {
                            assert!(
                                modes::axis(grid).all(|k| fine(s.row, q) <= fine(s.row, [i, j, k]))
                            );
                        }
                    }
                }
                assert!(m.pick(s, -5., 100.).is_none());
                assert!(m.pick(s, 0., -100.).is_none());
            }
        }
    }
}
