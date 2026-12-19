use super::*;
use crate::study::{Measurement, OFFSETS, Order, TOLERANCES};

fn number(value: usize) -> String {
    if value < 1000 {
        value.to_string()
    } else {
        format!("{},{:03}", value / 1000, value % 1000)
    }
}

fn display(value: f64, decimals: usize) -> String {
    if value != 0.0 && (value.abs() < 10.0_f64.powi(-(decimals as i32)) || value.abs() >= 1e9) {
        format!("{value:.5e}")
    } else {
        format!("{value:.decimals$}")
    }
    .replace('-', "−")
}

fn row_label(desk: Desk) -> String {
    let n = pair(desk).pair.frame_id;
    if desk.local_study() {
        format!("Row {n}")
    } else {
        format!("Frame {n}")
    }
}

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
    surface()
        .px(px(14.0))
        .py(px(10.0))
        .gap(px(2.0))
        .child(caption("OUTSIDE TOLERANCE · ROUND → SUBTRACT", MUTED))
        .child(
            row()
                .gap(px(10.0))
                .flex_wrap()
                .items_baseline()
                .child(
                    strong(move || number(counts(Order::RoundFirst)), 27.0, RUST)
                        .line_height(px(33.0))
                        .tabular_nums(),
                )
                .child(body("→", 22.0, MUTED))
                .child(
                    strong(move || number(counts(Order::SubtractFirst)), 27.0, TEAL)
                        .line_height(px(33.0))
                        .tabular_nums(),
                )
                .child(body(
                    move || {
                        desk.analysis.with(|s| {
                            if s.rows.len() == 1 {
                                "of 1 pair".to_string()
                            } else {
                                format!("of {} pairs", number(s.rows.len()))
                            }
                        })
                    },
                    14.0,
                    MUTED,
                )),
        )
        .child(body(
            move || {
                desk.analysis.with(|s| {
                    format!(
                        "Limit ±{} meV · binary32 totals vs binary64 difference",
                        s.settings.tolerance_mev
                    )
                })
            },
            12.2,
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
                        let count = number(count);
                        format!("{count} {}", if over { "outside" } else { "within" })
                    })
                },
                12.5,
                ON_NIGHT,
            )
            .tabular_nums(),
        )
}

