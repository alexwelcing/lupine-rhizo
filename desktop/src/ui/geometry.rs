#![forbid(unsafe_code)]
//! Partner-Lab-First Elastic Error Geometry Workbench — `GOHOME` Monograph & Mullion Edition.
//!
//! Empowers molecular simulation & atomistic ML laboratories to:
//! 1. Bring their own multi-model cubic (`8`–`17` columns) or general `6×6`
//!    Kelvin anisotropic (`hcp`, `tetragonal`, `orthorhombic`, `trigonal`,
//!    `monoclinic`, `triclinic`) elasticity CSV, or explore the 165-cell 15-metal
//!    benchmark across 4 paired first-principles / experimental anchors,
//! 2. Separate Mouhat–Coudert / Born mechanical instability (`min_m λ_m(K) ≤ 0`)
//!    and 32-bit finite-strain rounding noise (`4ε / V₀δ²`) from true model/functional error,
//! 3. Attribute residuals across the Erik-Nitsche 4-Tier Paired-DFT epistemic strata,
//! 4. Save offline-verifiable `.lupine.json` reports or dispatch datasets to `.rn.f64`
//!    Cloud CUDA PTX GPUs with bit-exact client verification.

#[path = "disc_matrix.rs"]
mod disc_matrix;

use super::*;
use crate::geometry::{
    CurvaturePrecision, ElementGeometryRow, EvaluatedCell, GEOM_OFFSETS_EV, GeometryCohort,
    GeometryGauge, GeometryReferenceAnchor, GeometrySourceKind, STRAIN_DELTAS,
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

fn decoupling_card(desk: Desk) -> View {
    let cohort = move || desk.geometry_study.with(|g| g.settings.cohort);
    let precision = move || desk.geometry_study.with(|g| g.settings.precision);
    let anchor = move || desk.geometry_study.with(|g| g.settings.reference_anchor);

    obsidian_surface()
        .pt(px(17.0))
        .pb(px(15.0))
        .px(px(19.0))
        .gap(px(11.0))
        .child(dynamic(move || {
            let is_165 = desk.geometry_study.with(|g| g.is_bundled_165());
            if !is_165 {
                return None;
            }
            Some(
                row()
                    .justify_between()
                    .gap(px(8.0))
                    .flex_wrap()
                    .child(caption(
                        "HELD AGAINST",
                        AQUA,
                    ))
                    .child(
                        row()
                            .gap(px(4.0))
                            .flex_wrap()
                            .children(GeometryReferenceAnchor::ALL.map(move |a| {
                                switch(
                                    a.label(),
                                    move || anchor() == a,
                                    move || desk.configure_geometry(|s| s.reference_anchor = a),
                                    true,
                                )
                            })),
                    ),
            )
        }))
        .child(dynamic(move || {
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
                                        "{}/{} Born-stable · median PR {:.2}",
                                        g.born_stable_cells, g.active_cohort_cells, g.median_pr
                                    )
                                })
                            },
                            13.0,
                            ON_NIGHT,
                        )
                        .font_family("monospace")
                        .tabular_nums(),
                    ),
            )
        }))
        .child(
            row()
                .justify_between()
                .gap(px(12.0))
                .flex_wrap()
                .child(strong(
                    "Sign agreement across models (mean pairwise cosine)",
                    13.0,
                    FAINT,
                ))
                .child(
                    row()
                        .gap(px(14.0))
                        .flex_wrap()
                        .child(
                            row().gap(px(5.0)).child(marker_icon(AQUA, false)).child(
                                body(
                                    move || {
                                        desk.geometry_study.with(|g| {
                                            format!(
                                                "{} consensus / multi-axis",
                                                g.elements.len() - g.decoupled_elements_count
                                            )
                                        })
                                    },
                                    12.5,
                                    ON_NIGHT,
                                )
                                .tabular_nums(),
                            ),
                        )
                        .child(
                            row().gap(px(5.0)).child(marker_icon(APRICOT, true)).child(
                                body(
                                    move || {
                                        desk.geometry_study.with(|g| {
                                            format!(
                                                "{} decoupled ribbon (sign-flipped)",
                                                g.decoupled_elements_count
                                            )
                                        })
                                    },
                                    12.5,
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
                .child(dynamic(move || {
                    let (kind, has_cr, is_aniso) = desk.geometry_study.with(|g| {
                        (
                            g.source_kind,
                            g.index_of_element("Cr").is_some(),
                            g.has_anisotropic_kelvin(),
                        )
                    });
                    let dark_jump = |label_a11y: &'static str,
                                     txt: &'static str,
                                     col: Rgba,
                                     with_arrow: bool,
                                     f: Box<dyn Fn()>| {
                        press(label_a11y, f)
                            .min_h(px(28.0))
                            .px(px(9.0))
                            .rounded(px(1.0))
                            .border_1()
                            .border_color(NIGHT_MULLION)
                            .bg(NIGHT_KEY)
                            .hover(|s| s.bg(NIGHT_KEY_HOVER))
                            .child(strong(txt, 12.2, col))
                            .child(with_arrow.then(|| glyph(Glyph::Next, col, 13.0)))
                    };
                    match kind {
                        GeometrySourceKind::BundledBenchmark165 => Some(
                            row()
                                .gap(px(6.0))
                                .flex_wrap()
                                .child(dark_jump(
                                    "Inspect Au consensus ribbon",
                                    "Inspect Au consensus",
                                    AQUA,
                                    false,
                                    Box::new(move || {
                                        if let Some(i) = desk
                                            .geometry_study
                                            .with_untracked(|g| g.index_of_element("Au"))
                                        {
                                            desk.selected_element.set(i);
                                        }
                                    }),
                                ))
                                .child(dark_jump(
                                    "Inspect V decoupled ribbon & Born refusals",
                                    "Inspect V decoupling",
                                    APRICOT,
                                    true,
                                    Box::new(move || {
                                        if let Some(i) = desk
                                            .geometry_study
                                            .with_untracked(|g| g.index_of_element("V"))
                                        {
                                            desk.selected_element.set(i);
                                        }
                                    }),
                                ))
                                .child(has_cr.then(|| {
                                    dark_jump(
                                        "Inspect Cr AFM-B2 spin jump",
                                        "Cr AFM-B2 spin",
                                        LIME,
                                        false,
                                        Box::new(move || {
                                            if let Some(i) = desk
                                                .geometry_study
                                                .with_untracked(|g| g.index_of_element("Cr"))
                                            {
                                                desk.selected_element.set(i);
                                            }
                                        }),
                                    )
                                })),
                        ),
                        GeometrySourceKind::LabExample12 => Some(
                            row()
                                .gap(px(6.0))
                                .flex_wrap()
                                .child(dark_jump(
                                    "Inspect LiCl consensus ribbon",
                                    "LiCl consensus",
                                    AQUA,
                                    false,
                                    Box::new(move || {
                                        if let Some(i) = desk
                                            .geometry_study
                                            .with_untracked(|g| g.index_of_element("LiCl"))
                                        {
                                            desk.selected_element.set(i);
                                        }
                                    }),
                                ))
                                .child(dark_jump(
                                    "Inspect VCrTi Born refusal & decoupling",
                                    "VCrTi Born refusal",
                                    APRICOT,
                                    true,
                                    Box::new(move || {
                                        if let Some(i) = desk
                                            .geometry_study
                                            .with_untracked(|g| g.index_of_element("VCrTi"))
                                        {
                                            desk.selected_element.set(i);
                                        }
                                    }),
                                )),
                        ),
                        GeometrySourceKind::CustomLabCsv => Some(
                            row().min_w(px(0.0)).child(
                                body(
                                    if is_aniso {
                                        "6×6 Kelvin anisotropic mode active · click any crystal or use ← / → to inspect its 6 Kelvin eigenvalues."
                                    } else {
                                        "Click any material or use ← / → to read its lab diagnosis."
                                    },
                                    12.5,
                                    FAINT,
                                )
                                .min_w(px(0.0)),
                            ),
                        ),
                    }
                }))
                .child(
                    row().gap(px(4.0)).flex_wrap().children(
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
    row()
        .gap(px(8.0))
        .flex_wrap()
        .child(strong(label, 13.2, INK))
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
                    strong(value, 13.0, INK)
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

    surface()
        .p(px(14.0))
        .gap(px(10.0))
        .child(
            row()
                .flex_wrap()
                .gap(px(6.0))
                .items_center()
                .child(strong("Residual coordinates", 13.2, INK).pr(px(4.0)))
                .children(GeometryGauge::ALL.map(|g| {
                    switch(
                        g.label(),
                        move || gauge() == g,
                        move || desk.configure_geometry(|s| s.gauge = g),
                        false,
                    )
                })),
        )
        .child(line())
        .child(
            row()
                .flex_wrap()
                .gap(px(12.0))
                .justify_between()
                .child(stepper(
                    "Finite strain δ",
                    move || strain_label(delta()),
                    72.0,
                    move || {
                        desk.configure_geometry(|s| {
                            s.strain_delta = STRAIN_DELTAS[(di() + 1).min(STRAIN_DELTAS.len() - 1)]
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
                        13.0,
                        MUTED,
                    )
                    .tabular_nums()
                    .min_w(px(0.0)),
                )
                .child(
                    press("Reset error geometry controls", move || {
                        desk.reset_geometry()
                    })
                    .min_h(px(34.0))
                    .px(px(10.0))
                    .rounded(px(1.5))
                    .border_1()
                    .border_color(BORDER)
                    .bg(PANEL)
                    .hover(|s| s.bg(WASH))
                    .child(glyph(Glyph::Reset, TEAL, 14.5))
                    .child(strong("Reset", 13.0, TEAL)),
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

fn kv_line(label: impl IntoReactive<SharedString>, value: impl IntoReactive<SharedString>) -> View {
    row()
        .gap(px(8.0))
        .justify_between()
        .flex_wrap()
        .min_w(px(0.0))
        .child(body(label, 13.0, MUTED).min_w(px(0.0)))
        .child(strong(value, 13.0, INK).tabular_nums().min_w(px(0.0)))
}

fn kelvin_spectrum_stage(eigs: [f64; 6], structure: &str, active_components: usize) -> View {
    let min_eig = eigs[5];
    let stable = min_eig > 0.0;
    let max_abs = eigs.iter().map(|v| v.abs()).fold(1.0_f64, f64::max);

    obsidian_surface()
        .p(px(14.0))
        .gap(px(8.0))
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(6.0))
                .child(caption(
                    format!(
                        "PLATE 02 · 6×6 KELVIN SPECTRUM · {}",
                        structure.to_uppercase()
                    ),
                    if stable { AQUA } else { APRICOT },
                ))
                .child(
                    body(
                        format!("{active_components} Voigt components"),
                        11.8,
                        FAINT,
                    )
                    .tabular_nums(),
                ),
        )
        .child(
            body(
                "K_ij = w_i w_j C_ij  with  w = [1, 1, 1, √2, √2, √2]  ·  Mouhat–Coudert Born stability: min_m λ_m(K) > 0",
                11.4,
                FAINT,
            )
            .min_w(px(0.0)),
        )
        .children(eigs.into_iter().enumerate().map(|(idx, val)| {
            let frac = ((val.abs() / max_abs) as f32).clamp(0.04, 1.0);
            let pos = val > 0.0;
            row()
                .gap(px(8.0))
                .min_w(px(0.0))
                .child(
                    strong(format!("λ_{}", idx + 1), 11.8, FAINT)
                        .w(px(26.0))
                        .font_family("monospace")
                        .tabular_nums(),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(60.0))
                        .h(px(9.0))
                        .rounded(px(0.0))
                        .border_1()
                        .border_color(NIGHT_MULLION)
                        .bg(NIGHT_RAISED)
                        .overflow_hidden()
                        .child(
                            view()
                                .h_full()
                                .w(relative(frac))
                                .bg(if pos { AQUA } else { APRICOT }),
                        ),
                )
                .child(
                    strong(
                        format!("{} GPa", fmt_num(val, 1)),
                        11.8,
                        if pos { ON_NIGHT } else { APRICOT },
                    )
                    .w(px(82.0))
                    .text_right()
                    .font_family("monospace")
                    .tabular_nums(),
                )
        }))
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
    let tensor_line = if cell.kelvin_eigenvalues_gpa.is_some() {
        format!(
            "C=({:.0}, {:.0}, {:.0}) · min λ {:.1} GPa",
            cell.eval_c11_gpa, cell.eval_c12_gpa, cell.eval_c44_gpa, cell.born_min_eigen_gpa
        )
        .replace('-', "−")
    } else {
        format!(
            "C=({:.0}, {:.0}, {:.0}) GPa · min eig {:.1}",
            cell.eval_c11_gpa, cell.eval_c12_gpa, cell.eval_c44_gpa, cell.born_min_eigen_gpa
        )
        .replace('-', "−")
    };

    row()
        .w_full()
        .min_w(px(0.0))
        .justify_between()
        .items_center()
        .flex_wrap()
        .gap(px(6.0))
        .px(px(9.0))
        .py(px(6.0))
        .rounded(px(0.0))
        .border_1()
        .border_color(if stable { LINE } else { RUST })
        .when(!stable, |v| v.border_l(px(2.5)).border_l_color(RUST))
        .bg(if stable { PAPER } else { PEACH })
        .child(
            view()
                .flex_1()
                .min_w(px(165.0))
                .gap(px(1.0))
                .child(strong(model_title, 12.2, INK))
                .child(body(tensor_line, 11.2, MUTED).tabular_nums()),
        )
        .child(
            strong(status_text, 11.6, if stable { TEAL } else { RUST })
                .font_family("monospace")
                .tabular_nums(),
        )
}

fn inspector(desk: Desk) -> View {
    surface()
        .p(px(19.0))
        .gap(px(11.0))
        .selectable(true)
        .child(
            view()
                .gap(px(3.0))
                .min_w(px(0.0))
                .child(caption("BAY A · CRYSTAL PHASE & BORN INSPECTOR", TEAL))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(
                            strong(
                                move || {
                                    let r = selected_row(desk);
                                    format!("{} · {}", r.element, r.structure.to_uppercase())
                                },
                                22.0,
                                INK,
                            )
                            .letter_spacing(px(-0.45))
                            .role(AccessibilityRole::Header),
                        )
                        .child(
                            row()
                                .gap(px(4.0))
                                .child(
                                    symbol("Previous crystal phase", Glyph::Back, move || {
                                        desk.step_element(-1)
                                    })
                                    .border_1()
                                    .border_color(BORDER),
                                )
                                .child(
                                    symbol("Next crystal phase", Glyph::Forward, move || {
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
                    13.0,
                    TEAL,
                )),
        )
        .child(dynamic(move || {
            let r = selected_row(desk);
            if let Some(eigs) = r.kelvin_ref_eigenvalues_gpa {
                Some(
                    kelvin_spectrum_stage(eigs, &r.structure, r.active_component_count)
                        .into_element(),
                )
            } else {
                Some(molecule::geometry_shear_stage(desk, desk.molecule_ui).into_element())
            }
        }))
        .child(dynamic(move || {
            let r = selected_row(desk);
            let has_refusal = r.born_refused_models > 0;
            let border = if has_refusal { RUST } else { TEAL };
            Some(
                view()
                    .w_full()
                    .min_w(px(0.0))
                    .bg(if has_refusal { PEACH } else { WASH })
                    .rounded(px(0.0))
                    .border_1()
                    .border_color(border)
                    .border_l(px(3.0))
                    .border_l_color(border)
                    .p(px(11.0))
                    .gap(px(4.5))
                    .child(caption(
                        "LAB DIAGNOSIS & RECOMMENDED ACTION",
                        if has_refusal { RUST } else { TEAL },
                    ))
                    .child(
                        strong(
                            format!("Dominant mode: {}", r.diagnosis.dominant_mode),
                            12.8,
                            INK,
                        )
                        .min_w(px(0.0)),
                    )
                    .child(
                        body(
                            r.diagnosis.stability_note,
                            12.2,
                            if has_refusal { RUST } else { INK },
                        )
                        .min_w(px(0.0)),
                    )
                    .child(
                        body(r.diagnosis.lab_action, 12.2, MUTED)
                            .line_height(px(17.2))
                            .min_w(px(0.0)),
                    ),
            )
        }))
        .child(line())
        .child(
            view()
                .gap(px(5.0))
                .min_w(px(0.0))
                .child(caption("REFERENCE STIFFNESS · GPa", MUTED))
                .child(kv_line(
                    "Primary Voigt (C₁₁, C₁₂, C₄₄)",
                    move || {
                        let r = selected_row(desk);
                        format!(
                            "{:.1},  {:.1},  {:.1}",
                            r.ref_c11_gpa, r.ref_c12_gpa, r.ref_c44_gpa
                        )
                    },
                ))
                .child(kv_line(
                    move || {
                        if selected_row(desk).kelvin_ref_eigenvalues_gpa.is_some() {
                            "Kelvin min / max λ (GPa)".to_owned()
                        } else {
                            "Born eigen (K, C′, C₄₄)".to_owned()
                        }
                    },
                    move || {
                        let r = selected_row(desk);
                        if let Some(ke) = r.kelvin_ref_eigenvalues_gpa {
                            format!("{:.1}  ..  {:.1}", ke[5], ke[0])
                        } else {
                            format!(
                                "{:.1},  {:.1},  {:.1}",
                                r.ref_k_gpa, r.ref_cprime_gpa, r.ref_c44_gpa
                            )
                        }
                    },
                )),
        )
        .child(line())
        .child(
            view()
                .gap(px(5.0))
                .min_w(px(0.0))
                .child(caption("SPECTRAL RIBBON & CONSENSUS METRICS", MUTED))
                .child(kv_line("Rank-1 ribbon share  λ₁/Tr(M)", move || {
                    fmt_num(selected_row(desk).rank1_share, 3)
                }))
                .child(kv_line(
                    move || {
                        format!(
                            "Effective dimensions  PR ∈ [1, {}]",
                            selected_row(desk).active_component_count
                        )
                    },
                    move || fmt_num(selected_row(desk).participation_ratio, 3),
                ))
                .child(kv_line("Mean signed pairwise cosine", move || {
                    fmt_signed(selected_row(desk).mean_pairwise_cosine, 3)
                }))
                .child(kv_line(
                    "(r²SCAN − PBE) ΔC₄₄ / C₄₄",
                    move || match selected_row(desk).r2scan_minus_pbe_c44_rel {
                        Some(d) => format!("{}%", fmt_signed(d * 100.0, 1)),
                        None => "—".into(),
                    },
                ))
                .child(kv_line("32-bit strain rounding noise", move || {
                    format!("{:.2} GPa", selected_row(desk).max_t4_corruption_gpa)
                })),
        )
        .child(line())
        .child(dynamic(move || {
            let r = selected_row(desk);
            Some(
                view()
                    .gap(px(6.0))
                    .min_w(px(0.0))
                    .child(caption(
                        format!("CHECKPOINT PREDICTIONS ({} MODELS)", r.cells.len()),
                        MUTED,
                    ))
                    .children(r.cells.into_iter().map(model_cell_row)),
            )
        }))
}

/// Your own CSV, and the earlier benchmark the app still carries: opened on request.
fn own_data(desk: Desk, stacked: bool, open: Signal<bool>) -> View {
    let bundled = move || desk.geometry_study.with(|g| g.is_bundled_165());
    view()
        .gap(px(14.0))
        .min_w(px(0.0))
        .child(
            surface()
                .p(px(13.0))
                .gap(px(9.0))
                .child(
                    row()
                        .flex_wrap()
                        .gap(px(9.0))
                        .child(
                            strong("Your own crystals and models", 14.0, INK).pr(px(6.0)),
                        )
                        .child(action(
                            if cfg!(target_arch = "wasm32") {
                                "Copy cubic CSV template"
                            } else {
                                "Save cubic CSV template"
                            },
                            false,
                            Some(Glyph::Save),
                            move || desk.save_geometry_template(),
                        ))
                        .child(action(
                            if cfg!(target_arch = "wasm32") {
                                "Download 6×6 CSV template"
                            } else {
                                "Save 6×6 CSV template"
                            },
                            false,
                            Some(Glyph::Save),
                            move || desk.save_kelvin_template(),
                        ))
                        .child(link("Open a made-up cubic example", move || {
                            desk.load_geometry_preset(true);
                        }))
                        .child(link("Open a made-up 6×6 example", move || {
                            desk.load_kelvin_6x6_example();
                        }))
                        .child(when(bundled, move || {
                            press("Show or hide the earlier 165-cell benchmark", move || {
                                open.set(!open.get_untracked())
                            })
                            .min_h(px(32.0))
                            .px(px(6.0))
                            .hover(|s| s.bg(WASH))
                            .child(strong(
                                move || {
                                    if open.get() {
                                        "Hide the earlier 165-cell benchmark"
                                    } else {
                                        "Show the earlier 165-cell benchmark"
                                    }
                                },
                                13.5,
                                TEAL,
                            ))
                        })),
                )
                .child(
                    body(
                        "Fill in a template and drop the file anywhere on the window. The template rows are placeholders, not measurements.",
                        12.4,
                        MUTED,
                    )
                    .min_w(px(0.0)),
                ),
        )
        .child(dynamic(move || {
            (!bundled() || open.get()).then(|| study(desk, stacked).into_element())
        }))
}

/// The analysis of a loaded CSV, or of the earlier benchmark.
fn study(desk: Desk, stacked: bool) -> View {
    let cloud_busy = desk.cloud_busy.get();
    view()
        .gap(px(14.0))
        .min_w(px(0.0))
        .child(
            view()
                .gap(px(14.0))
                .min_w(px(0.0))
                .when(!stacked, |v| v.flex_row().items_start())
                .child(
                    view()
                        .gap(px(13.0))
                        .min_w(px(0.0))
                        .when(!stacked, |v| v.flex_1())
                        .child(decoupling_card(desk))
                        .child(controls(desk)),
                )
                .child(inspector(desk).when(!stacked, |v| v.w(px(372.0)).flex_none())),
        )
        .child(
            row()
                .gap(px(10.0))
                .flex_wrap()
                .min_w(px(0.0))
                .child(
                    body(
                        move || {
                            desk.geometry_study.with(|g| match g.source_kind {
                                GeometrySourceKind::BundledBenchmark165 => {
                                    "15 metals × 11 models, energies in 32-bit, fitted over larger strains · CC BY 4.0"
                                        .to_owned()
                                }
                                GeometrySourceKind::LabExample12 => {
                                    "Made-up example, 12 cells. Drop your own CSV on the window to replace it."
                                        .to_owned()
                                }
                                GeometrySourceKind::CustomLabCsv => format!(
                                    "Your CSV, {} cells, SHA-256 {}…",
                                    g.total_cells,
                                    &g.input_sha256[..12]
                                ),
                            })
                        },
                        12.8,
                        MUTED,
                    )
                    .min_w(px(0.0)),
                )
                .child(when(
                    move || !desk.geometry_study.with(|g| g.is_bundled_165()),
                    move || {
                        link("Back to the matrix", move || {
                            desk.load_geometry_preset(false)
                        })
                    },
                ))
                .child(action(
                    "Verify geometry",
                    false,
                    Some(Glyph::Check),
                    move || desk.verify_geometry(),
                ))
                .child(
                    press("Dispatch GPU audit", move || {
                        desk.dispatch_active_geometry_gpu()
                    })
                    .bg(TEAL)
                    .rounded(px(1.5))
                    .min_h(px(36.0))
                    .px(px(13.0))
                    .hover(|s| s.bg(COBALT_HOVER))
                    .when(cloud_busy, |v| v.opacity(0.55))
                    .child(glyph(Glyph::Play, PANEL, 15.5))
                    .child(strong(
                        move || {
                            desk.geometry_study
                                .with(|g| format!("Dispatch {}-cell GPU audit", g.total_cells))
                        },
                        13.2,
                        PANEL,
                    )),
                ),
        )
}

pub fn page(desk: Desk, narrow: bool) -> View {
    let stacked = narrow || window().width.0 < 1220.0;
    let open = signal(false);
    view()
        .gap(px(14.0))
        .min_w(px(0.0))
        .child(dynamic(move || {
            desk.geometry_study
                .with(|g| g.is_bundled_165())
                .then(|| disc_matrix::view_of(desk, stacked).into_element())
        }))
        .child(own_data(desk, stacked, open))
}
