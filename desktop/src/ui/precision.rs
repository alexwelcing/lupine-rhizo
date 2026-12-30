use super::*;
use crate::study::{Measurement, OFFSETS, Order, TOLERANCES};
use nsh_core::canvas::{CanvasTextAlign as Align, CanvasTextBaseline as Baseline};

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
    let counts = move |o| {
        desk.analysis
            .with(|s| number(s.summary(o).outside_tolerance))
    };
    row()
        .w_full()
        .min_w(px(0.0))
        .flex_wrap()
        .gap(px(10.0))
        .justify_between()
        .child(methods::folio("III", move || {
            desk.analysis.with(|s| match s.input_csv.as_deref() {
                Some(csv) if csv.as_bytes() == crate::study::EXAMPLE_CSV => {
                    "Five test pairs".to_owned()
                }
                Some(_) => format!("Local energies   /   {} pairs", number(s.rows.len())),
                None => format!("Lithium halides   /   {} pairs", number(s.rows.len())),
            })
        }))
        .child(
            row()
                .min_w(px(0.0))
                .gap(px(10.0))
                .flex_wrap()
                .child(caption(
                    move || {
                        desk.analysis
                            .with(|s| format!("OUTSIDE ±{} meV", s.settings.tolerance_mev))
                    },
                    MUTED,
                ))
                .child(
                    strong(
                        move || format!("Round first   {}", counts(Order::RoundFirst)),
                        14.0,
                        RUST,
                    )
                    .tabular_nums(),
                )
                .child(body("→", 15.0, MUTED))
                .child(
                    strong(
                        move || format!("Subtract first   {}", counts(Order::SubtractFirst)),
                        14.0,
                        TEAL,
                    )
                    .tabular_nums(),
                ),
        )
}

// The reference positions stay fixed while changing order, offset, or data.
// A true zero never appears as a positive energy on the logarithmic axis.
const SCALE_MIN: f64 = 1e-7;
const SCALE_MAX: f64 = 1e3;
const DEFAULT_LIMIT: f64 = 1.5;
const SUBTRACT_PEAK: f64 = 0.0017824;
const ROUND_PEAK: f64 = 6.45938;
const ERASED_GAP: f64 = 1.179750;

fn scale_position(mev: f64) -> f32 {
    ((mev.clamp(SCALE_MIN, SCALE_MAX).log10() + 7.0) / 10.0) as f32
}

fn selected_abs_error(desk: Desk) -> f64 {
    desk.analysis.with(|s| {
        s.rows[desk.selected.get().min(s.rows.len() - 1)]
            .estimate(s.settings.order)
            .error_mev
            .abs()
    })
}

fn selected_readout(desk: Desk) -> String {
    let e = selected_abs_error(desk);
    let annotation = if e == 0.0 {
        " · exact zero"
    } else if e < SCALE_MIN {
        " · below scale"
    } else if e > SCALE_MAX {
        " · above scale"
    } else {
        ""
    };
    format!(
        "{}   |error|  {} meV{annotation}",
        row_label(desk),
        display(e, 6)
    )
}

