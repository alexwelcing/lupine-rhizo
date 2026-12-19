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

use super::*;
use crate::geometry::{
    CurvaturePrecision, ElementGeometryRow, EvaluatedCell, FourTierDftDecomposition,
    GEOM_OFFSETS_EV, GeometryCohort, GeometryGauge, GeometryReferenceAnchor, GeometrySourceKind,
    STRAIN_DELTAS,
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
        .min_w(px(220.0))
        .bg(PAPER)
        .rounded(px(0.0))
        .border_1()
        .border_color(BORDER)
        .border_t(px(2.5))
        .border_t_color(TEAL)
        .p(px(13.0))
        .gap(px(4.0))
        .child(caption(format!("STEP {num}"), TEAL))
        .child(strong(heading, 13.5, INK))
        .child(
            body(detail, 12.6, MUTED)
                .line_height(px(18.0))
                .min_w(px(0.0)),
        )
}

fn lab_workflow_guide(desk: Desk, narrow: bool) -> AnyElement {
    dynamic(move || {
        if !desk.geometry_guide_open.get() {
            return None;
        }
        let template_label = if cfg!(target_arch = "wasm32") {
            "Copy cubic CSV template"
        } else {
            "Save cubic CSV template"
        };
        let kelvin_label = if cfg!(target_arch = "wasm32") {
            "Download 6×6 Kelvin CSV template"
        } else {
            "Save 6×6 Kelvin CSV template"
        };
        Some(
            surface()
                .p(px(17.0))
                .gap(px(12.0))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(10.0))
                        .child(
                            view()
                                .gap(px(2.0))
                                .flex_1()
                                .min_w(px(240.0))
                                .child(caption(
                                    "PARTNER LAB WORKFLOW · CUBIC & 6×6 KELVIN ANISOTROPIC",
                                    TEAL,
                                ))
                                .child(body(
                                    "Diagnose why candidate MLIPs disagree across cubic and non-cubic crystals before committing MD or active-learning compute.",
                                    13.2,
                                    MUTED,
                                )),
                        )
                        .child(
                            row()
                                .gap(px(8.0))
                                .flex_wrap()
                                .child(action(
                                    template_label,
                                    false,
                                    Some(Glyph::Save),
                                    move || desk.save_geometry_template(),
                                ))
                                .child(action(
                                    kelvin_label,
                                    false,
                                    Some(Glyph::Save),
                                    move || desk.save_kelvin_template(),
                                ))
                                .child(symbol("Hide workflow guide", Glyph::Close, move || {
                                    desk.geometry_guide_open.set(false)
                                })),
                        ),
                )
                .child(
                    view()
                        .gap(px(12.0))
                        .min_w(px(0.0))
                        .when(!narrow, |v| v.flex_row().items_stretch())
                        .child(guide_step(
                            "01",
                            "Load cubic or 6×6 Kelvin stiffness CSVs",
                            "Import cubic (C₁₁, C₁₂, C₄₄) or non-cubic (hcp, tetragonal, orthorhombic, monoclinic, triclinic C₁₁..C₆₆) stiffnesses in GPa — or load the bundled Ti / ZrO₂ / LiFePO₄ 6×6 example below.",
                        ))
                        .child(guide_step(
                            "02",
                            "Screen Mouhat–Coudert Born stability & T4 noise",
                            "Refused checkpoints (min λ_m(K₆ₓ₆) ≤ 0) risk lattice collapse in MD. Toggle '32-bit round-first' and adjust Strain δ to check float32 second-difference corruption.",
                        ))
                        .child(guide_step(
                            "03",
                            "Switch 4-Tier Paired-DFT baselines & ribbons",
                            "On the 15-metal benchmark, switch live between 300 K ultrasonic experiment, 0 K GPAW PAW-PBE, 0 K GPAW PAW-r²SCAN, and 0 K Elk FP-LAPW all-electron anchors.",
                        )),
                ),
        )
    })
}

