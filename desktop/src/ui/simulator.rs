//! Simulator Plugin & Side-by-Side Comparison Workbench (`Lupine Desktop 0.5.1`).
//!
//! Shows computational materials scientists how Lupine attaches to running
//! `TorchSim` (open-weights GPU MLIPs: `GRACE`, `MACE`, `UPET`, `Nequix`) and `LAMMPS` (`lmp`)
//! simulations in `passive` (zero-perturbation audit tap) and `active`
//! (problem-adaptive T4 precision upgrade, mechanical-work backtrack,
//! cutoff energy continuity, close-contact sub-cycling, Born stability gate,
//! and cross-architecture second-opinion) modes across 8 published-literature presets.

use super::*;
use crate::simulator::{
    LiteraturePreset, OPEN_WEIGHTS_CATALOG, SimulatorComparison, SimulatorIntervention,
    SimulatorSourceKind, SimulatorTraceMetric, bundled_open_weights_epistemic_study,
    lammps_attach_snippet, torchsim_attach_snippet,
};

fn fmt_metric(v: f64) -> String {
    let s = if v == 0.0 {
        "0.0000".to_owned()
    } else if v.abs() >= 10.0 {
        format!("{v:.2}")
    } else if v.abs() >= 0.1 {
        format!("{v:.4}")
    } else if v.abs() >= 0.0001 {
        format!("{v:.6}")
    } else {
        format!("{v:.2e}")
    };
    s.replace('-', "−")
}

fn legend_dot(color: Rgba, diamond: bool) -> CanvasView {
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

fn live_cloud_stream_banner(desk: Desk) -> AnyElement {
    dynamic(move || {
        let following = desk.simulator_live_follow.get();
        let polls = desk.simulator_live_polls.get();
        let recent = desk.cloud_sim_runs.get();
        let comp = desk.simulator_comparison.get();
        let is_cloud = comp.source_kind == SimulatorSourceKind::CloudSyncedSession;
        if !following && !is_cloud && recent.is_empty() {
            return None;
        }
        let in_prog = is_cloud && comp.is_live_in_progress();
        let (badge_txt, badge_col) = if in_prog {
            ("● LIVE STREAMING FROM CLOUD GPU", LIME)
        } else if following {
            ("● WATCHING CLOUD LEDGER (2s AUTO-FOLLOW)", AQUA)
        } else if is_cloud {
            ("✓ CLOUD GPU SESSION CERTIFIED", LIME)
        } else {
            ("CLOUDFLARE D1 + R2 ATTACHED SESSIONS", AQUA)
        };
        let active_rid = comp.cloud_run_id.clone().unwrap_or_default();
        let frontier_step = comp.doc.active_run.steps_executed;
        let iv_count = comp.doc.active_run.interventions.len();
        let detail_txt = if is_cloud {
            format!(
                "Run {} · {} · frontier step {} · {} interventions · poll #{} · 0 raw coordinates",
                active_rid, comp.doc.hardware_label, frontier_step, iv_count, polls
            )
        } else if following {
            format!(
                "Auto-following incoming Colab / HPC simulator checkpoints every 2.0s (poll #{} · {} recorded sessions on tenant).",
                polls,
                recent.len()
            )
        } else {
            format!(
                "{} attached simulator checkpoints available on Cloudflare D1 + R2 — toggle 'Live follow cloud (2s)' or select a session below.",
                recent.len()
            )
        };

        let mut chips_row = row().flex_wrap().items_center().gap(px(7.0));
        if !recent.is_empty() {
            chips_row = chips_row.child(caption("RECENT CLOUD CHECKPOINTS:", FAINT));
            for item in recent {
                let rid = item.run_id.clone();
                let rid_click = rid.clone();
                let is_active = is_cloud && active_rid == rid;
                let short_lbl = if rid.len() > 34 {
                    format!("…{}", &rid[rid.len() - 31..])
                } else {
                    rid.clone()
                };
                chips_row = chips_row.child(
                    press(format!("Inspect cloud checkpoint {rid}"), move || {
                        desk.select_cloud_simulator_run(rid_click.clone())
                    })
                    .bg(if is_active { LIME } else { rgb(0x1c4548) })
                    .hover(|s| {
                        s.bg(if is_active {
                            rgb(0xebffc8)
                        } else {
                            rgb(0x26585b)
                        })
                    })
                    .min_h(px(32.0))
                    .px(px(11.0))
                    .py(px(5.0))
                    .rounded(px(7.0))
                    .child(strong(
                        short_lbl,
                        12.5,
                        if is_active { INK } else { ON_NIGHT },
                    )),
                );
            }
        }

        Some(
            view()
                .bg(NIGHT)
                .rounded(px(14.0))
                .px(px(16.0))
                .py(px(13.0))
                .gap(px(9.0))
                .selectable(true)
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            view()
                                .gap(px(2.0))
                                .child(caption(badge_txt, badge_col))
                                .child(body(detail_txt, 12.5, ON_NIGHT)),
                        )
                        .child(switch(
                            if following {
                                "Pause live follow"
                            } else {
                                "Follow live stream (2s)"
                            },
                            move || desk.simulator_live_follow.get(),
                            move || desk.toggle_live_follow_cloud(),
                            true,
                        )),
                )
                .child(chips_row),
        )
    })
}