fn draw_ruler(w: f32, error: f64) -> Painter {
    let mut p = Painter::new();
    if w < 140.0 {
        return p;
    }
    let left = 18.0;
    let extent = w - 2.0 * left;
    let axis = 60.5_f32;
    let x_at = |mev| left + scale_position(mev) * extent;
    let decades = [
        "10⁻⁷", "10⁻⁶", "10⁻⁵", "10⁻⁴", "10⁻³", "10⁻²", "10⁻¹", "1", "10", "10²", "10³",
    ];
    p = p
        .stroke_color(FAINT)
        .line_width(1.0)
        .begin_path()
        .move_to(left, axis)
        .line_to(w - left, axis)
        .stroke()
        .text_baseline(Baseline::Middle);
    for (i, label) in decades.iter().enumerate() {
        let x = left + i as f32 * extent / 10.0;
        p = p
            .stroke_color(FAINT)
            .begin_path()
            .move_to(x, axis - 5.0)
            .line_to(x, axis + 6.0)
            .move_to(x - 4.0, axis)
            .line_to(x + 4.0, axis)
            .stroke();
        if i < 10 && w > 365.0 {
            p = p.stroke_color(FAINT.alpha(0.55)).begin_path();
            for tick in 2..10 {
                let m = x + (tick as f32).log10() * extent / 10.0;
                p = p
                    .move_to(m, axis)
                    .line_to(m, axis + if tick == 5 { 5.0 } else { 3.0 });
            }
            p = p.stroke();
        }
        if w > 405.0 || i % 2 == 0 {
            p = p
                .fill_color(NIGHT_RAISED)
                .fill_rect(x - 17.0, 70.0, 34.0, 17.0)
                .font("500 11px system-ui")
                .text_align(Align::Center)
                .fill_color(ON_NIGHT)
                .fill_text(label, x, 78.0);
        }
    }

    // Stagger the leaders horizontally to keep the close 1.18 and 1.5 meV
    // marks distinct. These positions set label spacing only, not data spacing.
    let landmarks = [
        (SCALE_MIN, "FP64 scale", "~10⁻⁷", 0.0, FAINT),
        (SUBTRACT_PEAK, "Subtract peak", "0.00178", 0.23, AQUA),
        (ERASED_GAP, "Frame 24", "1.18", 0.41, ON_NIGHT),
        (DEFAULT_LIMIT, "Default limit", "±1.5", 0.55, APRICOT),
        (ROUND_PEAK, "Round peak", "6.46", 0.70, APRICOT),
        (65.6, "FP32 estimate", "65.6", 0.84, FAINT),
        (349.0, "Barrier shift", "349", 1.0, FAINT),
    ];
    for (i, (mev, name, val, slot, color)) in landmarks.into_iter().enumerate() {
        let x = x_at(mev);
        let anchor = left + extent * slot;
        let align = match i {
            0 => Align::Left,
            6 => Align::Right,
            _ => Align::Center,
        };
        let is_limit = mev == DEFAULT_LIMIT;
        let stroke = if is_limit { RUST } else { color.alpha(0.65) };
        p = p
            .stroke_color(stroke)
            .line_width(if is_limit { 2.0 } else { 1.0 })
            .begin_path()
            .move_to(anchor, 35.0)
            .line_to(x, 51.0)
            .line_to(x, if is_limit { 68.0 } else { axis })
            .stroke()
            .fill_color(color)
            .fill_rect(x - 1.75, axis - 1.75, 3.5, 3.5)
            .text_align(align);
        if w >= 670.0 {
            p = p
                .font("500 11px system-ui")
                .fill_color(color)
                .fill_text(name, anchor, 9.0);
        }
        if w >= 410.0 {
            p = p
                .font("600 12px monospace")
                .fill_color(color)
                .fill_text(val, anchor, 25.0);
        } else {
            p = p.font("600 11px monospace").fill_color(color).fill_text(
                &(i + 1).to_string(),
                anchor,
                24.0,
            );
        }
    }
    if error > 0.0 {
        let x = x_at(error);
        p = p
            .fill_color(LIME)
            .stroke_color(NIGHT)
            .line_width(1.25)
            .begin_path()
            .move_to(x, axis + 1.0)
            .line_to(x - 6.5, axis - 11.0)
            .line_to(x + 6.5, axis - 11.0)
            .close_path()
            .fill()
            .stroke();
    }
    p
}

fn ruler(desk: Desk) -> View {
    let width = signal(0.0_f32);
    obsidian_surface()
        .px(px(14.0)).py(px(9.0)).gap(px(4.0))
        .child(row().w_full().min_w(px(0.0)).flex_wrap().justify_between().gap(px(4.0))
            .child(caption("IEEE 754   /   LOG ENERGY SCALE   ·   meV", AQUA))
            .child(strong(move || selected_readout(desk), 12.4, LIME)
                .font_family("monospace").min_w(px(0.0)).whitespace_normal().tabular_nums()))
        .child(canvas(move || draw_ruler(width.get(), selected_abs_error(desk)))
            .h(px(89.0)).w_full().min_w(px(0.0))
            .on_layout(move |b: &Bounds<Points>| width.set(b.size.width.0))
            .label(move || format!("Logarithmic energy scale in meV. {}", selected_readout(desk))))
        .child(when(move || width.get() < 670.0, || {
            body("1 FP64 ≈ 10⁻⁷   ·   2 Subtract peak 0.00178   ·   3 Frame 24 gap 1.18   ·   4 Default limit ±1.5   ·   5 Round peak 6.46   ·   6 FP32 scale 65.6   ·   7 Barrier 349 meV", 11.8, ON_NIGHT)
        }))
        .child(body("Fixed halide landmarks use zero offset. The FP32 estimate for 10⁵ atoms and the barrier shift are examples. Actual spacing depends on total energy.", 11.8, FAINT).min_w(px(0.0)))
}