fn factorial_header_readout(desk: Desk) -> View {
    surface()
        .px(px(14.0))
        .py(px(10.0))
        .gap(px(3.0))
        .child(caption(
            "FACTORIAL CLUSTERING · FUNCTIONAL VS ARCHITECTURE",
            MUTED,
        ))
        .child(dynamic(move || {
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
                                22.0,
                                TEAL,
                            )
                            .line_height(px(28.0))
                            .tabular_nums(),
                        )
                        .child(body("vs", 14.0, MUTED))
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
                                22.0,
                                RUST,
                            )
                            .line_height(px(28.0))
                            .tabular_nums(),
                        ),
                )
            } else {
                Some(
                    row()
                        .gap(px(8.0))
                        .child(strong("Single-functional cohort", 17.0, INK)),
                )
            }
        }))
        .child(
            row()
                .gap(px(10.0))
                .flex_wrap()
                .child(
                    body(
                        move || desk.geometry_study.with(|g| g.factorial.label.clone()),
                        12.2,
                        MUTED,
                    )
                    .tabular_nums()
                    .min_w(px(0.0)),
                )
                .child(when(
                    move || !desk.geometry_guide_open.get(),
                    move || {
                        press("Show partner lab workflow guide", move || {
                            desk.geometry_guide_open.set(true)
                        })
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(1.0))
                        .border_1()
                        .border_color(BORDER)
                        .bg(WASH)
                        .hover(|s| s.bg(PAPER_WASH))
                        .child(strong("How to use →", 12.0, TEAL))
                    },
                )),
        )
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
                        "PLATE 01 · 4-TIER FIRST-PRINCIPLES & EXPERIMENTAL REFERENCE ANCHOR",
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

fn dft_tier_pill(tier: &'static str, title_txt: &'static str, val: String, accent: Rgba) -> View {
    view()
        .flex_1()
        .min_w(px(160.0))
        .bg(PAPER)
        .rounded(px(0.0))
        .border_1()
        .border_color(BORDER)
        .border_l(px(3.0))
        .border_l_color(accent)
        .p(px(11.0))
        .gap(px(3.0))
        .child(caption(tier, accent))
        .child(strong(val, 16.0, INK).tabular_nums())
        .child(body(title_txt, 11.8, MUTED).min_w(px(0.0)))
}