fn attach_drawer(desk: Desk, narrow: bool) -> AnyElement {
    dynamic(move || {
        if !desk.simulator_attach_open.get() {
            return None;
        }
        Some(
            surface()
                .p(px(18.0))
                .gap(px(14.0))
                .border_color(BORDER)
                .selectable(true)
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(10.0))
                        .child(
                            view()
                                .gap(px(3.0))
                                .child(caption(
                                    "ATTACH LUPINE TO YOUR SIMULATOR   ·   ON-SITE COORDINATE PRIVACY",
                                    TEAL,
                                ))
                                .child(body(
                                    "Run in passive mode to audit numerical T4 erasure and symplectic drift without touching your trajectory, or active mode to guard precision and stability in flight. Raw atomic coordinates never leave your compute node.",
                                    13.5,
                                    MUTED,
                                )),
                        )
                        .child(symbol("Close attach instructions", Glyph::Close, move || {
                            desk.simulator_attach_open.set(false)
                        })),
                )
                .child(
                    view()
                        .gap(px(14.0))
                        .when(!narrow, |v| v.flex_row().items_stretch())
                        .child(
                            view()
                                .flex_1()
                                .bg(PAPER)
                                .rounded(px(12.0))
                                .p(px(14.0))
                                .gap(px(10.0))
                                .child(
                                    row()
                                        .justify_between()
                                        .flex_wrap()
                                        .gap(px(8.0))
                                        .child(strong(
                                            "1. 1-Line Live Hook: TorchSim / ASE + GRACE / MACE / UPET",
                                            14.0,
                                            INK,
                                        ))
                                        .child(action(
                                            "Copy TorchSim plugin",
                                            false,
                                            Some(Glyph::Save),
                                            move || desk.copy_simulator_attach_snippet(true),
                                        )),
                                )
                                .child(
                                    view()
                                        .bg(NIGHT)
                                        .rounded(px(9.0))
                                        .p(px(12.0))
                                        .child(
                                            body(torchsim_attach_snippet().trim(), 12.0, ON_NIGHT)
                                                .line_height(px(17.0)),
                                        ),
                                ),
                        )
                        .child(
                            view()
                                .flex_1()
                                .bg(PAPER)
                                .rounded(px(12.0))
                                .p(px(14.0))
                                .gap(px(10.0))
                                .child(
                                    row()
                                        .justify_between()
                                        .flex_wrap()
                                        .gap(px(8.0))
                                        .child(strong(
                                            "2. LAMMPS Pure-Rust Sidecar (Zero Python)",
                                            14.0,
                                            INK,
                                        ))
                                        .child(action(
                                            "Copy LAMMPS commands",
                                            false,
                                            Some(Glyph::Save),
                                            move || desk.copy_simulator_attach_snippet(false),
                                        )),
                                )
                                .child(
                                    view()
                                        .bg(NIGHT)
                                        .rounded(px(9.0))
                                        .p(px(12.0))
                                        .child(
                                            body(lammps_attach_snippet().trim(), 12.0, ON_NIGHT)
                                                .line_height(px(17.0)),
                                        ),
                                ),
                        ),
                ),
        )
    })
}