fn kernel_inspector(kernels: Vec<crate::simulator::PtxKernelCertificate>) -> View {
    let total = kernels.len();
    if total == 0 {
        return surface().p(px(12.0)).child(body(
            "No PTX certificates in this manifest.",
            13.0,
            MUTED,
        ));
    }
    let verified = kernels
        .iter()
        .filter(|k| k.verdict == "VERIFIED_PTX")
        .count();

    let selected = signal(0_usize);
    let counterexamples: Vec<_> = kernels
        .iter()
        .enumerate()
        .filter_map(|(index, k)| (k.verdict == "REFUTED_COUNTEREXAMPLE").then_some(index))
        .collect();
    surface()
        .p(px(14.0)).gap(px(8.0)).min_w(px(0.0))
        .child(caption("TENSORLEAN   /   PTX KERNEL CERTIFICATES", TEAL))
        .child(row().w_full().min_w(px(0.0)).gap(px(8.0)).flex_wrap()
            .child(arch_stamp(format!("{verified} VERIFIED"), true))
            .child(arch_stamp(format!("{} REFUTED", counterexamples.len()), false))
            .child((!counterexamples.is_empty()).then(move || link("Next counterexample", move || {
                let next = counterexamples.iter().find(|&&idx| idx > selected.get_untracked())
                    .unwrap_or(&counterexamples[0]);
                selected.set(*next);
            }))))
        .child(row().w_full().min_w(px(0.0)).gap(px(10.0))
            .child(symbol("Previous certificate", Glyph::Back, move || {
                selected.update(|i| *i = (*i + total - 1) % total)
            }).border_1().border_color(BORDER))
            .child(strong(move || format!("Kernel {} / {total}", selected.get() + 1), 13.0, INK)
                .flex_1().min_w(px(0.0)).tabular_nums().text_center())
            .child(symbol("Next certificate", Glyph::Forward, move || {
                selected.update(|i| *i = (*i + 1) % total)
            }).border_1().border_color(BORDER)))
        .child(dynamic(move || {
            let k = &kernels[selected.get()];
            let (status, color) = match k.verdict.as_str() {
                "VERIFIED_PTX" => ("Verified", SAGE),
                "REFUTED_COUNTEREXAMPLE" => ("Refuted by counterexample", RUST),
                _ => ("Unknown verdict", MUTED),
            };
            view().min_w(px(0.0)).gap(px(2.0)).selectable(true)
                .child(strong(k.kernel_id.clone(), 12.0, INK).font_family("monospace").whitespace_normal())
                .child(strong(format!("{status}   ·   {} bytes   ·   {} checked statements", number(k.sm90_ptx_bytes), k.verified_theorems.len()), 12.5, color).tabular_nums())
                .child(datum_cell("SM90 PTX   /   SHA-256", k.sm90_ptx_sha256.clone(), true))
        }))
        .child(body("Each check covers a specific kernel and input domain. Use Durable runs to compare the runtime digest.", 12.5, MUTED))
}

