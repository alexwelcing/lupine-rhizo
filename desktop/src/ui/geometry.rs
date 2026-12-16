//! Partner-Lab-First Elastic Error Geometry Workbench (`Lupine Desktop 0.3.1`).
//!
//! Empowers molecular simulation & atomistic ML laboratories to:
//! 1. Bring their own multi-model cubic elasticity CSV (`8`–`17` columns, or
//!    start from the 12-cell lab fine-tuning example / 165-cell 15-metal benchmark),
//! 2. Separate mechanical Born instability (`K, C′, C₄₄ ≤ 0`) and 32-bit
//!    finite-strain rounding noise (`4ε / V₀δ²`) from true model/functional error,
//! 3. Translate Ribbon vs. Consensus Decoupling into concrete simulation actions
//!    (functional recalibration vs. checkpoint selection vs. multi-strain training),
//! 4. Save offline-verifiable `.lupine.json` reports or dispatch their dataset
//!    directly to `.rn.f64` Cloud CUDA PTX GPUs with bit-exact client verification.

use super::*;
use crate::geometry::{
    CurvaturePrecision, ElementGeometryRow, EvaluatedCell, GEOM_OFFSETS_EV, GeometryCohort,
    GeometryGauge, GeometrySourceKind, STRAIN_DELTAS,
};

fn fmt_signed(v: f64, decimals: usize) -> String {
    format!("{v:+.decimals$}").replace('-', "−")
}

fn fmt_num(v: f64, decimals: usize) -> String {
    format!("{v:.decimals$}").replace('-', "−")
}

fn offset_label(n: i32) -> &'static str {
    match n {
        -1_000 => "−1,000 eV",
        -10_000 => "−10,000 eV",
        _ => "0 eV",
    }
}

fn strain_label(delta: f64) -> String {
    format!("{:.2}%", delta * 100.0)
}

fn marker_icon(color: Rgba, diamond: bool) -> CanvasView {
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

fn guide_step(num: &'static str, heading: &'static str, detail: &'static str) -> View {
    view()
        .flex_1()
        .min_w(px(230.0))
        .bg(PAPER)
        .rounded(px(11.0))
        .p(px(13.0))
        .gap(px(4.0))
        .child(
            row()
                .gap(px(8.0))
                .child(
                    row()
                        .bg(TEAL)
                        .rounded(px(999.0))
                        .size(px(20.0))
                        .justify_center()
                        .child(strong(num, 11.5, PANEL)),
                )
                .child(strong(heading, 13.5, INK)),
        )
        .child(body(detail, 13.0, MUTED).line_height(px(18.5)))
}

fn lab_workflow_guide(desk: Desk, narrow: bool) -> AnyElement {
    dynamic(move || {
        if !desk.geometry_guide_open.get() {
            return None;
        }
        let template_label = if cfg!(target_arch = "wasm32") {
            "Copy CSV template"
        } else {
            "Save CSV template"
        };
        Some(
            surface()
                .p(px(17.0))
                .gap(px(12.0))
                .border_color(BORDER)
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(10.0))
                        .child(
                            row()
                                .gap(px(10.0))
                                .flex_wrap()
                                .child(caption("PARTNER LAB WORKFLOW   ·   HOW TO USE THIS BENCH", TEAL))
                                .child(body(
                                    "Diagnose why candidate MLIPs disagree before committing MD or active-learning compute.",
                                    13.5,
                                    MUTED,
                                )),
                        )
                        .child(
                            row()
                                .gap(px(8.0))
                                .child(action(
                                    template_label,
                                    false,
                                    Some(Glyph::Save),
                                    move || desk.save_geometry_template(),
                                ))
                                .child(symbol("Hide workflow guide", Glyph::Close, move || {
                                    desk.geometry_guide_open.set(false)
                                })),
                        ),
                )
                .child(
                    view()
                        .gap(px(12.0))
                        .when(!narrow, |v| v.flex_row().items_stretch())
                        .child(guide_step(
                            "1",
                            "Load your lab's C₁₁, C₁₂, C₄₄ table",
                            "Save the CSV template, fill your models' cubic stiffnesses in GPa against DFT or experiment, and click 'Open CSV, study or run' — or click 'Try lab fine-tuning example' below.",
                        ))
                        .child(guide_step(
                            "2",
                            "Screen Born stability & 32-bit strain noise",
                            "Refused checkpoints (K, C′ or C₄₄ ≤ 0) risk lattice collapse in MD. Toggle '32-bit round-first' and adjust Strain δ to check whether float32 energy readout corrupts your curvature fit.",
                        ))
                        .child(guide_step(
                            "3",
                            "Act on Consensus vs. Decoupled Ribbons",
                            "Upper-right circles (Consensus ribbon) point to shared DFT functional bias. Lower-right diamonds (Decoupled ribbon) mean models flip sign along one mode — don't ensemble-average blindly.",
                        )),
                ),
        )
    })
}