fn plot(desk: Desk) -> View {
    let zoom = move || desk.magnify.get();
    obsidian_surface()
        .pt(px(16.0))
        .pb(px(15.0))
        .px(px(19.0))
        .gap(px(11.0))
        .child(
            row()
                .justify_between()
                .gap(px(10.0))
                .flex_wrap()
                .child(caption("PLATE 01 · SIGNED PRECISION ERROR SPECTRUM", AQUA))
                .child(
                    body(
                        move || {
                            desk.analysis.with(|s| {
                                let value = s.summary(s.settings.order).max_abs_error_mev;
                                format!("Peak |error|  {} meV", display(value, 5))
                            })
                        },
                        13.0,
                        ON_NIGHT,
                    )
                    .font_family("monospace")
                    .tabular_nums(),
                ),
        )
        .child(
            row()
                .justify_between()
                .gap(px(10.0))
                .flex_wrap()
                .child(
                    row()
                        .gap(px(5.0))
                        .flex_wrap()
                        .children(Order::BOTH.map(|o| {
                            switch(
                                o.name(),
                                move || desk.order() == o,
                                move || desk.configure(|s| s.order = o),
                                true,
                            )
                        })),
                )
                .child(
                    row()
                        .gap(px(14.0))
                        .flex_wrap()
                        .child(strong("Signed error (meV)", 13.0, FAINT))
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
                .child(
                    when(
                        move || desk.analysis.with(|s| s.erased_count(s.settings.order) > 0),
                        move || {
                            press("Inspect a nonzero gap rounded to zero", move || {
                                let current = desk.selected.get_untracked();
                                if let Some(index) =
                                    desk.analysis.with_untracked(|s| s.next_erased(current))
                                {
                                    desk.selected.set(index);
                                }
                            })
                            .min_h(px(28.0))
                            .px(px(9.0))
                            .rounded(px(1.0))
                            .border_1()
                            .border_color(APRICOT.alpha(0.6))
                            .bg(NIGHT_KEY)
                            .hover(|s| s.bg(NIGHT_KEY_HOVER))
                            .child(strong(
                                move || {
                                    desk.analysis
                                        .with(|s| match s.erased_count(s.settings.order) {
                                            1 => "Inspect 1 erased gap".to_string(),
                                            n => format!("Inspect {n} erased gaps"),
                                        })
                                },
                                12.5,
                                APRICOT,
                            ))
                            .child(glyph(Glyph::Next, APRICOT, 13.5))
                        },
                    )
                    .otherwise(move || {
                        row().child(body("No nonzero gaps rounded to zero.", 12.5, FAINT))
                    }),
                )
                .child(
                    when(
                        move || desk.order() == Order::SubtractFirst,
                        move || {
                            press("Toggle magnification of the error axis", move || {
                                desk.magnify.update(|v| *v = !*v)
                            })
                            .min_h(px(28.0))
                            .rounded(px(1.0))
                            .border_1()
                            .border_color(NIGHT_MULLION)
                            .bg(NIGHT_KEY)
                            .px(px(9.0))
                            .hover(|s| s.bg(NIGHT_KEY_HOVER))
                            .child(strong(
                                move || {
                                    if zoom() {
                                        "Restore scale"
                                    } else {
                                        "Magnify errors"
                                    }
                                },
                                12.5,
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
                        .rounded(px(1.0))
                        .border_1()
                        .border_color(NIGHT_MULLION)
                        .bg(NIGHT_KEY)
                        .px(px(9.0))
                        .hover(|s| s.bg(NIGHT_KEY_HOVER))
                        .child(strong("Largest error", 12.5, LIME))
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
    row()
        .gap(px(9.0))
        .flex_wrap()
        .child(strong(label, 13.5, INK))
        .child(
            row()
                .rounded(px(1.5))
                .bg(PANEL)
                .border_1()
                .border_color(BORDER)
                .child(
                    symbol("Decrease", Glyph::Down, down)
                        .label(format!("Decrease {label}"))
                        .disabled(disable_down),
                )
                .child(
                    strong(value, 13.5, INK)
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
    surface().px(px(14.0)).py(px(10.0)).child(
        row()
            .flex_wrap()
            .gap(px(12.0))
            .justify_between()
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
                move || {
                    desk.configure(|s| s.offset_ev = OFFSETS[(oi() + 1).min(OFFSETS.len() - 1)])
                },
                move || desk.configure(|s| s.offset_ev = OFFSETS[oi().saturating_sub(1)]),
                move || oi() + 1 == OFFSETS.len(),
                move || oi() == 0,
            ))
            .child(
                press("Reset study and selected frame", move || desk.reset())
                    .min_h(px(34.0))
                    .px(px(10.0))
                    .rounded(px(1.5))
                    .border_1()
                    .border_color(BORDER)
                    .bg(PANEL)
                    .hover(|s| s.bg(WASH))
                    .child(glyph(Glyph::Reset, TEAL, 14.5))
                    .child(strong("Reset", 13.2, TEAL)),
            ),
    )
}

fn pair(desk: Desk) -> Measurement {
    desk.analysis
        .with(|s| s.rows[desk.selected.get().min(s.rows.len() - 1)].clone())
}

fn value_line(
    label: impl IntoReactive<SharedString>,
    value: impl IntoReactive<SharedString>,
) -> View {
    row()
        .gap(px(8.0))
        .justify_between()
        .flex_wrap()
        .min_w(px(0.0))
        .child(body(label, 13.5, MUTED).min_w(px(0.0)))
        .child(strong(value, 13.5, INK).tabular_nums().min_w(px(0.0)))
}

fn result_row(desk: Desk, order: Order) -> View {
    let error = move || pair(desk).estimate(order).error_mev;
    let outside = move || {
        desk.analysis
            .with(|s| error().abs() > s.settings.tolerance_mev)
    };
    let active = move || desk.order() == order;
    let lost = move || pair(desk).erased(order);
    let status = move || match (lost(), outside()) {
        (true, false) => "Erased · within limit",
        (true, true) => "Erased · over limit",
        (false, true) => "Outside tolerance",
        (false, false) => "Within tolerance",
    };
    let signed = move || {
        let v = error();
        if v != 0.0 && !(1e-6..1e5).contains(&v.abs()) {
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
                status()
            )
        })
        .w_full()
        .min_w(px(0.0))
        .justify_between()
        .flex_wrap()
        .gap(px(8.0))
        .px(px(11.0))
        .py(px(10.0))
        .rounded(px(0.0))
        .border_1()
        .border_color(move || {
            if active() {
                if outside() || lost() { RUST } else { TEAL }
            } else {
                LINE
            }
        })
        .border_l(px(2.5))
        .border_l_color(move || if outside() || lost() { RUST } else { TEAL })
        .bg(move || {
            if active() {
                if outside() || lost() { PEACH } else { WASH }
            } else {
                PAPER
            }
        })
        .hover(|s| s.bg(WASH))
        .child(
            view()
                .gap(px(2.0))
                .min_w(px(0.0))
                .child(strong(order.name(), 13.5, INK))
                .child(
                    body(
                        move || display(pair(desk).estimate(order).gap_mev, 6),
                        13.2,
                        MUTED,
                    )
                    .tabular_nums(),
                ),
        )
        .child(
            view()
                .items_end()
                .gap(px(2.0))
                .min_w(px(0.0))
                .child(
                    strong(signed, 16.0, INK)
                        .tabular_nums()
                        .text_color(move || if outside() || lost() { RUST } else { TEAL }),
                )
                .child(body(status, 11.8, MUTED)),
        )
}

fn inspector(desk: Desk) -> View {
    let delta = move || desk.analysis.with(|s| s.settings.offset_ev);
    surface()
        .p(px(20.0))
        .gap(px(13.0))
        .justify_between()
        .child(
            view()
                .gap(px(4.0))
                .min_w(px(0.0))
                .child(caption("BAY A · PAIR ARITHMETIC INSPECTOR", TEAL))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(
                            strong(move || row_label(desk), 22.0, INK)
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
                    body(
                        move || {
                            let label = pair(desk).pair.formula;
                            if desk.local_study() {
                                if label.is_empty() {
                                    "Imported energies".to_owned()
                                } else {
                                    label
                                }
                            } else {
                                formula(&label)
                            }
                        },
                        17.0,
                        TEAL,
                    )
                    .min_w(px(0.0)),
                ),
        )
        .child(line())
        .child(
            view()
                .gap(px(8.0))
                .min_w(px(0.0))
                .child(caption(
                    move || {
                        if delta() == 0 {
                            "CELL ENERGIES · eV"
                        } else {
                            "SHIFTED ENERGIES · eV"
                        }
                    },
                    MUTED,
                ))
                .child(value_line(
                    move || {
                        if desk.local_study() {
                            "frame_ev".to_string()
                        } else {
                            row_label(desk)
                        }
                    },
                    move || display(pair(desk).pair.frame_ev + f64::from(delta()), 10),
                ))
                .child(value_line(
                    move || {
                        if desk.local_study() {
                            "base_ev".to_string()
                        } else {
                            format!("Reference {}", pair(desk).pair.reference_id)
                        }
                    },
                    move || display(pair(desk).pair.base_ev + f64::from(delta()), 10),
                ))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(8.0))
                        .min_w(px(0.0))
                        .child(strong("64-bit gap", 14.5, INK))
                        .child(
                            strong(
                                move || format!("{} meV", display(pair(desk).reference_gap_mev, 6)),
                                15.5,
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
                .min_w(px(0.0))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(6.0))
                        .child(caption("GAP · meV", MUTED))
                        .child(caption("ERROR · meV", MUTED)),
                )
                .children(Order::BOTH.map(|order| result_row(desk, order))),
        )
        .child(
            body(
                move || {
                    let m = pair(desk);
                    let limit = desk.analysis.with(|s| s.settings.tolerance_mev);
                    let before = m.round_first.error_mev.abs() > limit;
                    let after = m.subtract_first.error_mev.abs() > limit;
                    if !m.reference_is_exact() && !before && !after {
                        "The 64-bit reference also rounded. A small error here does not establish an exact difference."
                    } else if m.erased(desk.order()) && m.estimate(desk.order()).error_mev.abs() <= limit {
                        if desk.order() == Order::RoundFirst && !m.erased(Order::SubtractFirst) {
                            "The gap vanished within tolerance. Select Subtract first to recover the difference."
                        } else {
                            "The gap vanished within tolerance. A zero gap makes these energies look equal."
                        }
                    } else if m.erased(desk.order()) {
                        if m.erased(Order::SubtractFirst) {
                            "The nonzero gap vanished. Use a smaller offset or keep more precision."
                        } else {
                            "The two totals round to the same value. Select Subtract first to keep the gap."
                        }
                    } else if desk.order() == Order::SubtractFirst && m.erased(Order::RoundFirst) && !after {
                        "The gap is visible again. Rounding both totals first made these two energies look equal."
                    } else if delta() != 0 {
                        "Both totals shifted equally. The reference uses the original 64-bit gap."
                    } else if before && after {
                        "Both orders miss the target here. Keep more precision for this gap."
                    } else if after {
                        "Rounding only the gap misses this target. Keep the original precision."
                    } else if !before {
                        "Both orders meet the tolerance for this pair. Try a tighter tolerance."
                    } else if desk.order() == Order::RoundFirst {
                        "Rounding both totals loses precision. Select Subtract first to compare."
                    } else {
                        "This gap is within tolerance. Verify all pairs with the integer check."
                    }
                },
                13.5,
                MUTED,
            )
            .min_w(px(0.0)),
        )
}

pub fn page(desk: Desk, narrow: bool) -> View {
    let half = view()
        .gap(px(12.0))
        .min_w(px(0.0))
        .child(plot(desk))
        .child(controls(desk));
    view()
        .gap(px(18.0))
        .min_w(px(0.0))
        .child(
            view()
                .gap(px(14.0))
                .min_w(px(0.0))
                .when(!narrow, |v| v.flex_row().items_end().justify_between())
                .child(
                    title(
                        move || {
                            desk.analysis.with(|s| match s.input_csv.as_deref() {
                                Some(csv) if csv.as_bytes() == crate::study::EXAMPLE_CSV => {
                                    "Five test pairs"
                                }
                                Some(_) => "Your energy pairs",
                                None => "When to round an energy gap",
                            })
                        },
                        move || {
                            if desk.local_study() {
                                "Each row compares frame_ev minus base_ev, in eV per cell."
                            } else {
                                "Round both totals to 32 bits, or subtract first and round only the gap."
                            }
                        },
                    )
                    .when(!narrow, |v| v.flex_1()),
                )
                .child(comparison(desk)),
        )
        .child(
            view()
                .gap(px(18.0))
                .min_w(px(0.0))
                .when(!narrow, |v| v.flex_row().items_start())
                .child(half.when(!narrow, |v| v.flex_1().min_w(px(0.0))))
                .child(inspector(desk).when(!narrow, |v| {
                    v.w(move || px((window().width.0 * 0.316).clamp(350.0, 420.0)))
                })),
        )
        .child(
            row()
                .border_t_1()
                .border_color(BORDER)
                .pt(px(11.0))
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .child(
                    body(
                        move || {
                            desk.analysis.with(|s| match s.input_csv.as_deref() {
                                Some(value) if value.as_bytes() == crate::study::EXAMPLE_CSV => {
                                    "Constructed example · Row 5 exceeds tolerance in both orders at 1.5 meV"
                                }
                                Some(_) => "Local CSV · Saved studies include your input data",
                                None => "Lithium halides · Tisi et al. · Materials Cloud · CC BY 4.0",
                            })
                        },
                        12.8,
                        MUTED,
                    )
                    .min_w(px(0.0)),
                )
                .child(
                    row()
                        .gap(px(12.0))
                        .flex_wrap()
                        .min_w(px(0.0))
                        .child(
                            when(
                                move || desk.local_study(),
                                move || link("Halide study", move || desk.example(false)),
                            )
                            .otherwise(move || link("Try five pairs", move || desk.example(true))),
                        )
                        .child(action(
                            "Verify all pairs",
                            true,
                            Some(Glyph::Check),
                            move || desk.verify(),
                        )),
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
