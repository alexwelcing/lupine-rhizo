use super::*;
use crate::study::{Measurement, OFFSETS, Order, TOLERANCES};
use lupine_engines::Engine;

fn formula(s: &str) -> String {
    const NUMS: [char; 10] = ['₀', '₁', '₂', '₃', '₄', '₅', '₆', '₇', '₈', '₉'];
    let mut result = String::new();
    let mut numbers = String::new();
    for ch in s.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_digit() {
            numbers.push(ch);
        } else {
            if numbers != "1" {
                result.extend(numbers.bytes().map(|c| NUMS[(c - b'0') as usize]));
            }
            numbers.clear();
            if ch != ' ' {
                result.push(ch);
            }
        }
    }
    result
}

fn offset(n: i32) -> &'static str {
    match n {
        10_000 => "+10,000 eV",
        -10_000 => "−10,000 eV",
        -100_000 => "−100,000 eV",
        _ => "0 eV",
    }
}

fn comparison(desk: Desk) -> View {
    let counts = move |o| desk.analysis.with(|s| s.summary(o).outside_tolerance);
    view()
        .gap(px(1.0))
        .child(
            row()
                .gap(px(12.0))
                .items_baseline()
                .child(
                    strong(move || counts(Order::RoundFirst).to_string(), 31.0, RUST)
                        .line_height(px(38.0))
                        .tabular_nums(),
                )
                .child(body("→", 25.0, MUTED))
                .child(
                    strong(move || counts(Order::SubtractFirst).to_string(), 31.0, TEAL)
                        .line_height(px(38.0))
                        .tabular_nums(),
                )
                .child(body("of 1,238 pairs", 15.0, MUTED)),
        )
        .child(body(
            move || {
                desk.analysis.with(|s| {
                    format!(
                        "Outside ±{} meV  ·  round first → subtract first",
                        s.settings.tolerance_mev
                    )
                })
            },
            13.0,
            MUTED,
        ))
}

fn marker(color: Rgba, diamond: bool) -> CanvasView {
    canvas(move || {
        let p = Painter::new().fill_color(color).begin_path();
        if diamond {
            p.move_to(6.0, 0.5)
                .line_to(11.5, 6.0)
                .line_to(6.0, 11.5)
                .line_to(0.5, 6.0)
                .close_path()
                .fill()
        } else {
            p.arc(6.0, 6.0, 4.5, 0.0, std::f32::consts::TAU).fill()
        }
    })
    .size(px(12.0))
}

fn legend(desk: Desk, over: bool) -> View {
    row()
        .gap(px(5.0))
        .child(marker(if over { APRICOT } else { AQUA }, over))
        .child(
            body(
                move || {
                    desk.analysis.with(|s| {
                        let failures = s.summary(s.settings.order).outside_tolerance;
                        let count = if over {
                            failures
                        } else {
                            s.rows.len() - failures
                        };
                        let count = if count >= 1000 {
                            format!("1,{:03}", count - 1000)
                        } else {
                            count.to_string()
                        };
                        format!("{count} {}", if over { "outside" } else { "within" })
                    })
                },
                13.0,
                ON_NIGHT,
            )
            .tabular_nums(),
        )
}

fn plot(desk: Desk) -> View {
    let zoom = move || desk.magnify.get();
    view()
        .bg(NIGHT)
        .rounded(px(17.0))
        .pt(px(19.0))
        .pb(px(16.0))
        .px(px(21.0))
        .gap(px(12.0))
        .child(
            row()
                .justify_between()
                .gap(px(10.0))
                .flex_wrap()
                .child(row().gap(px(4.0)).children(Order::BOTH.map(|o| {
                    switch(
                        o.name(),
                        move || desk.order() == o,
                        move || desk.configure(|s| s.order = o),
                        true,
                    )
                })))
                .child(
                    body(
                        move || {
                            desk.analysis.with(|s| {
                                let value = s.summary(s.settings.order).max_abs_error_mev;
                                format!("Peak error  {value:.5} meV")
                            })
                        },
                        14.0,
                        ON_NIGHT,
                    )
                    .tabular_nums(),
                ),
        )
        .child(
            row()
                .gap(px(12.0))
                .flex_wrap()
                .justify_between()
                .child(strong("Signed error (meV)", 14.0, FAINT))
                .child(
                    row()
                        .gap(px(16.0))
                        .child(legend(desk, false))
                        .child(legend(desk, true)),
                ),
        )
        .child(charts::study(desk))
        .child(
            row()
                .justify_between()
                .gap(px(10.0))
                .flex_wrap()
                .child(body("Select a point or use the arrow keys.", 13.0, FAINT))
                .child(
                    when(
                        move || desk.order() == Order::SubtractFirst,
                        move || {
                            press("Toggle magnification of the error axis", move || {
                                desk.magnify.update(|v| *v = !*v)
                            })
                            .min_h(px(28.0))
                            .rounded(px(6.0))
                            .px(px(7.0))
                            .hover(|s| s.bg(rgb(0x225258)))
                            .child(strong(
                                move || {
                                    if zoom() {
                                        "Restore scale"
                                    } else {
                                        "Magnify errors"
                                    }
                                },
                                13.0,
                                LIME,
                            ))
                        },
                    )
                    .otherwise(move || {
                        press("Select pair with largest error", move || {
                            desk.selected
                                .set(desk.analysis.with_untracked(|s| s.worst()))
                        })
                        .min_h(px(28.0))
                        .rounded(px(6.0))
                        .px(px(7.0))
                        .hover(|s| s.bg(rgb(0x225258)))
                        .child(strong("Largest error", 13.0, LIME))
                    }),
                ),
        )
}