fn four_tier_dft_card(desk: Desk) -> AnyElement {
    dynamic(move || {
        let row_sel = selected_row(desk);
        let dft: FourTierDftDecomposition = row_sel.four_tier_dft?;
        let anchor_label = desk
            .geometry_study
            .with(|g| g.settings.reference_anchor.label());
        let ae_summary = match (
            dft.ae_fplapw_minus_paw_cprime_gpa,
            dft.ae_fplapw_minus_paw_c44_gpa,
        ) {
            (Some(dcp), Some(dc44)) => format!(
                "Elk FP-LAPW AE − GPAW PAW: ΔC′ = {} GPa, ΔC₄₄ = {} GPa (all-electron verified)",
                fmt_signed(dcp, 2),
                fmt_signed(dc44, 2)
            ),
            _ => "All-electron Elk FP-LAPW subset covers {Al, Cu, Au, V, Mo}; GPAW PAW-PBE & PAW-r²SCAN cover all 15 metals."
                .to_owned(),
        };
        let kgrid_txt = format!(
            "{}×{}×{} Monkhorst–Pack · {} · |m| = {:.2} μ_B (PBE {:.2}, r²SCAN {:.2})",
            dft.kgrid[0],
            dft.kgrid[1],
            dft.kgrid[2],
            dft.spin_protocol,
            dft.converged_magmom_mu_b,
            dft.pbe_magmom_mu_b,
            dft.r2scan_magmom_mu_b
        );

        Some(
            surface()
                .p(px(18.0))
                .gap(px(10.0))
                .selectable(true)
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(caption(
                            format!(
                                "STRATA 01 · 4-TIER FIRST-PRINCIPLES DFT ATTRIBUTION · {}",
                                dft.element
                            ),
                            TEAL,
                        ))
                        .child(strong(format!("Active baseline: {anchor_label}"), 12.2, MUTED)),
                )
                .child(
                    row()
                        .flex_wrap()
                        .gap(px(8.0))
                        .items_stretch()
                        .child(dft_tier_pill(
                            "TIER T4 · FP32 STRAIN NOISE",
                            "Finite-strain 4ε/(V₀δ²) ceiling",
                            format!("{:.2} GPa", dft.t4_fp32_error_gpa),
                            RUST,
                        ))
                        .child(dft_tier_pill(
                            "TIER T2 · MLIP VS MATCHED DFT",
                            "Mean |C_MLIP − C_DFT(functional)|",
                            format!("{:.2} GPa", dft.mlip_vs_matched_dft_gpa),
                            TEAL,
                        ))
                        .child(dft_tier_pill(
                            "TIER T1 · XC SHIFT (PBE → r²SCAN)",
                            "0 K GPAW PAW ΔC mean shift",
                            format!("{} GPa", fmt_signed(dft.dft_xc_shift_pbe_to_r2scan_gpa, 2)),
                            INK,
                        ))
                        .child(dft_tier_pill(
                            "0 K r²SCAN → 300 K ULTRASONIC",
                            "Thermal / anharmonic + ZPE offset",
                            format!("{} GPa", fmt_signed(dft.dft_r2scan_to_exp_offset_gpa, 2)),
                            MUTED,
                        )),
                )
                .child(
                    body(
                        format!(
                            "0 K PAW-PBE C=({:.1}, {:.1}, {:.1}) C′={:.1} GPa   ·   0 K PAW-r²SCAN C=({:.1}, {:.1}, {:.1}) C′={:.1} GPa   ·   300 K Exp C′={:.1} GPa",
                            dft.pbe_c11_gpa,
                            dft.pbe_c12_gpa,
                            dft.pbe_c44_gpa,
                            dft.pbe_cprime_gpa,
                            dft.r2scan_c11_gpa,
                            dft.r2scan_c12_gpa,
                            dft.r2scan_c44_gpa,
                            dft.r2scan_cprime_gpa,
                            dft.exp_cprime_gpa
                        ),
                        12.2,
                        INK,
                    )
                    .tabular_nums()
                    .min_w(px(0.0)),
                )
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(body(kgrid_txt, 12.2, MUTED).tabular_nums().min_w(px(0.0)))
                        .child(strong(ae_summary, 12.2, TEAL).tabular_nums().min_w(px(0.0))),
                )
                .child(dft.spin_jump_note.map(|note| {
                    view()
                        .w_full()
                        .min_w(px(0.0))
                        .bg(PEACH)
                        .rounded(px(0.0))
                        .border_1()
                        .border_color(RUST)
                        .border_l(px(3.0))
                        .border_l_color(RUST)
                        .px(px(11.0))
                        .py(px(7.5))
                        .child(
                            strong(format!("Spin-state bifurcation: {note}"), 12.2, RUST)
                                .min_w(px(0.0)),
                        )
                }))
                .child(dft.coarse_kgrid_note.map(|note| {
                    view()
                        .w_full()
                        .min_w(px(0.0))
                        .bg(WASH)
                        .rounded(px(0.0))
                        .border_1()
                        .border_color(TEAL)
                        .border_l(px(3.0))
                        .border_l_color(TEAL)
                        .px(px(11.0))
                        .py(px(7.5))
                        .child(
                            strong(
                                format!("Fermi-surface / Kohn k-mesh resolution: {note}"),
                                12.2,
                                TEAL,
                            )
                            .min_w(px(0.0)),
                        )
                })),
        )
    })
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