fn ptx_ledger(stacked: bool) -> View {
    let manifest = match crate::simulator::bundled_ptx_certificate_manifest() {
        Ok(m) => m,
        Err(err) => {
            return surface().p(px(14.0)).child(strong(
                format!("PTX manifest unavailable. {err}"),
                13.0,
                RUST,
            ));
        }
    };
    let strides = surface().p(px(14.0)).gap(px(7.0)).selectable(true)
        .child(caption("64-BIT STRIDES   /   INDEX LIMITS", TEAL))
        .child(body("Use 64-bit indexing above each signed 32-bit atom ceiling. The limit depends on the model and edge layout.", 13.0, MUTED))
        .children(manifest.foundation_int32_stride_thresholds.into_iter().map(|t| {
            row().w_full().min_w(px(0.0)).items_center().gap(px(12.0))
                .pt(px(6.0)).border_t_1().border_t_color(LINE)
                .child(view().flex_1().min_w(px(0.0))
                    .child(strong(t.display_name.split(" (").next().unwrap_or_default().to_owned(), 13.2, INK).whitespace_normal())
                    .child(body(format!("{} edge floats per atom", number(t.per_atom_edge_floats)), 12.0, MUTED).tabular_nums()))
                .child(strong(format!("{} atoms",number(t.max_safe_atoms_int32)), 13.2, TEAL).tabular_nums())
        }));
    view()
        .min_w(px(0.0))
        .gap(px(12.0))
        .when(!stacked, |v| v.flex_row().items_stretch())
        .child(kernel_inspector(manifest.kernels).when(!stacked, |v| v.flex_1()))
        .child(strides.when(!stacked, |v| v.flex_1()))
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
        .py(px(10.0))
        .px(px(14.0))
        .gap(px(7.0))
        .child(
            row()
                .justify_between()
                .gap(px(10.0))
                .flex_wrap()
                .min_w(px(0.0))
                .child(caption("SIGNED ERROR   /   meV", AQUA))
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
                .min_w(px(0.0))
                .child(
                    row()
                        .gap(px(5.0))
                        .flex_wrap()
                        .min_w(px(0.0))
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
                        .min_w(px(0.0))
                        .child(strong("Pairs", 13.0, FAINT))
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
                .min_w(px(0.0))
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
        .min_w(px(0.0))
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
            .min_w(px(0.0))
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
        .p(px(14.0)).gap(px(10.0))
        .justify_between()
        .child(
            view()
                .gap(px(4.0))
                .min_w(px(0.0))
                .child(caption("SELECTED PAIR", TEAL))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap().min_w(px(0.0))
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
                        .flex_wrap().min_w(px(0.0))
                        .gap(px(8.0))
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
                        .flex_wrap().min_w(px(0.0))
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
    let narrow = narrow && window().width.0 < 900.0;
    let half = view()
        .gap(px(12.0))
        .min_w(px(0.0))
        .child(plot(desk))
        .child(controls(desk));
    view()
        .gap(px(10.0)).min_w(px(0.0))
        .child(comparison(desk))
        .child(ruler(desk))
        .child(
            view()
                .gap(px(12.0))
                .min_w(px(0.0))
                .when(!narrow, |v| v.flex_row().items_start())
                .child(half.when(!narrow, |v| v.flex_1().min_w(px(0.0))))
                .child(inspector(desk).when(!narrow, |v| {
                    v.w(move || px((window().width.0 * 0.289).clamp(315.0, 378.0)))
                })),
        )
        .child(
            row()
                .border_t_1()
                .border_color(BORDER)
                .pt(px(11.0))
                .justify_between()
                .flex_wrap().min_w(px(0.0))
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
                        .flex_wrap().min_w(px(0.0))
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
        .child(ptx_ledger(narrow))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scale_is_logarithmic_and_handles_zero_and_off_scale_imports() {
        assert_eq!(scale_position(0.0), 0.0);
        assert_eq!(scale_position(1e-12), 0.0);
        assert_eq!(scale_position(1e12), 1.0);
        for i in 0..=10 {
            let x = scale_position(10f64.powi(i - 7));
            assert!((x - i as f32 * 0.1).abs() < 1e-6);
        }
    }

    #[test]
    fn ruler_reference_marks_match_bundled_halides() {
        let study = crate::study::Analysis::evaluate(Default::default()).unwrap();
        assert_eq!(study.settings.tolerance_mev, DEFAULT_LIMIT);
        assert!((study.round_first.max_abs_error_mev - ROUND_PEAK).abs() < 5e-6);
        assert!((study.subtract_first.max_abs_error_mev - SUBTRACT_PEAK).abs() < 5e-8);
        let frame = &study.rows[study.index_of(24).unwrap()];
        assert!(frame.erased(Order::RoundFirst));
        assert!((frame.reference_gap_mev - ERASED_GAP).abs() < 5e-7);
    }

    #[test]
    fn chemical_notation_drops_singletons_only() {
        assert_eq!(formula("Al1Cl13I11Li12Y3"), "AlCl₁₃I₁₁Li₁₂Y₃");
    }
}