fn stepper(
    label: &'static str,
    value: impl IntoReactive<SharedString>,
    width: f32,
    down: impl Fn() + 'static,
    up: impl Fn() + 'static,
    disable_down: impl Fn() -> bool + 'static,
    disable_up: impl Fn() -> bool + 'static,
) -> View {
    row().gap(px(10.0)).child(strong(label, 14.0, INK)).child(
        row()
            .rounded(px(9.0))
            .bg(PANEL)
            .border_1()
            .border_color(BORDER)
            .child(
                symbol("Decrease", Glyph::Down, down)
                    .label(format!("Decrease {label}"))
                    .disabled(disable_down),
            )
            .child(
                strong(value, 14.0, INK)
                    .w(px(width))
                    .text_center()
                    .tabular_nums(),
            )
            .child(
                symbol("Increase", Glyph::Up, up)
                    .label(format!("Increase {label}"))
                    .disabled(disable_up),
            ),
    )
}

fn controls(desk: Desk) -> View {
    let tolerance = move || desk.analysis.with(|s| s.settings.tolerance_mev);
    let shift = move || desk.analysis.with(|s| s.settings.offset_ev);
    let ti = move || {
        TOLERANCES
            .iter()
            .position(|x| *x == tolerance())
            .unwrap_or(3)
    };
    let oi = move || OFFSETS.iter().position(|x| *x == shift()).unwrap_or(1);
    row()
        .flex_wrap()
        .gap(px(12.0))
        .justify_between()
        .py(px(4.0))
        .child(stepper(
            "Tolerance",
            move || format!("{} meV", tolerance()),
            82.0,
            move || desk.configure(|s| s.tolerance_mev = TOLERANCES[ti().saturating_sub(1)]),
            move || {
                desk.configure(|s| {
                    s.tolerance_mev = TOLERANCES[(ti() + 1).min(TOLERANCES.len() - 1)]
                })
            },
            move || ti() == 0,
            move || ti() + 1 == TOLERANCES.len(),
        ))
        .child(stepper(
            "Offset",
            move || offset(shift()),
            100.0,
            move || desk.configure(|s| s.offset_ev = OFFSETS[(oi() + 1).min(OFFSETS.len() - 1)]),
            move || desk.configure(|s| s.offset_ev = OFFSETS[oi().saturating_sub(1)]),
            move || oi() + 1 == OFFSETS.len(),
            move || oi() == 0,
        ))
        .child(
            press("Reset study and selected frame", move || desk.reset())
                .min_h(px(36.0))
                .px(px(7.0))
                .rounded(px(7.0))
                .hover(|s| s.bg(WASH))
                .child(glyph(Glyph::Reset, TEAL, 15.0))
                .child(strong("Reset", 14.0, TEAL)),
        )
}

fn pair(desk: Desk) -> Measurement {
    desk.analysis.with(|s| s.rows[desk.selected.get()])
}

fn value_line(
    label: impl IntoReactive<SharedString>,
    value: impl IntoReactive<SharedString>,
) -> View {
    row()
        .gap(px(8.0))
        .justify_between()
        .flex_wrap()
        .child(body(label, 14.0, MUTED))
        .child(strong(value, 14.0, INK).tabular_nums())
}

fn result_row(desk: Desk, order: Order) -> View {
    let error = move || pair(desk).estimate(order).error_mev;
    let outside = move || {
        desk.analysis
            .with(|s| error().abs() > s.settings.tolerance_mev)
    };
    let active = move || desk.order() == order;
    let signed = move || {
        let v = error();
        if v != 0.0 && v.abs() < 1e-6 {
            format!("{v:+.2e}")
        } else {
            format!("{v:+.6}")
        }
        .replace('-', "−")
    };
    press(order.name(), move || desk.configure(|s| s.order = order))
        .accessibility_state(move || AccessibilityState {
            selected: active(),
            ..Default::default()
        })
        .label(move || {
            format!(
                "{}: {:.7} millielectronvolts, error {}. {}",
                order.name(),
                pair(desk).estimate(order).gap_mev,
                signed(),
                if outside() {
                    "Outside tolerance"
                } else {
                    "Within tolerance"
                }
            )
        })
        .justify_between()
        .px(px(10.0))
        .py(px(11.0))
        .rounded(px(9.0))
        .bg(move || {
            if active() {
                if outside() { PEACH } else { WASH }
            } else {
                PAPER
            }
        })
        .hover(|s| s.bg(rgb(0xe4ede8)))
        .child(
            view()
                .gap(px(2.0))
                .child(strong(order.name(), 14.0, INK))
                .child(
                    body(
                        move || format!("{:.6}", pair(desk).estimate(order).gap_mev),
                        14.0,
                        MUTED,
                    )
                    .tabular_nums(),
                ),
        )
        .child(
            view()
                .items_end()
                .gap(px(2.0))
                .child(
                    strong(signed, 17.0, INK)
                        .tabular_nums()
                        .text_color(move || if outside() { RUST } else { TEAL }),
                )
                .child(body(
                    move || {
                        if outside() {
                            "Outside tolerance"
                        } else {
                            "Within tolerance"
                        }
                    },
                    12.0,
                    MUTED,
                )),
        )
}