fn open_weights_switchboard_drawer(desk: Desk) -> AnyElement {
    dynamic(move || {
        if !desk.simulator_switchboard_open.get() {
            return None;
        }
        let comm_only = desk.simulator_commercial_only.get();
        let models: Vec<_> = OPEN_WEIGHTS_CATALOG
            .iter()
            .copied()
            .filter(|m| !comm_only || m.commercial_permissive)
            .collect();

        let mut grid = row().flex_wrap().gap(px(11.0));
        for spec in models {
            let mid = spec.model_id;
            let lic_color = if spec.commercial_permissive {
                TEAL
            } else {
                RUST
            };
            let lic_tag = if spec.commercial_permissive {
                format!("{} · COMMERCIAL-SAFE", spec.license_spdx)
            } else {
                format!("{} · ACADEMIC NON-COMMERCIAL", spec.license_spdx)
            };
            grid = grid.child(
                view()
                    .min_w(px(250.0))
                    .flex_1()
                    .bg(PAPER)
                    .rounded(px(11.0))
                    .border_1()
                    .border_color(LINE)
                    .p(px(13.0))
                    .gap(px(6.0))
                    .child(
                        row()
                            .justify_between()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(strong(spec.display_name, 13.5, INK))
                            .child(caption(lic_tag, lic_color)),
                    )
                    .child(body(
                        format!("{} · {}", spec.family, spec.functional),
                        12.5,
                        INK,
                    ))
                    .child(body(
                        format!("Epistemic UQ: {}", spec.native_uq),
                        12.0,
                        MUTED,
                    ))
                    .child(
                        row()
                            .justify_between()
                            .items_center()
                            .gap(px(8.0))
                            .child(caption(mid, MUTED))
                            .child(action("Copy CLI", false, Some(Glyph::Save), move || {
                                desk.copy_switchboard_model_cli(mid, comm_only)
                            })),
                    ),
            );
        }

        Some(
            surface()
                .p(px(18.0))
                .gap(px(13.0))
                .border_color(BORDER)
                .selectable(true)
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(10.0))
                        .child(
                            view()
                                .gap(px(3.0))
                                .child(caption(
                                    "OPEN-WEIGHTS FOUNDATION MODEL & LICENSE SWITCHBOARD   ·   ZERO CLOSED WAITLISTS",
                                    TEAL,
                                ))
                                .child(body(
                                    "Every model below ships ungated public weights. Filter to MIT / BSD-3-Clause models for commercial partner deployments, or include Academic Software Licence (ASL) checkpoints for academic r²SCAN & C++/Kokkos benchmarks.",
                                    13.0,
                                    MUTED,
                                )),
                        )
                        .child(
                            row()
                                .gap(px(8.0))
                                .items_center()
                                .child(switch(
                                    "All open weights (8)",
                                    move || !desk.simulator_commercial_only.get(),
                                    move || desk.simulator_commercial_only.set(false),
                                    false,
                                ))
                                .child(switch(
                                    "Commercial-permissive MIT / BSD-3 (4)",
                                    move || desk.simulator_commercial_only.get(),
                                    move || desk.simulator_commercial_only.set(true),
                                    false,
                                ))
                                .child(symbol("Close switchboard", Glyph::Close, move || {
                                    desk.simulator_switchboard_open.set(false)
                                })),
                        ),
                )
                .child(grid),
        )
    })
}