fn factorial_header_readout(desk: Desk) -> View {
    view()
        .gap(px(2.0))
        .items_end()
        .child(
            dynamic(move || {
                let avail = desk.geometry_study.with(|g| g.factorial.available);
                if avail {
                    Some(
                        row()
                            .gap(px(10.0))
                            .items_baseline()
                            .flex_wrap()
                            .child(
                                strong(
                                    move || {
                                        desk.geometry_study.with(|g| {
                                            format!(
                                                "S_func {}",
                                                fmt_signed(g.factorial.s_functional, 3)
                                            )
                                        })
                                    },
                                    25.0,
                                    TEAL,
                                )
                                .line_height(px(32.0))
                                .tabular_nums(),
                            )
                            .child(body("vs", 15.0, MUTED))
                            .child(
                                strong(
                                    move || {
                                        desk.geometry_study.with(|g| {
                                            format!(
                                                "S_arch {}",
                                                fmt_signed(g.factorial.s_architecture, 3)
                                            )
                                        })
                                    },
                                    25.0,
                                    RUST,
                                )
                                .line_height(px(32.0))
                                .tabular_nums(),
                            ),
                    )
                } else {
                    Some(
                        row()
                            .gap(px(8.0))
                            .child(strong("Single-functional cohort", 18.0, INK)),
                    )
                }
            }),
        )
        .child(
            row()
                .gap(px(10.0))
                .flex_wrap()
                .child(
                    body(
                        move || desk.geometry_study.with(|g| g.factorial.label.clone()),
                        13.0,
                        MUTED,
                    )
                    .tabular_nums(),
                )
                .child(when(
                    move || !desk.geometry_guide_open.get(),
                    move || {
                        press("Show partner lab workflow guide", move || {
                            desk.geometry_guide_open.set(true)
                        })
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .bg(WASH)
                        .hover(|s| s.bg(rgb(0xd0ebe0)))
                        .child(strong("How to use →", 12.5, TEAL))
                    },
                )),
        )
}