pub fn page(desk: Desk, narrow: bool) -> View {
    let cloud_busy = desk.cloud_busy.get();
    let stack_cols = narrow || window().width.0 < 1220.0;
    let left_col = view()
        .gap(px(13.0))
        .min_w(px(0.0))
        .child(decoupling_card(desk))
        .child(four_tier_dft_card(desk))
        .child(controls(desk));

    view()
        .gap(px(18.0))
        .min_w(px(0.0))
        .child(
            view()
                .gap(px(14.0))
                .min_w(px(0.0))
                .when(!stack_cols, |v| v.flex_row().items_end().justify_between())
                .child(
                    title(
                        move || {
                            desk.geometry_study.with(|g| match g.source_kind {
                                GeometrySourceKind::BundledBenchmark165 => "Elastic error geometry",
                                GeometrySourceKind::LabExample12 => {
                                    "Lab fine-tuning example (3 phases × 4 MLIPs)"
                                }
                                GeometrySourceKind::CustomLabCsv => {
                                    if g.has_anisotropic_kelvin() {
                                        "6×6 Kelvin anisotropic crystal error geometry"
                                    } else {
                                        "Your lab's elastic error geometry"
                                    }
                                }
                            })
                        },
                        move || {
                            desk.geometry_study.with(|g| match g.source_kind {
                                GeometrySourceKind::BundledBenchmark165 => format!(
                                    "Ribbon confinement versus sign consensus across {} cubic metals × 11 foundation MLIPs ({}).",
                                    g.elements.len(),
                                    g.settings.reference_anchor.label()
                                ),
                                GeometrySourceKind::LabExample12 => {
                                    "Compare consensus bias (LiCl), Born refusal & sign decoupling (VCrTi), and multi-axis error (CuAu)."
                                        .to_owned()
                                }
                                GeometrySourceKind::CustomLabCsv => {
                                    let kind = if g.has_anisotropic_kelvin() {
                                        "6×6 Kelvin anisotropic"
                                    } else {
                                        "cubic"
                                    };
                                    format!(
                                        "Evaluating {} imported predictions across {} {kind} phases (Save study embeds your CSV).",
                                        g.total_cells,
                                        g.elements.len()
                                    )
                                }
                            })
                        },
                    )
                    .when(!stack_cols, |v| v.flex_1()),
                )
                .child(factorial_header_readout(desk)),
        )
        .child(lab_workflow_guide(desk, stack_cols))
        .child(
            view()
                .gap(px(18.0))
                .min_w(px(0.0))
                .when(!stack_cols, |v| v.flex_row().items_start())
                .child(left_col.when(!stack_cols, |v| v.flex_1().min_w(px(0.0))))
                .child(inspector(desk).when(!stack_cols, |v| {
                    v.w(move || px((window().width.0 * 0.34).clamp(365.0, 445.0)))
                })),
        )
        .child(
            view()
                .border_t_1()
                .border_color(BORDER)
                .pt(px(11.0))
                .gap(px(9.0))
                .w_full()
                .min_w(px(0.0))
                .child(
                    body(
                        move || {
                            desk.geometry_study.with(|g| match g.source_kind {
                                GeometrySourceKind::BundledBenchmark165 => {
                                    "15 cubic metals × 11 foundation MLIPs (4-tier DFT anchor) · BornConeFiniteStrain.lean · CC BY 4.0"
                                        .to_owned()
                                }
                                GeometrySourceKind::LabExample12 => {
                                    "Partner-lab fine-tuning example (12 cells) · Replace with your own CSV via 'Open trajectory / run…'"
                                        .to_owned()
                                }
                                GeometrySourceKind::CustomLabCsv => format!(
                                    "Custom lab CSV ({} cells, SHA-256 {}…) · Saved studies verify offline",
                                    g.total_cells,
                                    &g.input_sha256[..12]
                                ),
                            })
                        },
                        12.8,
                        MUTED,
                    )
                    .whitespace_normal()
                    .min_w(px(0.0)),
                )
                .child(
                    row()
                        .gap(px(10.0))
                        .flex_wrap()
                        .w_full()
                        .min_w(px(0.0))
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
                        .child(link(
                            "Load 6×6 non-cubic crystal example (Ti / ZrO₂ / LiFePO₄)",
                            move || desk.load_kelvin_6x6_example(),
                        ))
                        .child(link("3-domain ambiguity & Lean receipts", move || {
                            desk.go(Page::Ambiguity)
                        }))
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
                            .rounded(px(1.5))
                            .border_1()
                            .border_color(TEAL)
                            .min_h(px(36.0))
                            .px(px(13.0))
                            .py(px(6.5))
                            .hover(|s| s.bg(COBALT_HOVER))
                            .when(cloud_busy, |v| v.opacity(0.55))
                            .child(glyph(Glyph::Play, PANEL, 15.5))
                            .child(strong(
                                move || {
                                    desk.geometry_study.with(|g| {
                                        format!("Dispatch {}-cell GPU audit", g.total_cells)
                                    })
                                },
                                13.2,
                                PANEL,
                            )),
                        ),
                ),
        )
}