fn epistemic_decomposition_card(desk: Desk, comp: &SimulatorComparison, narrow: bool) -> View {
    let (fast_s, esc_s, fast_pct) = comp.pareto_step_split();
    let peak_ood = comp.peak_calm_or_ood_score();
    let study = bundled_open_weights_epistemic_study().ok();

    let (v_t4, v_t1, v_ratio, cos_r2, cos_pbe, t2_rms, t1_rms) = if let Some(st) = &study {
        let v = &st.bcc_vanadium_shear_cprime_delta_4e4;
        let h = &st.cantor_hea_monovacancy_forces;
        (
            v.mean_t4_numerical_error_gpa,
            v.mean_t1_functional_shift_pbe_to_r2scan_gpa,
            v.t4_to_t1_distortion_ratio,
            h.cross_model_force_cosine_alignment_fp64
                .get("grace_vs_mace_r2scan")
                .copied()
                .unwrap_or(0.9867),
            h.cross_model_force_cosine_alignment_fp64
                .get("grace_vs_mace_pbe")
                .copied()
                .unwrap_or(0.9839),
            h.t2_architecture_spread_rms_mev_per_a
                .get("r2scan")
                .copied()
                .unwrap_or(307.4),
            h.t1_functional_shift_rms_mev_per_a
                .get("grace")
                .copied()
                .unwrap_or(455.9),
        )
    } else {
        (44.95, 35.31, 1.27, 0.9867, 0.9839, 307.4, 455.9)
    };

    surface()
        .p(px(18.0))
        .gap(px(14.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .child(
                    view()
                        .gap(px(2.0))
                        .child(caption(
                            "3-TIER T4 → T2 → T1 EPISTEMIC DECOMPOSITION & PROOF-CARRYING RUN RECEIPT",
                            TEAL,
                        ))
                        .child(body(
                            "Separates numerical execution precision (T4, eliminated in flight) from open-weights architectural spread (T2: GRACE C++/Kokkos vs. MACE Equivariant) and DFT exchange-correlation functional shift (T1: PBE vs. r²SCAN).",
                            13.0,
                            MUTED,
                        )),
                )
                .child(
                    row()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(action(
                            "Copy citable receipt (MD)",
                            true,
                            Some(Glyph::Save),
                            move || desk.copy_citable_run_receipt(),
                        ))
                        .child(action(
                            "Inspect in Error Geometry →",
                            false,
                            Some(Glyph::UpRight),
                            move || desk.open_simulator_in_error_geometry(),
                        )),
                ),
        )
        .child(
            view()
                .gap(px(12.0))
                .when(!narrow, |v| v.flex_row().items_stretch())
                .child(
                    view()
                        .flex_1()
                        .bg(PAPER)
                        .rounded(px(11.0))
                        .p(px(14.0))
                        .gap(px(5.0))
                        .child(caption("TIER T4 · EXECUTION & PARETO ESCALATION", TEAL))
                        .child(strong(
                            format!("{fast_s} fast GPU steps ({fast_pct:.0}%) · {esc_s} FP64 steps"),
                            15.0,
                            INK,
                        ))
                        .child(body(
                            format!(
                                "Prevented {} T4 step erasures on this run. Across our 2×2 BCC-V shear benchmark (δ = 4×10⁻⁴), unguarded FP32 round-first error ({v_t4:.1} GPa) is {v_ratio:.2}× larger than the physical PBE → r²SCAN shift ({v_t1:.1} GPa).",
                                comp.doc.summary.t4_erasures_prevented
                            ),
                            12.5,
                            MUTED,
                        )),
                )
                .child(
                    view()
                        .flex_1()
                        .bg(PAPER)
                        .rounded(px(11.0))
                        .p(px(14.0))
                        .gap(px(5.0))
                        .child(caption("TIER T2 · CROSS-ARCHITECTURE ALIGNMENT", TEAL))
                        .child(strong(
                            format!("cos(GRACE, MACE) = {cos_r2:.4} (r²SCAN) · {cos_pbe:.4} (PBE)"),
                            15.0,
                            INK,
                        ))
                        .child(body(
                            format!(
                                "Audited against '{}'. On 143-atom Cantor HEA in FP64, C++ polynomial ACE (GRACE-2L) and equivariant MPNN (MACE) align to {cos_r2:.4} cosine (T2 RMS spread {t2_rms:.0} meV/Å).",
                                comp.doc.second_opinion_label
                            ),
                            12.5,
                            MUTED,
                        )),
                )
                .child(
                    view()
                        .flex_1()
                        .bg(PAPER)
                        .rounded(px(11.0))
                        .p(px(14.0))
                        .gap(px(5.0))
                        .child(caption("TIER T1 · FUNCTIONAL SHIFT & CALM γ", TEAL))
                        .child(strong(
                            format!(
                                "Peak CALM γ / OOD {:.3} · T1 shift {t1_rms:.0} meV/Å",
                                peak_ood
                            ),
                            15.0,
                            INK,
                        ))
                        .child(body(
                            format!(
                                "Once T4 noise is stripped out, PBE → r²SCAN functional shift ({t1_rms:.0} meV/Å) dominates architectural spread ({t2_rms:.0} meV/Å), matching Lupine's Error-Geometry functional-clustering theorem."
                            ),
                            12.5,
                            MUTED,
                        )),
                ),
        )
}

fn impact_banner(comp: &SimulatorComparison, narrow: bool) -> View {
    let p = &comp.doc.passive_run;
    let a = &comp.doc.active_run;
    let s = &comp.doc.summary;
    let unit = &comp.doc.primary_metric_unit;
    let init_short = &comp.doc.initial_structure_commitment_sha256
        [..comp.doc.initial_structure_commitment_sha256.len().min(16)];

    let passive_badge = if p.converged_or_stable {
        "UNVERIFIED WITHIN TARGET"
    } else {
        "FAILED / STALLED ABOVE BUDGET"
    };
    let active_badge = if a.converged_or_stable {
        "CERTIFIED WITHIN BUDGET"
    } else {
        "FAIL-CLOSED FLAGGED"
    };

    view()
        .bg(NIGHT)
        .rounded(px(17.0))
        .p(px(20.0))
        .gap(px(15.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .child(
                    view()
                        .gap(px(3.0))
                        .child(caption(comp.source_kind.badge(), AQUA))
                        .child(strong(comp.doc.problem_title.clone(), 20.0, ON_NIGHT))
                        .child(body(
                            format!(
                                "{} · {} ({} atoms) · {} · {}",
                                comp.profile_display(),
                                comp.doc.system_formula,
                                comp.doc.atom_count,
                                comp.doc.model_label,
                                comp.doc.hardware_label
                            ),
                            13.5,
                            FAINT,
                        )),
                )
                .child(
                    view()
                        .bg(rgb(0x144146))
                        .rounded(px(9.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .gap(px(2.0))
                        .child(caption("IDENTICAL INITIAL STATE SHA-256", LIME))
                        .child(body(
                            format!("{init_short}… · 0 raw coordinates"),
                            12.5,
                            ON_NIGHT,
                        )),
                ),
        )
        .child(
            view()
                .gap(px(12.0))
                .when(!narrow, |v| v.flex_row().items_stretch())
                .child(
                    view()
                        .flex_1()
                        .bg(rgb(0x133b40))
                        .rounded(px(12.0))
                        .p(px(15.0))
                        .gap(px(5.0))
                        .child(caption(
                            format!("BASELINE (PASSIVE)   ·   {passive_badge}"),
                            APRICOT,
                        ))
                        .child(strong(
                            format!("{} {unit}", fmt_metric(p.final_primary_metric)),
                            25.0,
                            APRICOT,
                        ))
                        .child(body(
                            format!(
                                "{} steps · {} T4 step erasures · {:.1} meV cumulative defect",
                                p.steps_executed, p.t4_erased_step_count, p.cumulative_work_defect_mev
                            ),
                            13.0,
                            ON_NIGHT,
                        ))
                        .child(body(p.precision_policy.clone(), 12.5, FAINT)),
                )
                .child(
                    view()
                        .flex_1()
                        .bg(rgb(0x174a4f))
                        .rounded(px(12.0))
                        .p(px(15.0))
                        .gap(px(5.0))
                        .child(caption("SIDE-BY-SIDE LUPINE IMPROVEMENT", LIME))
                        .child(strong(
                            format!("{:.2}× better {}", s.primary_improvement_ratio, comp.doc.primary_metric_label),
                            23.0,
                            LIME,
                        ))
                        .child(body(
                            format!(
                                "{:.1}× work/ΔH defect cut · {} T4 erasures prevented · {} harmful",
                                s.work_defect_reduction_ratio,
                                s.t4_erasures_prevented,
                                s.harmful_interventions
                            ),
                            13.0,
                            ON_NIGHT,
                        ))
                        .child(body(
                            format!(
                                "Target {} {} {unit} · Second opinion: {}",
                                if comp.doc.lower_is_better { "≤" } else { ">" },
                                fmt_metric(comp.doc.target_threshold),
                                comp.doc.second_opinion_label
                            ),
                            12.5,
                            FAINT,
                        )),
                )
                .child(
                    view()
                        .flex_1()
                        .bg(rgb(0x133b40))
                        .rounded(px(12.0))
                        .p(px(15.0))
                        .gap(px(5.0))
                        .child(caption(
                            format!("WITH LUPINE (ACTIVE)   ·   {active_badge}"),
                            AQUA,
                        ))
                        .child(strong(
                            format!("{} {unit}", fmt_metric(a.final_primary_metric)),
                            25.0,
                            AQUA,
                        ))
                        .child(body(
                            format!(
                                "{} steps ({} saved) · {} T4 erasures · {:.1} meV cumulative defect",
                                a.steps_executed,
                                s.steps_saved,
                                a.t4_erased_step_count,
                                a.cumulative_work_defect_mev
                            ),
                            13.0,
                            ON_NIGHT,
                        ))
                        .child(body(a.precision_policy.clone(), 12.5, FAINT)),
                ),
        )
        .child(comp.doc.paper_citation.as_ref().map(|citation| {
            let cat = comp
                .doc
                .category
                .as_deref()
                .unwrap_or("Published Research Benchmark");
            let doi = comp.doc.paper_doi_or_arxiv.as_deref().unwrap_or("");
            let summary = comp.doc.scientific_summary.as_deref().unwrap_or("");
            view()
                .bg(rgb(0x113338))
                .rounded(px(11.0))
                .px(px(14.0))
                .py(px(11.0))
                .gap(px(4.0))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(caption(
                            format!("PUBLISHED LITERATURE SCENARIO   ·   {}", cat.to_uppercase()),
                            AQUA,
                        ))
                        .child((!doi.is_empty()).then(|| caption(doi.to_owned(), LIME))),
                )
                .child(strong(citation.clone(), 13.5, ON_NIGHT))
                .child((!summary.is_empty()).then(|| body(summary.to_owned(), 12.5, FAINT)))
        }))
}

fn kv_pair(k: &'static str, passive_v: String, active_v: String) -> View {
    row()
        .justify_between()
        .py(px(4.0))
        .gap(px(8.0))
        .child(body(k, 13.0, MUTED).flex_1())
        .child(strong(passive_v, 13.0, RUST))
        .child(body("→", 12.5, MUTED))
        .child(strong(active_v, 13.0, TEAL))
}

fn intervention_card(desk: Desk, iv: SimulatorIntervention, selected_step: usize) -> View {
    let iv_step = iv.step;
    let is_sel = selected_step == iv_step;
    press(
        format!("Inspect intervention at step {iv_step}"),
        move || desk.selected_sim_step.set(iv_step),
    )
    .flex_col()
    .items_start()
    .w_full()
    .bg(if is_sel { WASH } else { PAPER })
    .rounded(px(11.0))
    .border_1()
    .border_color(if is_sel { TEAL } else { LINE })
    .p(px(12.0))
    .gap(px(4.0))
    .hover(|s| s.bg(WASH))
    .child(
        row()
            .w_full()
            .justify_between()
            .flex_wrap()
            .gap(px(6.0))
            .child(caption(
                format!("STEP {}   ·   TAXONOMY {}", iv.step, iv.taxonomy),
                TEAL,
            ))
            .child(strong(iv.kind, 12.5, INK)),
    )
    .child(body(format!("Trigger: {}", iv.trigger_summary), 12.5, INK))
    .child(body(format!("Action: {}", iv.action_taken), 12.5, MUTED))
}

fn step_inspector(desk: Desk, comp: &SimulatorComparison, step: usize) -> View {
    let clamped = step.min(comp.max_steps());
    let pf = comp.passive_frame_at_or_before(clamped);
    let af = comp.active_frame_at_or_before(clamped);
    let unit = &comp.doc.primary_metric_unit;
    let p_prim = SimulatorTraceMetric::Primary.value(comp, pf);
    let a_prim = SimulatorTraceMetric::Primary.value(comp, af);

    let passive_flags = if pf.flags.is_empty() {
        "none".to_owned()
    } else {
        pf.flags.join(", ")
    };
    let active_action = af.action.clone();

    let mut card = surface()
        .flex_1()
        .min_w(px(330.0))
        .p(px(19.0))
        .gap(px(11.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(8.0))
                .child(caption(
                    format!("STEP {clamped} SIDE-BY-SIDE INSPECTOR   ·   PASSIVE → ACTIVE"),
                    TEAL,
                ))
                .child(
                    row()
                        .gap(px(4.0))
                        .child(symbol("Previous step", Glyph::Back, move || {
                            desk.step_sim_frame(-1)
                        }))
                        .child(symbol("Next step", Glyph::Forward, move || {
                            desk.step_sim_frame(1)
                        })),
                ),
        )
        .child(kv_pair(
            match comp.doc.primary_metric_key.as_str() {
                "f_max_ev_per_a" => "Max force f_max",
                "abs_energy_drift_mev_per_atom" => "Symplectic |ΔE|/N",
                "born_min_eigen_gpa" => "Born min eigen",
                _ => "Primary metric",
            },
            format!("{} {unit}", fmt_metric(p_prim)),
            format!("{} {unit}", fmt_metric(a_prim)),
        ))
        .child(line())
        .child(kv_pair(
            "T4 FP32 step erasure",
            format!("{:.3} meV", pf.t4_erasure_mev),
            format!("{:.3} meV", af.t4_erasure_mev),
        ))
        .child(kv_pair(
            "Work / ΔH step defect",
            format!("{:.3} meV", pf.work_defect_mev),
            format!("{:.3} meV", af.work_defect_mev),
        ))
        .child(kv_pair(
            "Min pair distance r_min",
            format!("{:.3} Å", pf.r_min_a),
            format!("{:.3} Å", af.r_min_a),
        ))
        .child(kv_pair(
            "Born shear stability",
            format!("{:.1} GPa", pf.born_min_eigen_gpa),
            format!("{:.1} GPa", af.born_min_eigen_gpa),
        ))
        .child(kv_pair(
            "OOD / 2nd-opinion score",
            format!("{:.3}", pf.ood_score),
            format!("{:.3}", af.ood_score),
        ))
        .child(kv_pair(
            "On-site SHA-256",
            format!("{}…", &pf.structure_commitment_sha256[..10]),
            format!("{}…", &af.structure_commitment_sha256[..10]),
        ))
        .child(
            view()
                .bg(PAPER)
                .rounded(px(9.0))
                .p(px(10.0))
                .gap(px(3.0))
                .child(body(
                    format!("Passive hazards at step {}: {passive_flags}", pf.step),
                    12.5,
                    if pf.flags.is_empty() { MUTED } else { RUST },
                ))
                .child(body(
                    format!("Active plugin action at step {}: {active_action}", af.step),
                    12.5,
                    TEAL,
                )),
        )
        .child(line())
        .child(caption(
            format!(
                "ACTIVE RUNTIME INTERVENTIONS ({})",
                comp.doc.active_run.interventions.len()
            ),
            TEAL,
        ));

    if comp.doc.active_run.interventions.is_empty() {
        card = card.child(body(
            "No intervention required — trajectory remained inside all T4, Born, and close-contact bounds.",
            13.0,
            MUTED,
        ));
    } else {
        for iv in &comp.doc.active_run.interventions {
            card = card.child(intervention_card(desk, iv.clone(), clamped));
        }
    }
    card
}

pub fn page(desk: Desk, narrow: bool) -> View {
    let selector_bar = surface()
        .p(px(16.0))
        .gap(px(12.0))
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .child(
                    view()
                        .gap(px(2.0))
                        .child(caption(
                            "PUBLISHED LITERATURE SCENARIO PRESETS   ·   8 EMPIRICAL BENCHMARKS",
                            TEAL,
                        ))
                        .child(body(
                            "Select a peer-reviewed materials simulation scenario across TorchSim + Open-Weights MLIPs (GRACE C++/Kokkos & MACE) or pure-Rust LAMMPS, or sync your own attached simulator.",
                            13.0,
                            MUTED,
                        )),
                )
                .child(
                    row()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(switch(
                            "Live follow cloud (2s)",
                            move || desk.simulator_live_follow.get(),
                            move || desk.toggle_live_follow_cloud(),
                            false,
                        ))
                        .child(
                            action(
                                "Sync attached cloud session",
                                true,
                                Some(Glyph::Reset),
                                move || desk.sync_latest_cloud_simulator_session(),
                            )
                            .disabled(move || desk.cloud_busy.get()),
                        )
                        .child((!cfg!(target_arch = "wasm32")).then(|| {
                            action(
                                "Run live local LAMMPS",
                                false,
                                Some(Glyph::Play),
                                move || desk.run_live_local_lammps_side_by_side(),
                            )
                            .disabled(move || desk.simulator_lammps_busy.get())
                        }))
                        .child(action(
                            "Open-weights models",
                            false,
                            Some(Glyph::Down),
                            move || {
                                desk.simulator_switchboard_open
                                    .set(!desk.simulator_switchboard_open.get_untracked())
                            },
                        ))
                        .child(action(
                            "Copy preset CLI",
                            false,
                            Some(Glyph::Save),
                            move || desk.copy_active_preset_cli_command(),
                        ))
                        .child(action(
                            "Attach your simulator",
                            false,
                            Some(Glyph::UpRight),
                            move || {
                                desk.simulator_attach_open
                                    .set(!desk.simulator_attach_open.get_untracked())
                            },
                        ))
                        .child(action(
                            "Verify offline",
                            false,
                            Some(Glyph::Check),
                            move || desk.verify_simulator_comparison(),
                        )),
                ),
        )
        .child(
            row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(caption("TORCHSIM + OPEN-WEIGHTS (GRACE / MACE):", TEAL))
                .children(LiteraturePreset::TORCHSIM.map(|preset| {
                    switch(
                        preset.chip_label(),
                        move || {
                            desk.simulator_comparison.with(|c| {
                                c.source_kind == SimulatorSourceKind::BundledPreset(preset)
                            })
                        },
                        move || desk.load_literature_preset(preset),
                        false,
                    )
                })),
        )
        .child(
            row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(caption("PURE-RUST LAMMPS SIDECAR:", TEAL))
                .children(LiteraturePreset::LAMMPS.map(|preset| {
                    switch(
                        preset.chip_label(),
                        move || {
                            desk.simulator_comparison.with(|c| {
                                c.source_kind == SimulatorSourceKind::BundledPreset(preset)
                            })
                        },
                        move || desk.load_literature_preset(preset),
                        false,
                    )
                })),
        );

    view()
        .gap(px(19.0))
        .child(title(
            "Simulator plugin & side-by-side bench",
            "Attach Lupine in passive (observe-only) or active (in-flight precision, work-energy & collision guard) mode to TorchSim and LAMMPS.",
        ))
        .child(selector_bar)
        .child(live_cloud_stream_banner(desk))
        .child(open_weights_switchboard_drawer(desk))
        .child(attach_drawer(desk, narrow))
        .child(dynamic(move || {
            let comp = desk.simulator_comparison.get();
            let step = desk.selected_sim_step.get();
            let active_metric = desk.simulator_metric.get();
            let first_iv_step = comp
                .doc
                .active_run
                .interventions
                .first()
                .map(|iv| iv.step);
            let final_step = comp.max_steps();

            let plot_card = view()
                .flex_1()
                .min_w(px(if narrow { 280.0 } else { 540.0 }))
                .bg(NIGHT)
                .rounded(px(17.0))
                .p(px(20.0))
                .gap(px(14.0))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(10.0))
                        .child(
                            row()
                                .flex_wrap()
                                .gap(px(7.0))
                                .children(SimulatorTraceMetric::ALL.map(|m| {
                                    let lbl = m.tab_label(&comp);
                                    switch(
                                        lbl,
                                        move || desk.simulator_metric.get() == m,
                                        move || desk.simulator_metric.set(m),
                                        true,
                                    )
                                })),
                        )
                        .child(
                            row()
                                .flex_wrap()
                                .gap(px(14.0))
                                .child(
                                    row()
                                        .gap(px(6.0))
                                        .child(legend_dot(APRICOT, false))
                                        .child(body("Baseline (Passive)", 12.5, ON_NIGHT)),
                                )
                                .child(
                                    row()
                                        .gap(px(6.0))
                                        .child(legend_dot(AQUA, false))
                                        .child(body("With Lupine (Active)", 12.5, ON_NIGHT)),
                                )
                                .child(
                                    row()
                                        .gap(px(6.0))
                                        .child(legend_dot(LIME, true))
                                        .child(body("Lupine intervention", 12.5, ON_NIGHT)),
                                ),
                        ),
                )
                .child(charts::simulator_comparison(desk))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(10.0))
                        .child(body(
                            format!(
                                "Click plot or use ←/→ to scrub steps · viewing {} ({})",
                                active_metric.tab_label(&comp),
                                active_metric.unit(&comp)
                            ),
                            12.5,
                            FAINT,
                        ))
                        .child(
                            row()
                                .gap(px(7.0))
                                .child(switch(
                                    "Step 0 (initial)",
                                    move || desk.selected_sim_step.get() == 0,
                                    move || desk.selected_sim_step.set(0),
                                    true,
                                ))
                                .child(first_iv_step.map(|iv_s| {
                                    switch(
                                        "First intervention",
                                        move || desk.selected_sim_step.get() == iv_s,
                                        move || desk.selected_sim_step.set(iv_s),
                                        true,
                                    )
                                }))
                                .child(switch(
                                    "Final step",
                                    move || desk.selected_sim_step.get() == final_step,
                                    move || desk.selected_sim_step.set(final_step),
                                    true,
                                )),
                        ),
                );

            Some(
                view()
                    .gap(px(18.0))
                    .child(impact_banner(&comp, narrow))
                    .child(
                        view()
                            .gap(px(18.0))
                            .when(!narrow, |v| v.flex_row().items_start())
                            .child(plot_card)
                            .child(step_inspector(desk, &comp, step)),
                    )
                    .child(epistemic_decomposition_card(desk, &comp, narrow))
                    .child(
                        surface()
                            .p(px(16.0))
                            .gap(px(5.0))
                            .selectable(true)
                            .child(caption("PROBLEM-ADAPTIVE INVARIANTS & EPISTEMIC BOUNDARY", TEAL))
                            .child(body(
                                "Lupine adapts its active guards to the simulation protocol: structural relaxations enforce mechanical-work consistency, close-contact backtracking, and FP64/high-precision switching when T4 step erasure stalls f_max; microcanonical NVE dynamics enforce symplectic total-energy conservation and sub-cycled collision dt clamping; elastic strain scans enforce the 4ε/(V₀δ²) finite-strain rounding bound and Born eigen-cone admissibility. Active intervention eliminates T4 numerical/integration corruption and flags OOD disagreement, while DFT reference functional error (T1) remains bounded separately via second-opinion and Error-Geometry ribbon diagnostics.",
                                13.5,
                                MUTED,
                            )),
                    ),
            )
        }))
}