fn decoupling_card(desk: Desk) -> View {
    let cohort = move || desk.geometry_study.with(|g| g.settings.cohort);
    let precision = move || desk.geometry_study.with(|g| g.settings.precision);

    view()
        .bg(NIGHT)
        .rounded(px(17.0))
        .pt(px(19.0))
        .pb(px(16.0))
        .px(px(21.0))
        .gap(px(12.0))
        .child(
            dynamic(move || {
                let is_165 = desk.geometry_study.with(|g| g.is_bundled_165());
                Some(
                    row()
                        .justify_between()
                        .gap(px(10.0))
                        .flex_wrap()
                        .child(
                            row()
                                .gap(px(4.0))
                                .flex_wrap()
                                .children(GeometryCohort::ALL.map(move |c| {
                                    switch(
                                        c.label(is_165),
                                        move || cohort() == c,
                                        move || desk.configure_geometry(|s| s.cohort = c),
                                        true,
                                    )
                                })),
                        )
                        .child(
                            body(
                                move || {
                                    desk.geometry_study.with(|g| {
                                        format!(
                                            "{}/{} Born-stable  ·  median PR {:.2}",
                                            g.born_stable_cells, g.active_cohort_cells, g.median_pr
                                        )
                                    })
                                },
                                13.5,
                                ON_NIGHT,
                            )
                            .tabular_nums(),
                        ),
                )
            }),
        )
        .child(
            row()
                .justify_between()
                .gap(px(12.0))
                .flex_wrap()
                .child(strong(
                    "Sign agreement across models  (mean pairwise cosine)",
                    13.5,
                    FAINT,
                ))
                .child(
                    row()
                        .gap(px(16.0))
                        .flex_wrap()
                        .child(
                            row()
                                .gap(px(5.0))
                                .child(marker_icon(AQUA, false))
                                .child(
                                    body(
                                        move || {
                                            desk.geometry_study.with(|g| {
                                                format!(
                                                    "{} consensus / multi-axis",
                                                    g.elements.len() - g.decoupled_elements_count
                                                )
                                            })
                                        },
                                        13.0,
                                        ON_NIGHT,
                                    )
                                    .tabular_nums(),
                                ),
                        )
                        .child(
                            row()
                                .gap(px(5.0))
                                .child(marker_icon(APRICOT, true))
                                .child(
                                    body(
                                        move || {
                                            desk.geometry_study.with(|g| {
                                                format!(
                                                    "{} decoupled ribbon (sign-flipped)",
                                                    g.decoupled_elements_count
                                                )
                                            })
                                        },
                                        13.0,
                                        ON_NIGHT,
                                    )
                                    .tabular_nums(),
                                ),
                        ),
                ),
        )
        .child(charts::error_geometry(desk))
        .child(
            row()
                .justify_between()
                .gap(px(10.0))
                .flex_wrap()
                .child(
                    dynamic(move || {
                        let kind = desk.geometry_study.with(|g| g.source_kind);
                        match kind {
                            GeometrySourceKind::BundledBenchmark165 => Some(
                                row()
                                    .gap(px(8.0))
                                    .flex_wrap()
                                    .child(
                                        press("Inspect Au consensus ribbon", move || {
                                            if let Some(i) = desk
                                                .geometry_study
                                                .with_untracked(|g| g.index_of_element("Au"))
                                            {
                                                desk.selected_element.set(i);
                                            }
                                        })
                                        .min_h(px(28.0))
                                        .px(px(9.0))
                                        .rounded(px(6.0))
                                        .bg(rgb(0x214a50))
                                        .hover(|s| s.bg(rgb(0x335b5e)))
                                        .child(strong("Inspect Au consensus", 13.0, AQUA)),
                                    )
                                    .child(
                                        press(
                                            "Inspect V decoupled ribbon & Born refusals",
                                            move || {
                                                if let Some(i) = desk
                                                    .geometry_study
                                                    .with_untracked(|g| g.index_of_element("V"))
                                                {
                                                    desk.selected_element.set(i);
                                                }
                                            },
                                        )
                                        .min_h(px(28.0))
                                        .px(px(9.0))
                                        .rounded(px(6.0))
                                        .bg(rgb(0x214a50))
                                        .hover(|s| s.bg(rgb(0x335b5e)))
                                        .child(strong("Inspect V decoupling", 13.0, APRICOT))
                                        .child(glyph(Glyph::Next, APRICOT, 14.0)),
                                    ),
                            ),
                            GeometrySourceKind::LabExample12 => Some(
                                row()
                                    .gap(px(8.0))
                                    .flex_wrap()
                                    .child(
                                        press("Inspect LiCl consensus ribbon", move || {
                                            if let Some(i) = desk
                                                .geometry_study
                                                .with_untracked(|g| g.index_of_element("LiCl"))
                                            {
                                                desk.selected_element.set(i);
                                            }
                                        })
                                        .min_h(px(28.0))
                                        .px(px(9.0))
                                        .rounded(px(6.0))
                                        .bg(rgb(0x214a50))
                                        .hover(|s| s.bg(rgb(0x335b5e)))
                                        .child(strong("LiCl consensus", 13.0, AQUA)),
                                    )
                                    .child(
                                        press("Inspect VCrTi Born refusal & decoupling", move || {
                                            if let Some(i) = desk
                                                .geometry_study
                                                .with_untracked(|g| g.index_of_element("VCrTi"))
                                            {
                                                desk.selected_element.set(i);
                                            }
                                        })
                                        .min_h(px(28.0))
                                        .px(px(9.0))
                                        .rounded(px(6.0))
                                        .bg(rgb(0x214a50))
                                        .hover(|s| s.bg(rgb(0x335b5e)))
                                        .child(strong("VCrTi Born refusal", 13.0, APRICOT))
                                        .child(glyph(Glyph::Next, APRICOT, 14.0)),
                                    ),
                            ),
                            GeometrySourceKind::CustomLabCsv => Some(
                                row().child(body(
                                    "Click any material or use ← / → to read its lab diagnosis.",
                                    13.0,
                                    FAINT,
                                )),
                            ),
                        }
                    }),
                )
                .child(
                    row().gap(px(4.0)).children(
                        [
                            CurvaturePrecision::Fp64SubtractFirst,
                            CurvaturePrecision::Fp32RoundFirst,
                        ]
                        .map(|p| {
                            switch(
                                p.label(),
                                move || precision() == p,
                                move || desk.configure_geometry(|s| s.precision = p),
                                true,
                            )
                        }),
                    ),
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
    row().gap(px(8.0)).child(strong(label, 14.0, INK)).child(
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
    let gauge = move || desk.geometry_study.with(|g| g.settings.gauge);
    let delta = move || desk.geometry_study.with(|g| g.settings.strain_delta);
    let offset = move || desk.geometry_study.with(|g| g.settings.energy_offset_ev);

    let di = move || {
        STRAIN_DELTAS
            .iter()
            .position(|&x| (x - delta()).abs() < 1e-9)
            .unwrap_or(0)
    };
    let oi = move || {
        GEOM_OFFSETS_EV
            .iter()
            .position(|&x| x == offset())
            .unwrap_or(0)
    };

    view()
        .gap(px(10.0))
        .child(
            row()
                .flex_wrap()
                .gap(px(6.0))
                .items_center()
                .child(strong("Residual coordinates", 14.0, INK).pr(px(4.0)))
                .children(GeometryGauge::ALL.map(|g| {
                    switch(
                        g.label(),
                        move || gauge() == g,
                        move || desk.configure_geometry(|s| s.gauge = g),
                        false,
                    )
                })),
        )
        .child(
            row()
                .flex_wrap()
                .gap(px(12.0))
                .justify_between()
                .py(px(2.0))
                .child(stepper(
                    "Finite strain δ",
                    move || strain_label(delta()),
                    72.0,
                    move || {
                        desk.configure_geometry(|s| {
                            s.strain_delta =
                                STRAIN_DELTAS[(di() + 1).min(STRAIN_DELTAS.len() - 1)]
                        })
                    },
                    move || {
                        desk.configure_geometry(|s| {
                            s.strain_delta = STRAIN_DELTAS[di().saturating_sub(1)]
                        })
                    },
                    move || di() + 1 == STRAIN_DELTAS.len(),
                    move || di() == 0,
                ))
                .child(stepper(
                    "Cell offset",
                    move || offset_label(offset()),
                    96.0,
                    move || {
                        desk.configure_geometry(|s| {
                            s.energy_offset_ev =
                                GEOM_OFFSETS_EV[(oi() + 1).min(GEOM_OFFSETS_EV.len() - 1)]
                        })
                    },
                    move || {
                        desk.configure_geometry(|s| {
                            s.energy_offset_ev = GEOM_OFFSETS_EV[oi().saturating_sub(1)]
                        })
                    },
                    move || oi() + 1 == GEOM_OFFSETS_EV.len(),
                    move || oi() == 0,
                ))
                .child(
                    body(
                        move || {
                            desk.geometry_study.with(|g| {
                                format!(
                                    "32-bit strain rounding ceiling: {:.2} GPa",
                                    g.max_t4_corruption_gpa
                                )
                            })
                        },
                        13.5,
                        MUTED,
                    )
                    .tabular_nums(),
                )
                .child(
                    press("Reset error geometry controls", move || desk.reset_geometry())
                        .min_h(px(36.0))
                        .px(px(7.0))
                        .rounded(px(7.0))
                        .hover(|s| s.bg(WASH))
                        .child(glyph(Glyph::Reset, TEAL, 15.0))
                        .child(strong("Reset", 14.0, TEAL)),
                ),
        )
}

fn selected_row(desk: Desk) -> ElementGeometryRow {
    desk.geometry_study.with(|g| {
        let idx = desk
            .selected_element
            .get()
            .min(g.elements.len().saturating_sub(1));
        g.elements[idx].clone()
    })
}

fn kv_line(
    label: impl IntoReactive<SharedString>,
    value: impl IntoReactive<SharedString>,
) -> View {
    row()
        .gap(px(8.0))
        .justify_between()
        .flex_wrap()
        .child(body(label, 13.5, MUTED))
        .child(strong(value, 13.5, INK).tabular_nums())
}

fn model_cell_row(cell: EvaluatedCell) -> View {
    let stable = cell.tier1_born_stable && cell.voigt_born_stable;
    let status_text = if stable {
        format!("MAE {:.1} GPa", cell.fp64_mae_gpa)
    } else {
        "BORN REFUSED".to_owned()
    };
    let model_title = if cell.raw.functional == "unspecified" {
        cell.raw.architecture.clone()
    } else {
        format!("{} ({})", cell.raw.architecture, cell.raw.functional)
    };
    let tensor_line = format!(
        "C=({:.0}, {:.0}, {:.0}) GPa  ·  min eig {:.1}",
        cell.eval_c11_gpa, cell.eval_c12_gpa, cell.eval_c44_gpa, cell.born_min_eigen_gpa
    )
    .replace('-', "−");

    row()
        .justify_between()
        .items_center()
        .gap(px(8.0))
        .px(px(9.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .bg(if stable { PAPER } else { PEACH })
        .child(
            view()
                .gap(px(1.0))
                .child(strong(model_title, 12.5, INK))
                .child(body(tensor_line, 11.5, MUTED).tabular_nums()),
        )
        .child(strong(status_text, 12.0, if stable { TEAL } else { RUST }).tabular_nums())
}

fn inspector(desk: Desk) -> View {
    surface()
        .p(px(21.0))
        .gap(px(12.0))
        .selectable(true)
        .child(
            view()
                .gap(px(3.0))
                .child(
                    row()
                        .justify_between()
                        .child(
                            strong(
                                move || {
                                    let r = selected_row(desk);
                                    format!("{} · {}", r.element, r.structure.to_uppercase())
                                },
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
                                    symbol("Previous cubic phase", Glyph::Back, move || {
                                        desk.step_element(-1)
                                    })
                                    .border_1()
                                    .border_color(BORDER),
                                )
                                .child(
                                    symbol("Next cubic phase", Glyph::Forward, move || {
                                        desk.step_element(1)
                                    })
                                    .border_1()
                                    .border_color(BORDER),
                                ),
                        ),
                )
                .child(strong(
                    move || {
                        let r = selected_row(desk);
                        format!(
                            "{}  ·  {}/{} Born-stable",
                            r.diagnosis.regime_badge,
                            r.born_stable_models,
                            r.total_models_in_cohort
                        )
                    },
                    13.5,
                    TEAL,
                )),
        )
        .child(
            dynamic(move || {
                let r = selected_row(desk);
                let has_refusal = r.born_refused_models > 0;
                Some(
                    view()
                        .bg(if has_refusal { PEACH } else { WASH })
                        .rounded(px(11.0))
                        .p(px(12.0))
                        .gap(px(5.0))
                        .child(caption(
                            "LAB DIAGNOSIS & RECOMMENDED ACTION",
                            if has_refusal { RUST } else { TEAL },
                        ))
                        .child(strong(
                            format!("Dominant mode: {}", r.diagnosis.dominant_mode),
                            13.0,
                            INK,
                        ))
                        .child(body(
                            r.diagnosis.stability_note,
                            12.5,
                            if has_refusal { RUST } else { INK },
                        ))
                        .child(body(r.diagnosis.lab_action, 12.5, MUTED).line_height(px(17.5))),
                )
            }),
        )
        .child(line())
        .child(
            view()
                .gap(px(6.0))
                .child(caption("REFERENCE STIFFNESS   /   GPa", MUTED))
                .child(kv_line(
                    "Voigt (C₁₁, C₁₂, C₄₄)",
                    move || {
                        let r = selected_row(desk);
                        format!(
                            "{:.1},  {:.1},  {:.1}",
                            r.ref_c11_gpa, r.ref_c12_gpa, r.ref_c44_gpa
                        )
                    },
                ))
                .child(kv_line(
                    "Born eigen (K, C′, C₄₄)",
                    move || {
                        let r = selected_row(desk);
                        format!(
                            "{:.1},  {:.1},  {:.1}",
                            r.ref_k_gpa, r.ref_cprime_gpa, r.ref_c44_gpa
                        )
                    },
                )),
        )
        .child(line())
        .child(
            view()
                .gap(px(6.0))
                .child(caption("SPECTRAL RIBBON & CONSENSUS METRICS", MUTED))
                .child(kv_line(
                    "Rank-1 ribbon share  λ₁/Tr(M)",
                    move || fmt_num(selected_row(desk).rank1_share, 3),
                ))
                .child(kv_line(
                    "Effective dimensions  PR ∈ [1, 3]",
                    move || fmt_num(selected_row(desk).participation_ratio, 3),
                ))
                .child(kv_line(
                    "Mean signed pairwise cosine",
                    move || fmt_signed(selected_row(desk).mean_pairwise_cosine, 3),
                ))
                .child(kv_line(
                    "(r²SCAN − PBE) ΔC₄₄ / C₄₄",
                    move || match selected_row(desk).r2scan_minus_pbe_c44_rel {
                        Some(d) => format!("{}%", fmt_signed(d * 100.0, 1)),
                        None => "—".into(),
                    },
                ))
                .child(kv_line(
                    "32-bit strain rounding noise",
                    move || format!("{:.2} GPa", selected_row(desk).max_t4_corruption_gpa),
                )),
        )
        .child(line())
        .child(
            dynamic(move || {
                let r = selected_row(desk);
                Some(
                    view()
                        .gap(px(6.0))
                        .child(caption(
                            format!("CHECKPOINT PREDICTIONS ({} MODELS)", r.cells.len()),
                            MUTED,
                        ))
                        .children(r.cells.into_iter().map(model_cell_row)),
                )
            }),
        )
}

pub fn page(desk: Desk, narrow: bool) -> View {
    let cloud_busy = desk.cloud_busy.get();
    let left_col = view()
        .gap(px(13.0))
        .child(decoupling_card(desk))
        .child(controls(desk));

    view()
        .gap(px(18.0))
        .child(
            view()
                .gap(px(14.0))
                .when(!narrow, |v| v.flex_row().items_center().justify_between())
                .child(
                    title(
                        move || {
                            desk.geometry_study.with(|g| match g.source_kind {
                                GeometrySourceKind::BundledBenchmark165 => {
                                    "Elastic error geometry"
                                }
                                GeometrySourceKind::LabExample12 => {
                                    "Lab fine-tuning example (3 phases × 4 MLIPs)"
                                }
                                GeometrySourceKind::CustomLabCsv => {
                                    "Your lab's elastic error geometry"
                                }
                            })
                        },
                        move || {
                            desk.geometry_study.with(|g| match g.source_kind {
                                GeometrySourceKind::BundledBenchmark165 => {
                                    "Ribbon confinement versus sign consensus across 15 cubic metals and 11 foundation MLIPs."
                                        .to_owned()
                                }
                                GeometrySourceKind::LabExample12 => {
                                    "Compare consensus bias (LiCl), Born refusal & sign decoupling (VCrTi), and multi-axis error (CuAu)."
                                        .to_owned()
                                }
                                GeometrySourceKind::CustomLabCsv => format!(
                                    "Evaluating {} imported predictions across {} cubic phases (Save study embeds your CSV).",
                                    g.total_cells,
                                    g.elements.len()
                                ),
                            })
                        },
                    )
                    .when(!narrow, |v| v.flex_1()),
                )
                .child(factorial_header_readout(desk)),
        )
        .child(lab_workflow_guide(desk, narrow))
        .child(
            view()
                .gap(px(21.0))
                .when(!narrow, |v| v.flex_row().items_start())
                .child(left_col.when(!narrow, |v| v.flex_1().min_w(px(0.0))))
                .child(inspector(desk).when(!narrow, |v| {
                    v.w(move || px((window().width.0 * 0.345).clamp(360.0, 455.0)))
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
                    move || {
                        desk.geometry_study.with(|g| match g.source_kind {
                            GeometrySourceKind::BundledBenchmark165 => {
                                "15 cubic metals × 11 foundation MLIPs (165 cells)   ·   BornConeFiniteStrain.lean   ·   CC BY 4.0"
                                    .to_owned()
                            }
                            GeometrySourceKind::LabExample12 => {
                                "Partner-lab fine-tuning example (12 cells)   ·   Replace with your own CSV via 'Open CSV, study or run'"
                                    .to_owned()
                            }
                            GeometrySourceKind::CustomLabCsv => format!(
                                "Custom lab CSV ({} cells, SHA-256 {}…)   ·   Saved studies verify offline",
                                g.total_cells,
                                &g.input_sha256[..12]
                            ),
                        })
                    },
                    13.0,
                    MUTED,
                ))
                .child(
                    row()
                        .gap(px(12.0))
                        .flex_wrap()
                        .child(
                            when(
                                move || desk.geometry_study.with(|g| g.is_bundled_165()),
                                move || {
                                    link("Try lab fine-tuning example", move || {
                                        desk.load_geometry_preset(true)
                                    })
                                },
                            )
                            .otherwise(move || {
                                link("15-metal benchmark (165 cells)", move || {
                                    desk.load_geometry_preset(false)
                                })
                            }),
                        )
                        .child(action(
                            "Verify geometry",
                            false,
                            Some(Glyph::Check),
                            move || desk.verify_geometry(),
                        ))
                        .child(
                            press(
                                move || {
                                    desk.geometry_study.with(|g| {
                                        format!("Dispatch {}-cell GPU audit", g.total_cells)
                                    })
                                },
                                move || desk.dispatch_active_geometry_gpu(),
                            )
                            .bg(TEAL)
                            .rounded(px(9.0))
                            .border_1()
                            .border_color(TEAL)
                            .min_h(px(40.0))
                            .px(px(15.0))
                            .py(px(8.0))
                            .hover(|s| s.bg(rgb(0x05584d)))
                            .when(cloud_busy, |v| v.opacity(0.55))
                            .child(glyph(Glyph::Play, PANEL, 17.0))
                            .child(strong(
                                move || {
                                    desk.geometry_study.with(|g| {
                                        format!("Dispatch {}-cell GPU audit", g.total_cells)
                                    })
                                },
                                14.0,
                                PANEL,
                            )),
                        ),
                ),
        )
}