fn inspector(desk: Desk) -> View {
    let delta = move || desk.analysis.with(|s| s.settings.offset_ev);
    surface()
        .p(px(22.0))
        .gap(px(14.0))
        .justify_between()
        .child(
            view()
                .gap(px(4.0))
                .child(
                    row()
                        .justify_between()
                        .child(
                            strong(
                                move || format!("Frame {}", pair(desk).pair.frame_id),
                                23.0,
                                INK,
                            )
                            .letter_spacing(px(-0.45))
                            .role(AccessibilityRole::Header),
                        )
                        .child(
                            row()
                                .gap(px(4.0))
                                .child(
                                    symbol("Previous pair by error", Glyph::Back, move || {
                                        desk.step_frame(-1)
                                    })
                                    .border_1()
                                    .border_color(BORDER),
                                )
                                .child(
                                    symbol("Next pair by error", Glyph::Forward, move || {
                                        desk.step_frame(1)
                                    })
                                    .border_1()
                                    .border_color(BORDER),
                                ),
                        ),
                )
                .child(
                    body(move || formula(&pair(desk).pair.formula), 19.0, TEAL)
                        .label(move || pair(desk).pair.formula.clone()),
                ),
        )
        .child(line())
        .child(
            view()
                .gap(px(9.0))
                .child(caption(
                    move || {
                        if delta() == 0 {
                            "CELL ENERGIES   /   eV"
                        } else {
                            "SHIFTED ENERGIES   /   eV"
                        }
                    },
                    MUTED,
                ))
                .child(value_line(
                    move || format!("Frame {}", pair(desk).pair.frame_id),
                    move || {
                        format!("{:.10}", pair(desk).pair.frame_ev + f64::from(delta()))
                            .replace('-', "−")
                    },
                ))
                .child(value_line(
                    move || format!("Reference {}", pair(desk).pair.reference_id),
                    move || {
                        format!("{:.10}", pair(desk).pair.base_ev + f64::from(delta()))
                            .replace('-', "−")
                    },
                ))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(strong("64-bit gap", 15.0, INK))
                        .child(
                            strong(
                                move || format!("{:.6} meV", pair(desk).reference_gap_mev),
                                16.0,
                                INK,
                            )
                            .tabular_nums(),
                        ),
                ),
        )
        .child(line())
        .child(
            view()
                .gap(px(7.0))
                .child(
                    row()
                        .justify_between()
                        .child(caption("GAP   /   meV", MUTED))
                        .child(caption("ERROR   /   meV", MUTED)),
                )
                .children(Order::BOTH.map(|order| result_row(desk, order))),
        )
        .child(body(
            move || {
                if delta() == 0 {
                    "Both paths store 32-bit values. Only the order of rounding changes."
                } else {
                    "The same offset is added to both totals. Compare with the original 64-bit gap."
                }
            },
            14.0,
            MUTED,
        ))
}

pub fn page(desk: Desk, narrow: bool) -> View {
    let half = view().gap(px(13.0)).child(plot(desk)).child(controls(desk));
    view()
        .gap(px(21.0))
        .child(
            view()
                .gap(px(16.0))
                .when(!narrow, |v| v.flex_row().items_center().justify_between())
                .child(
                    title(
                        "Subtract before compressing",
                        "How much of a small energy difference survives 32-bit storage?",
                    )
                    .when(!narrow, |v| v.flex_1()),
                )
                .child(comparison(desk)),
        )
        .child(
            view()
                .gap(px(21.0))
                .when(!narrow, |v| v.flex_row())
                .child(half.when(!narrow, |v| v.flex_1().min_w(px(0.0))))
                .child(inspector(desk).when(!narrow, |v| {
                    v.w(move || px((window().width.0 * 0.316).clamp(343.0, 417.0)))
                })),
        )
        .child(
            row()
                .border_t_1()
                .border_color(LINE)
                .pt(px(11.0))
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .child(body(
                    "Mixed lithium halides   ·   Tisi et al.   ·   Materials Cloud   ·   CC BY 4.0",
                    13.0,
                    MUTED,
                ))
                .child(
                    link("Verify with PyTorch", move || {
                        desk.choose(Engine::PyTorch);
                        desk.go(Page::Lab);
                    })
                    .disabled(move || desk.busy()),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chemical_notation_drops_singletons_only() {
        assert_eq!(formula("Al1Cl13I11Li12Y3"), "AlCl₁₃I₁₁Li₁₂Y₃");
    }
}
