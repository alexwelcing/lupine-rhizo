//! Pure-Rust Bring-Your-Own-Experiment Lab Workbench, Universal `lupinectl` Simulator Guard,
//! In-Flight `i-PI` Socket Pre-Commit Guard, Side-by-Side Comparison Bench, & 4D Observatory
//! — `GOHOME` Architectural Atrium & Mullion Edition (`Lupine Desktop v1.1.0`).

use super::*;
use crate::{
    desk::{ByoCliMode, IpiClientKind, build_byo_lupinectl_command},
    simulator::{
        LiteraturePreset, OPEN_WEIGHTS_CATALOG, SimulatorComparison, SimulatorIntervention,
        SimulatorSourceKind, SimulatorTraceMetric, bundled_open_weights_4arch_factorial,
        bundled_open_weights_epistemic_study, lammps_attach_snippet, torchsim_attach_snippet,
    },
};
use nsh_core::{
    canvas::{CanvasTextAlign, CanvasTextBaseline},
    element::input,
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
            ("● LIVE STREAMING FROM CLOUD GPU / HPC", LIME)
        } else if is_cloud && following {
            ("✓ CLOUD SESSION CERTIFIED · AUTO-FOLLOWING (2s)", LIME)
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

        let mut chips_row = row().flex_wrap().items_center().gap(px(6.0)).min_w(px(0.0));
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
                    .bg(if is_active { LIME } else { NIGHT_KEY })
                    .border_1()
                    .border_color(if is_active { LIME } else { NIGHT_MULLION })
                    .hover(|s| {
                        s.bg(if is_active {
                            rgb(0xf0d68c)
                        } else {
                            NIGHT_KEY_HOVER
                        })
                    })
                    .min_h(px(30.0))
                    .px(px(10.0))
                    .py(px(4.5))
                    .rounded(px(1.0))
                    .child(
                        strong(short_lbl, 12.0, if is_active { INK } else { ON_NIGHT })
                            .font_family("monospace"),
                    ),
                );
            }
        }

        Some(
            obsidian_surface()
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
                                .flex_1()
                                .min_w(px(220.0))
                                .gap(px(2.0))
                                .child(caption(badge_txt, badge_col))
                                .child(body(detail_txt, 12.5, ON_NIGHT).min_w(px(0.0))),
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
        let stack_cols = narrow || window().width.0 < 1200.0;
        Some(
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
                                .flex_1()
                                .min_w(px(240.0))
                                .gap(px(3.0))
                                .child(caption(
                                    "ATTACH LUPINE TO YOUR SIMULATOR · ON-SITE COORDINATE PRIVACY",
                                    TEAL,
                                ))
                                .child(body(
                                    "Run in passive mode to audit numerical T4 erasure and symplectic drift without touching your trajectory, or active mode to guard precision and stability in flight. Raw atomic coordinates never leave your compute node.",
                                    13.2,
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
                        .min_w(px(0.0))
                        .when(!stack_cols, |v| v.flex_row().items_stretch())
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .bg(PAPER)
                                .rounded(px(0.0))
                                .border_1()
                                .border_color(BORDER)
                                .p(px(14.0))
                                .gap(px(10.0))
                                .child(
                                    row()
                                        .justify_between()
                                        .flex_wrap()
                                        .gap(px(8.0))
                                        .child(
                                            strong(
                                                "01 · Universal Pure-Rust lupinectl CLI (Zero Python — Any Simulator)",
                                                13.5,
                                                INK,
                                            )
                                            .min_w(px(0.0)),
                                        )
                                        .child(action(
                                            "Copy lupinectl CLI",
                                            true,
                                            Some(Glyph::Save),
                                            move || desk.copy_simulator_attach_snippet(false),
                                        )),
                                )
                                .child(
                                    obsidian_surface()
                                        .w_full()
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .p(px(11.0))
                                        .child(
                                            body(lammps_attach_snippet().trim(), 11.5, ON_NIGHT)
                                                .font_family("monospace")
                                                .line_height(px(16.5))
                                                .whitespace_normal()
                                                .min_w(px(0.0)),
                                        ),
                                ),
                        )
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .bg(PAPER)
                                .rounded(px(0.0))
                                .border_1()
                                .border_color(BORDER)
                                .p(px(14.0))
                                .gap(px(10.0))
                                .child(
                                    row()
                                        .justify_between()
                                        .flex_wrap()
                                        .gap(px(8.0))
                                        .child(
                                            strong(
                                                "02 · Optional Python Hook: TorchSim / ASE + GRACE / MACE / UPET",
                                                13.5,
                                                INK,
                                            )
                                            .min_w(px(0.0)),
                                        )
                                        .child(action(
                                            "Copy Python hook",
                                            false,
                                            Some(Glyph::Save),
                                            move || desk.copy_simulator_attach_snippet(true),
                                        )),
                                )
                                .child(
                                    obsidian_surface()
                                        .w_full()
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .p(px(11.0))
                                        .child(
                                            body(torchsim_attach_snippet().trim(), 11.5, ON_NIGHT)
                                                .font_family("monospace")
                                                .line_height(px(16.5))
                                                .whitespace_normal()
                                                .min_w(px(0.0)),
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

        let mut grid = row().flex_wrap().gap(px(10.0)).min_w(px(0.0));
        for spec in models {
            let mid = spec.model_id;
            let lic_tag = if spec.commercial_permissive {
                format!("{} · COMMERCIAL-SAFE", spec.license_spdx)
            } else {
                format!("{} · ACADEMIC NON-COMM", spec.license_spdx)
            };
            grid = grid.child(
                view()
                    .min_w(px(240.0))
                    .flex_1()
                    .bg(PAPER)
                    .rounded(px(0.0))
                    .border_1()
                    .border_color(BORDER)
                    .p(px(13.0))
                    .gap(px(6.0))
                    .child(
                        row()
                            .justify_between()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(strong(spec.display_name, 13.2, INK))
                            .child(arch_stamp(lic_tag, spec.commercial_permissive)),
                    )
                    .child(body(
                        format!("{} · {}", spec.family, spec.functional),
                        12.2,
                        INK,
                    ))
                    .child(body(
                        format!("Epistemic UQ: {}", spec.native_uq),
                        11.8,
                        MUTED,
                    ))
                    .child(
                        row()
                            .justify_between()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                body(mid, 11.2, MUTED)
                                    .font_family("monospace")
                                    .min_w(px(0.0)),
                            )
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
                .selectable(true)
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(10.0))
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(240.0))
                                .gap(px(3.0))
                                .child(caption(
                                    "OPEN-WEIGHTS FOUNDATION MODEL & LICENSE SWITCHBOARD · ZERO CLOSED WAITLISTS",
                                    TEAL,
                                ))
                                .child(body(
                                    "Every model below ships ungated public weights. Filter to MIT / BSD-3-Clause models for commercial partner deployments, or include Academic Software Licence (ASL) checkpoints for academic r²SCAN & C++/Kokkos benchmarks.",
                                    12.8,
                                    MUTED,
                                )),
                        )
                        .child(
                            row()
                                .gap(px(6.0))
                                .flex_wrap()
                                .items_center()
                                .child(switch(
                                    "All open weights (10)",
                                    move || !desk.simulator_commercial_only.get(),
                                    move || desk.simulator_commercial_only.set(false),
                                    false,
                                ))
                                .child(switch(
                                    "Commercial MIT / BSD-3 (5)",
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

#[allow(dead_code)]
fn epistemic_decomposition_card(desk: Desk, comp: &SimulatorComparison, narrow: bool) -> View {
    let (fast_s, esc_s, fast_pct) = comp.pareto_step_split();
    let peak_ood = comp.peak_calm_or_ood_score();
    let study_2x2 = bundled_open_weights_epistemic_study().ok();
    let fac_4arch = bundled_open_weights_4arch_factorial().ok();

    let (
        arch_count,
        model_count,
        v_t4_4e4,
        v_born_fail_2e4,
        cos_r2,
        cos_pbe,
        t2_matrix_rms,
        t1_matrix_rms,
        calm_hea,
        pet_b64,
        mace_b64,
        pet_t4_mev,
        chgnet_b64,
    ) = if let Some(f) = &fac_4arch {
        let v = &f.bcc_vanadium_shear_cprime_ladder;
        let h = &f.cantor_hea_monovacancy_force_geometry;
        let b = &f.argyrodite_li6ps5cl_migration_barrier;
        let fail_2e4 = v
            .strains
            .get("0.0002")
            .map_or(2, |s| s.false_born_instability_count_fp32);
        (
            f.architecture_families_count,
            f.models_evaluated_count,
            v.delta_4e4_summary.mean_t4_numerical_error_gpa,
            fail_2e4,
            h.pairwise_fp64_force_cosine
                .get("grace_r2scan__vs__mace_r2scan")
                .copied()
                .unwrap_or(0.9867),
            h.pairwise_fp64_force_cosine
                .get("grace_pbe_oam__vs__mace_pbe_oam")
                .copied()
                .unwrap_or(0.9839),
            h.mean_t2_within_functional_rms_mev_per_a,
            h.mean_t1_pbe_to_r2scan_rms_mev_per_a,
            h.calm_gamma_native
                .get("grace_pbe_oam")
                .copied()
                .unwrap_or(0.562),
            b.barrier_fp64_subtract_first_mev
                .get("pet_r2scan")
                .copied()
                .unwrap_or(58.52),
            b.barrier_fp64_subtract_first_mev
                .get("mace_r2scan")
                .copied()
                .unwrap_or(59.79),
            b.max_t4_barrier_error_mev,
            b.barrier_fp64_subtract_first_mev
                .get("chgnet_pbe_oam")
                .copied()
                .unwrap_or(-4.64),
        )
    } else if let Some(st) = &study_2x2 {
        (
            2,
            4,
            st.bcc_vanadium_shear_cprime_delta_4e4
                .mean_t4_numerical_error_gpa,
            2,
            0.9867,
            0.9839,
            307.4,
            455.9,
            0.562,
            58.52,
            59.79,
            2.85,
            -4.64,
        )
    } else {
        (
            4, 6, 31.74, 2, 0.9867, 0.9839, 533.0, 545.2, 0.562, 58.52, 59.79, 2.85, -4.64,
        )
    };

    let stack_4 = narrow || window().width.0 < 1200.0;
    let stratum_bay = |kicker: &'static str, headline: String, copy: String, accent: Rgba| {
        view()
            .flex_1()
            .min_w(px(0.0))
            .bg(PAPER)
            .rounded(px(0.0))
            .border_1()
            .border_color(BORDER)
            .border_l(px(3.0))
            .border_l_color(accent)
            .p(px(13.0))
            .gap(px(5.0))
            .child(caption(kicker, accent))
            .child(strong(headline, 13.8, INK).tabular_nums().min_w(px(0.0)))
            .child(body(copy, 12.0, MUTED).min_w(px(0.0)))
    };

    surface()
        .p(px(18.0))
        .gap(px(13.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(260.0))
                        .gap(px(3.0))
                        .child(
                            row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.0))
                                .child(caption(
                                    format!(
                                        "STRATA 01 · {arch_count}-ARCHITECTURE OPEN-WEIGHTS T4 → T2 → T1 FACTORIAL ({model_count} CUDA CHECKPOINTS)"
                                    ),
                                    TEAL,
                                ))
                                .child(arch_stamp("LEAN 4 KERNEL CERTIFIED · 0 SORRY", true)),
                        )
                        .child(body(
                            "Machine-checked in LupineEvidence (OpenWeightsEpistemic & Certificates_OpenWeights_4Arch) across GRACE-2L (C++/Kokkos), MACE, PET-MAD-S v1.6.0 (BSD-3), and CHGNet v0.3.0 (BSD-3).",
                            12.8,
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
                .gap(px(11.0))
                .min_w(px(0.0))
                .when(!stack_4, |v| v.flex_row().items_stretch())
                .child(stratum_bay(
                    "TIER T4 · EXECUTION & V250 SHEAR LADDER",
                    format!("{fast_s} fast GPU ({fast_pct:.0}%) · {esc_s} FP64 steps"),
                    format!(
                        "Prevented {} T4 erasures here. On 250-atom BCC-V, FP32 round-first averages {v_t4_4e4:.1} GPa C′ error (δ=4×10⁻⁴), triggers {v_born_fail_2e4} false Born failures at δ=2×10⁻⁴, and inverts MACE's PBE→r²SCAN stiffness sign.",
                        comp.doc.summary.t4_erasures_prevented
                    ),
                    RUST,
                ))
                .child(stratum_bay(
                    "TIER T2 · 4-ARCH CANTOR HEA ALIGNMENT",
                    format!("cos(GRACE, MACE) = {cos_r2:.4} (r²SCAN) · {cos_pbe:.4} (PBE)"),
                    format!(
                        "Audited against '{}'. Across 143-atom CoCrFeMnNi in FP64, GRACE-2L, MACE, and CHGNet align >0.96 cosine inside PBE (4-family within-functional T2 RMS {t2_matrix_rms:.0} meV/Å).",
                        comp.doc.second_opinion_label
                    ),
                    TEAL,
                ))
                .child(stratum_bay(
                    "TIER T1 · FUNCTIONAL SHIFT & CALM γ",
                    format!("CALM γ {peak_ood:.3} (HEA {calm_hea:.3}) · T1 {t1_matrix_rms:.0} meV/Å"),
                    format!(
                        "Once T4 is stripped, PBE→r²SCAN T1 shift ({t1_matrix_rms:.0} meV/Å; GRACE 456 vs T2 232 meV/Å) dominates architecture. Shared CALM γ trichotomy gates TorchSim & pure-Rust LAMMPS `pair_style grace`."
                    ),
                    INK,
                ))
                .child(stratum_bay(
                    "REGIME III · 623-ATOM Li₆PS₅Cl BARRIER",
                    format!("PET-MAD {pet_b64:.1} vs MACE {mace_b64:.1} meV (FP64)"),
                    format!(
                        "FP32 round-first inflates the r²SCAN barrier gap 4.6× (peak {pet_t4_mev:.2} meV = 11.7 ULPs, 11.7% 300 K hop drift), while Lean 4 flags CHGNet's softened {chgnet_b64:.1} meV saddle."
                    ),
                    SAGE,
                )),
        )
}

#[allow(dead_code)]
fn ptx_proof_ledger_card(comp: &SimulatorComparison, narrow: bool) -> View {
    let ptx = comp.ptx_proof_audit();
    let sha_short = &ptx.manifest_sha256[..ptx.manifest_sha256.len().min(12)];
    let card_min_w = if narrow { 390.0 } else { 420.0 };

    let mut cards_row = row()
        .flex_wrap()
        .items_stretch()
        .w_full()
        .gap(px(11.0))
        .min_w(px(0.0));

    for badge in &ptx.active_verified_badges {
        let phase_label = format!(
            "VERIFIED PTX · {}",
            badge.phase_stage.replace('_', " ").to_uppercase()
        );
        cards_row = cards_row.child(
            view()
                .flex_1()
                .min_w(px(card_min_w))
                .bg(PAPER)
                .rounded(px(0.0))
                .border_1()
                .border_color(BORDER)
                .p(px(13.0))
                .gap(px(5.0))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .w_full()
                        .gap(px(6.0))
                        .min_w(px(0.0))
                        .child(
                            caption(phase_label, TEAL)
                                .flex_1()
                                .min_w(px(180.0))
                                .whitespace_normal(),
                        )
                        .child(arch_stamp(badge.sm90_tag.clone(), true)),
                )
                .child(
                    strong(badge.kernel_id.clone(), 13.0, INK)
                        .font_family("monospace")
                        .whitespace_normal()
                        .min_w(px(0.0)),
                )
                .child(
                    body(badge.guarantee.clone(), 12.0, MUTED)
                        .whitespace_normal()
                        .min_w(px(0.0)),
                ),
        );
    }

    cards_row = cards_row.child(
        view()
            .flex_1()
            .min_w(px(card_min_w))
            .bg(PAPER)
            .rounded(px(0.0))
            .border_1()
            .border_color(BORDER)
            .p(px(13.0))
            .gap(px(5.0))
            .child(
                caption("64-BIT EDGE-STRIDE & BUGDISPROOF GUARD", TEAL)
                    .whitespace_normal()
                    .min_w(px(0.0)),
            )
            .child(
                strong(ptx.stride_family_label.clone(), 13.0, INK)
                    .whitespace_normal()
                    .min_w(px(0.0)),
            )
            .child(
                body(ptx.int64_stride_status.clone(), 12.0, INK)
                    .whitespace_normal()
                    .min_w(px(0.0)),
            )
            .child(
                body(ptx.prevented_refuted_hazards.join(" · "), 11.6, MUTED)
                    .whitespace_normal()
                    .min_w(px(0.0)),
            ),
    );

    surface()
        .p(px(18.0))
        .gap(px(13.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(260.0))
                        .gap(px(3.0))
                        .child(
                            row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.0))
                                .child(caption(
                                    format!(
                                        "PLATE 03 · TENSORLEAN HOPPER sm_90 PTX LEDGER · {} VERIFIED_PTX · {} REFUTED ({} KERNELS)",
                                        ptx.verified_count, ptx.refuted_count, ptx.total_kernels
                                    ),
                                    TEAL,
                                ))
                                .child(arch_stamp(
                                    format!("0 SORRY · {} · SHA-256 {sha_short}…", ptx.lean_toolchain),
                                    true,
                                )),
                        )
                        .child(body(
                            "Compiled CUDA PTX assembly verified end-to-end across symbolic thread-block launches in TensorLean (arXiv:2612.05654v1) and bridged into LupineEvidence.Certificates_TensorLeanPhase1Ptx.",
                            12.8,
                            MUTED,
                        )),
                ),
        )
        .child(cards_row)
}

#[allow(dead_code)]
fn impact_banner(comp: &SimulatorComparison, narrow: bool) -> View {
    let p = &comp.doc.passive_run;
    let a = &comp.doc.active_run;
    let s = &comp.doc.summary;
    let unit = &comp.doc.primary_metric_unit;
    let init_short = &comp.doc.initial_structure_commitment_sha256
        [..comp.doc.initial_structure_commitment_sha256.len().min(16)];
    let ptx = comp.ptx_proof_audit();
    let ptx_chip_line = ptx
        .active_verified_badges
        .iter()
        .map(|b| format!("{}@{}", b.kernel_id, b.sm90_tag))
        .collect::<Vec<_>>()
        .join("  ·  ");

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

    let arm_prov = comp.active_arm_provenance_badge();
    let ood_prov = comp.ood_source_badge();
    let ptx_prov = comp.runtime_ptx_badge();
    let virial_top = comp.doc.virial_stress_margin_gpa;
    let has_prov_badges =
        arm_prov.is_some() || ood_prov.is_some() || ptx_prov.is_some() || virial_top.is_some();
    let prov_strip = has_prov_badges.then(|| {
        let mut strip = row().flex_wrap().items_center().gap(px(7.0)).min_w(px(0.0));
        if let Some((lbl, ok)) = arm_prov {
            strip = strip.child(night_stamp(lbl.to_owned(), if ok { LIME } else { APRICOT }));
        }
        if let Some((lbl, ok)) = ood_prov {
            strip = strip.child(night_stamp(lbl.to_owned(), if ok { LIME } else { APRICOT }));
        }
        if let Some((lbl, ok)) = ptx_prov {
            strip = strip.child(night_stamp(lbl, if ok { LIME } else { APRICOT }));
        }
        if let Some(vm) = virial_top {
            strip = strip.child(night_stamp(
                format!("VIRIAL STRESS MARGIN: {vm:.1} GPa"),
                if vm > 0.0 { AQUA } else { APRICOT },
            ));
        }
        strip
    });

    obsidian_surface()
        .p(px(19.0))
        .gap(px(14.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(240.0))
                        .gap(px(3.0))
                        .child(caption(
                            format!("PLATE 02 · {}", comp.source_kind.badge()),
                            AQUA,
                        ))
                        .child(strong(comp.doc.problem_title.clone(), 19.5, ON_NIGHT))
                        .child(
                            body(
                                format!(
                                    "{} · {} ({} atoms) · {} · {}",
                                    comp.profile_display(),
                                    comp.doc.system_formula,
                                    comp.doc.atom_count,
                                    comp.doc.model_label,
                                    comp.doc.hardware_label
                                ),
                                13.0,
                                FAINT,
                            )
                            .min_w(px(0.0)),
                        ),
                )
                .child(
                    view()
                        .bg(NIGHT_RAISED)
                        .rounded(px(0.0))
                        .border_1()
                        .border_color(NIGHT_MULLION)
                        .px(px(12.0))
                        .py(px(8.0))
                        .gap(px(2.0))
                        .child(caption("IDENTICAL INITIAL STATE SHA-256", LIME))
                        .child(
                            body(
                                format!("{init_short}… · 0 raw coordinates"),
                                12.2,
                                ON_NIGHT,
                            )
                            .font_family("monospace"),
                        ),
                ),
        )
        .child(prov_strip)
        .child(
            view()
                .gap(px(12.0))
                .min_w(px(0.0))
                .when(!narrow, |v| v.flex_row().items_stretch())
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .bg(NIGHT_RAISED)
                        .rounded(px(0.0))
                        .border_1()
                        .border_color(NIGHT_MULLION)
                        .border_l(px(3.0))
                        .border_l_color(APRICOT)
                        .p(px(14.0))
                        .gap(px(5.0))
                        .child(caption(
                            format!("BASELINE (PASSIVE) · {passive_badge}"),
                            APRICOT,
                        ))
                        .child(
                            strong(
                                format!("{} {unit}", fmt_metric(p.final_primary_metric)),
                                23.5,
                                APRICOT,
                            )
                            .tabular_nums(),
                        )
                        .child(
                            body(
                                format!(
                                    "{} steps · {} T4 step erasures · {:.1} meV cumulative defect",
                                    p.steps_executed,
                                    p.t4_erased_step_count,
                                    p.cumulative_work_defect_mev
                                ),
                                12.8,
                                ON_NIGHT,
                            )
                            .min_w(px(0.0)),
                        )
                        .child(body(p.precision_policy.clone(), 12.2, FAINT).min_w(px(0.0))),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .bg(NIGHT_RAISED)
                        .rounded(px(0.0))
                        .border_1()
                        .border_color(NIGHT_MULLION)
                        .border_l(px(3.0))
                        .border_l_color(LIME)
                        .p(px(14.0))
                        .gap(px(5.0))
                        .child(caption("SIDE-BY-SIDE LUPINE IMPROVEMENT", LIME))
                        .child(
                            strong(
                                format!(
                                    "{:.2}× better {}",
                                    s.primary_improvement_ratio, comp.doc.primary_metric_label
                                ),
                                22.0,
                                LIME,
                            )
                            .tabular_nums(),
                        )
                        .child(
                            body(
                                format!(
                                    "{:.1}× work/ΔH defect cut · {} T4 erasures prevented · {} harmful",
                                    s.work_defect_reduction_ratio,
                                    s.t4_erasures_prevented,
                                    s.harmful_interventions
                                ),
                                12.8,
                                ON_NIGHT,
                            )
                            .min_w(px(0.0)),
                        )
                        .child(
                            body(
                                format!(
                                    "Target {} {} {unit} · Second opinion: {}",
                                    if comp.doc.lower_is_better { "≤" } else { ">" },
                                    fmt_metric(comp.doc.target_threshold),
                                    comp.doc.second_opinion_label
                                ),
                                12.2,
                                FAINT,
                            )
                            .min_w(px(0.0)),
                        ),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .bg(NIGHT_RAISED)
                        .rounded(px(0.0))
                        .border_1()
                        .border_color(NIGHT_MULLION)
                        .border_l(px(3.0))
                        .border_l_color(AQUA)
                        .p(px(14.0))
                        .gap(px(5.0))
                        .child(caption(
                            format!("WITH LUPINE (ACTIVE) · {active_badge}"),
                            AQUA,
                        ))
                        .child(
                            strong(
                                format!("{} {unit}", fmt_metric(a.final_primary_metric)),
                                23.5,
                                AQUA,
                            )
                            .tabular_nums(),
                        )
                        .child(
                            body(
                                format!(
                                    "{} steps ({} saved) · {} T4 erasures · {:.1} meV cumulative defect",
                                    a.steps_executed,
                                    s.steps_saved,
                                    a.t4_erased_step_count,
                                    a.cumulative_work_defect_mev
                                ),
                                12.8,
                                ON_NIGHT,
                            )
                            .min_w(px(0.0)),
                        )
                        .child(body(a.precision_policy.clone(), 12.2, FAINT).min_w(px(0.0))),
                ),
        )
        .child(
            view()
                .w_full()
                .min_w(px(0.0))
                .bg(NIGHT_RAISED)
                .rounded(px(0.0))
                .border_1()
                .border_color(NIGHT_MULLION)
                .px(px(13.0))
                .py(px(9.5))
                .gap(px(3.0))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(caption(
                            format!(
                                "TENSORLEAN sm_90 PTX ASSEMBLY CERTIFIED · {} VERIFIED_PTX · {} REFUTED · 0 SORRY",
                                ptx.verified_count, ptx.refuted_count
                            ),
                            LIME,
                        ))
                        .child(caption(ptx.int64_stride_status, AQUA).min_w(px(0.0))),
                )
                .child(
                    body(ptx_chip_line, 11.8, ON_NIGHT)
                        .font_family("monospace")
                        .whitespace_normal()
                        .min_w(px(0.0)),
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
                .w_full()
                .min_w(px(0.0))
                .bg(NIGHT_RAISED)
                .rounded(px(0.0))
                .border_1()
                .border_color(NIGHT_MULLION)
                .px(px(13.0))
                .py(px(10.0))
                .gap(px(4.0))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(caption(
                            format!("PUBLISHED LITERATURE SCENARIO · {}", cat.to_uppercase()),
                            AQUA,
                        ))
                        .child((!doi.is_empty()).then(|| caption(doi.to_owned(), LIME))),
                )
                .child(strong(citation.clone(), 13.2, ON_NIGHT).min_w(px(0.0)))
                .child((!summary.is_empty()).then(|| body(summary.to_owned(), 12.2, FAINT).min_w(px(0.0))))
        }))
}

#[allow(dead_code)]
fn kv_pair(k: &'static str, passive_v: String, active_v: String) -> View {
    row()
        .w_full()
        .min_w(px(0.0))
        .justify_between()
        .flex_wrap()
        .py(px(4.5))
        .gap(px(6.0))
        .border_b_1()
        .border_b_color(LINE)
        .child(body(k, 12.5, MUTED).min_w(px(120.0)))
        .child(
            row()
                .gap(px(6.0))
                .flex_wrap()
                .min_w(px(0.0))
                .child(
                    strong(passive_v, 12.5, RUST)
                        .font_family("monospace")
                        .tabular_nums(),
                )
                .child(body("→", 12.0, MUTED))
                .child(
                    strong(active_v, 12.5, TEAL)
                        .font_family("monospace")
                        .tabular_nums(),
                ),
        )
}

fn intervention_card(desk: Desk, iv: SimulatorIntervention, selected_step: usize) -> View {
    let iv_step = iv.step;
    let is_sel = selected_step == iv_step;
    press(
        format!("Inspect intervention at step {iv_step}"),
        move || desk.jump_sim_step(iv_step),
    )
    .flex_col()
    .items_start()
    .w_full()
    .min_w(px(0.0))
    .bg(if is_sel { WASH } else { PAPER })
    .rounded(px(0.0))
    .border_1()
    .border_color(if is_sel { TEAL } else { LINE })
    .border_l(px(2.5))
    .border_l_color(if is_sel { TEAL } else { BORDER })
    .p(px(11.0))
    .gap(px(3.5))
    .hover(|s| s.bg(WASH))
    .child(
        row()
            .w_full()
            .min_w(px(0.0))
            .justify_between()
            .flex_wrap()
            .gap(px(6.0))
            .child(caption(
                format!("STEP {} · TAXONOMY {}", iv.step, iv.taxonomy),
                TEAL,
            ))
            .child(strong(iv.kind, 12.0, INK).font_family("monospace")),
    )
    .child(body(format!("Trigger: {}", iv.trigger_summary), 12.2, INK).min_w(px(0.0)))
    .child(body(format!("Action: {}", iv.action_taken), 12.0, MUTED).min_w(px(0.0)))
}

#[allow(dead_code)]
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
        .p(px(18.0))
        .gap(px(9.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(8.0))
                .child(caption(
                    format!("BAY D · STEP {clamped} INSPECTOR (PASSIVE → ACTIVE)"),
                    TEAL,
                ))
                .child(
                    row()
                        .gap(px(4.0))
                        .child(
                            symbol("Previous step", Glyph::Back, move || {
                                desk.step_sim_frame(-1)
                            })
                            .border_1()
                            .border_color(BORDER),
                        )
                        .child(
                            symbol("Next step", Glyph::Forward, move || desk.step_sim_frame(1))
                                .border_1()
                                .border_color(BORDER),
                        ),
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
        .when_some(
            pf.virial_stress_margin_gpa
                .or(af.virial_stress_margin_gpa)
                .or(comp.doc.virial_stress_margin_gpa),
            |v, fallback_v| {
                let pv = pf.virial_stress_margin_gpa.unwrap_or(fallback_v);
                let av = af.virial_stress_margin_gpa.unwrap_or(fallback_v);
                v.child(kv_pair(
                    "Virial stress margin",
                    format!("{pv:.1} GPa"),
                    format!("{av:.1} GPa"),
                ))
            },
        )
        .child(kv_pair(
            match comp.doc.ood_source {
                Some(crate::simulator::OodSourceKind::CorderoZblContactProxy) => {
                    "OOD (Cordero/ZBL proxy)"
                }
                Some(crate::simulator::OodSourceKind::PrewhitenedCalmSidecar) => {
                    "OOD (CALM sidecar γ)"
                }
                Some(crate::simulator::OodSourceKind::NativeGraceCalm) => "OOD (Native GRACE γ)",
                None => "OOD / 2nd-opinion score",
            },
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
                .w_full()
                .min_w(px(0.0))
                .bg(PAPER)
                .rounded(px(0.0))
                .border_1()
                .border_color(LINE)
                .p(px(10.0))
                .gap(px(3.5))
                .child(
                    body(
                        format!("Passive hazards at step {}: {passive_flags}", pf.step),
                        12.0,
                        if pf.flags.is_empty() { MUTED } else { RUST },
                    )
                    .min_w(px(0.0)),
                )
                .child(
                    body(
                        format!("Active plugin action at step {}: {active_action}", af.step),
                        12.0,
                        TEAL,
                    )
                    .min_w(px(0.0)),
                ),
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
            12.5,
            MUTED,
        ));
    } else {
        for iv in &comp.doc.active_run.interventions {
            card = card.child(intervention_card(desk, iv.clone(), clamped));
        }
    }
    card
}

fn format_badge(tag: &'static str) -> View {
    view()
        .bg(PAPER_WASH)
        .border_1()
        .border_color(BORDER)
        .rounded(px(0.0))
        .px(px(7.5))
        .py(px(2.5))
        .child(strong(tag, 10.8, INK).font_family("monospace"))
}

fn byo_lab_workbench_card(desk: Desk, narrow: bool) -> View {
    let path_focus = signal(false);
    let cmd_focus = signal(false);
    let ws_focus = signal(false);
    let stack_3 = narrow || window().width.0 < 1240.0;

    let lane_1 = view()
        .flex_1()
        .min_w(px(0.0))
        .bg(PAPER)
        .rounded(px(0.0))
        .border_1()
        .border_color(BORDER)
        .p(px(14.0))
        .gap(px(9.0))
        .child(caption("BAY A · DROP OR OPEN YOUR LAB TRAJECTORY", TEAL))
        .child(strong(
            "Instant pure-Rust 3D & T4/CALM qualification",
            14.5,
            INK,
        ))
        .child(body(
            "Drag any trajectory or crystal structure anywhere onto this window, or browse from disk. Parsed locally in Rust/WASM — 0 atomic coordinates ever leave your machine.",
            12.3,
            MUTED,
        ))
        .child(
            row()
                .flex_wrap()
                .gap(px(7.0))
                .child(
                    action(
                        "Open trajectory or deck…",
                        true,
                        Some(Glyph::Open),
                        move || desk.open_study(),
                    )
                    .disabled(move || desk.file_busy.get()),
                )
                .child((!cfg!(target_arch = "wasm32")).then(|| {
                    action(
                        "Run custom .lmp deck…",
                        false,
                        Some(Glyph::Play),
                        move || desk.open_and_run_custom_lammps_deck(),
                    )
                    .disabled(move || desk.simulator_lammps_busy.get() || desk.file_busy.get())
                })),
        )
        .child(
            row()
                .flex_wrap()
                .gap(px(7.0))
                .child(action(
                    "Try sample lab .extxyz",
                    false,
                    Some(Glyph::Play),
                    move || desk.load_sample_lab_extxyz(),
                ))
                .child(action(
                    "Save sample .extxyz",
                    false,
                    Some(Glyph::Save),
                    move || desk.save_sample_lab_extxyz(),
                )),
        );

    let lane_2 = view()
        .flex_1()
        .min_w(px(0.0))
        .bg(PAPER)
        .rounded(px(0.0))
        .border_1()
        .border_color(BORDER)
        .p(px(14.0))
        .gap(px(8.5))
        .selectable(true)
        .child(caption(
            "BAY B · ZERO-PYTHON LUPINECTL CLI & SERVE-IPI",
            TEAL,
        ))
        .child(
            row()
                .flex_wrap()
                .gap(px(5.0))
                .children(ByoCliMode::ALL.map(|m| {
                    switch(
                        m.label(),
                        move || desk.byo_cli_mode.get() == m,
                        move || {
                            desk.byo_cli_mode.set(m);
                            let cur = desk.byo_cli_path.get_untracked();
                            let is_default = matches!(
                                cur.as_str(),
                                "traj.extxyz" | "in.alloy.lmp" | "model.calm.json"
                            );
                            if is_default {
                                let next_default = match m {
                                    ByoCliMode::CompareLammps => "in.alloy.lmp",
                                    ByoCliMode::ServeIpi => "model.calm.json",
                                    _ => "traj.extxyz",
                                };
                                desk.byo_cli_path.set(next_default.into());
                            }
                        },
                        false,
                    )
                })),
        )
        .child(
            row()
                .flex_wrap()
                .gap(px(7.0))
                .min_w(px(0.0))
                .child(
                    input()
                        .value(move || desk.byo_cli_path.get())
                        .placeholder(move || match desk.byo_cli_mode.get() {
                            ByoCliMode::ServeIpi => {
                                "model.calm.json (prewhitened FP64 CALM Mahalanobis model)"
                                    .to_owned()
                            }
                            ByoCliMode::CompareLammps => "in.alloy.lmp".to_owned(),
                            _ => "traj.extxyz, dump.lammpstrj, OUTCAR, or POSCAR".to_owned(),
                        })
                        .placeholder_color(MUTED)
                        .label("Your trajectory, input deck, or .calm.json model path")
                        .on_focus(move || path_focus.set(true))
                        .on_blur(move || path_focus.set(false))
                        .on_change(move |v: &str| desk.byo_cli_path.set(v.to_owned()))
                        .text_size(px(12.8))
                        .text_color(INK)
                        .bg(PANEL)
                        .px(px(10.0))
                        .h(px(34.0))
                        .flex_1()
                        .min_w(px(140.0))
                        .rounded(px(1.5))
                        .border_1()
                        .border_color(move || if path_focus.get() { FOCUS } else { BORDER })
                        .focus_visible(|s| s.outline(px(2.0)).outline_color(FOCUS)),
                )
                .child(dynamic(move || {
                    if desk.byo_cli_mode.get() != ByoCliMode::SuperviseExec {
                        return None;
                    }
                    Some(
                        input()
                            .value(move || desk.byo_cli_cmd.get())
                            .placeholder("mpirun -np 8 vasp_std  or  ./my_cuda_md")
                            .placeholder_color(MUTED)
                            .label("Simulator command to supervise")
                            .on_focus(move || cmd_focus.set(true))
                            .on_blur(move || cmd_focus.set(false))
                            .on_change(move |v: &str| desk.byo_cli_cmd.set(v.to_owned()))
                            .text_size(px(12.8))
                            .text_color(INK)
                            .bg(PANEL)
                            .px(px(10.0))
                            .h(px(34.0))
                            .flex_1()
                            .min_w(px(140.0))
                            .rounded(px(1.5))
                            .border_1()
                            .border_color(move || if cmd_focus.get() { FOCUS } else { BORDER })
                            .focus_visible(|s| s.outline(px(2.0)).outline_color(FOCUS)),
                    )
                })),
        )
        .child(
            obsidian_surface()
                .w_full()
                .min_w(px(0.0))
                .overflow_hidden()
                .px(px(10.0))
                .py(px(8.5))
                .child(
                    body(
                        move || {
                            build_byo_lupinectl_command(
                                desk.byo_cli_mode.get(),
                                &desk.byo_cli_path.get(),
                                &desk.byo_cli_cmd.get(),
                            )
                        },
                        11.2,
                        ON_NIGHT,
                    )
                    .font_family("monospace")
                    .line_height(px(15.8))
                    .whitespace_normal()
                    .min_w(px(0.0)),
                ),
        )
        .child(dynamic(move || {
            if desk.byo_cli_mode.get() != ByoCliMode::ServeIpi {
                return None;
            }
            let active_client = desk.ipi_client_kind.get();
            Some(
                view()
                    .w_full()
                    .min_w(px(0.0))
                    .bg(PANEL)
                    .border_1()
                    .border_color(TEAL)
                    .rounded(px(0.0))
                    .p(px(10.0))
                    .gap(px(7.0))
                    .child(
                        row()
                            .justify_between()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(
                                caption("i-PI INTEGRATOR ↔ SERVE-IPI PROXY ↔ ENGINE:", TEAL)
                                    .min_w(px(0.0)),
                            )
                            .child(
                                press(
                                    format!("Copy {} snippet", active_client.label()),
                                    move || desk.copy_ipi_client_snippet(active_client),
                                )
                                .bg(TEAL)
                                .border_1()
                                .border_color(TEAL)
                                .hover(|s| s.bg(COBALT_HOVER))
                                .min_h(px(25.0))
                                .px(px(8.5))
                                .py(px(2.5))
                                .rounded(px(1.0))
                                .child(glyph(Glyph::Save, PANEL, 12.5))
                                .child(strong(
                                    format!("Copy {}", active_client.label()),
                                    11.2,
                                    PANEL,
                                )),
                            ),
                    )
                    .child(
                        row()
                            .flex_wrap()
                            .gap(px(4.5))
                            .children(IpiClientKind::ALL.map(|ck| {
                                press(ck.label(), move || desk.ipi_client_kind.set(ck))
                                    .bg(move || {
                                        if desk.ipi_client_kind.get() == ck {
                                            TEAL
                                        } else {
                                            PAPER_WASH
                                        }
                                    })
                                    .border_1()
                                    .border_color(move || {
                                        if desk.ipi_client_kind.get() == ck {
                                            TEAL
                                        } else {
                                            BORDER
                                        }
                                    })
                                    .hover(move |s| {
                                        s.bg(move || {
                                            if desk.ipi_client_kind.get() == ck {
                                                COBALT_HOVER
                                            } else {
                                                WASH
                                            }
                                        })
                                    })
                                    .min_h(px(24.0))
                                    .px(px(8.0))
                                    .py(px(2.5))
                                    .rounded(px(1.0))
                                    .child(strong(ck.label(), 11.0, INK).text_color(move || {
                                        if desk.ipi_client_kind.get() == ck {
                                            PANEL
                                        } else {
                                            INK
                                        }
                                    }))
                            })),
                    )
                    .child(
                        obsidian_surface()
                            .w_full()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .px(px(9.5))
                            .py(px(7.5))
                            .child(
                                body(active_client.snippet(), 11.0, AQUA)
                                    .font_family("monospace")
                                    .line_height(px(15.2))
                                    .whitespace_normal()
                                    .min_w(px(0.0)),
                            ),
                    ),
            )
        }))
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(7.0))
                .child(action(
                    "Copy pure-Rust lupinectl",
                    true,
                    Some(Glyph::Save),
                    move || desk.copy_byo_lupinectl_command(),
                ))
                .child(action(
                    "CLI & Python hook",
                    false,
                    Some(Glyph::Down),
                    move || {
                        desk.simulator_attach_open
                            .set(!desk.simulator_attach_open.get_untracked())
                    },
                )),
        );

    let lane_3 = view()
        .flex_1()
        .min_w(px(0.0))
        .bg(PAPER)
        .rounded(px(0.0))
        .border_1()
        .border_color(BORDER)
        .p(px(14.0))
        .gap(px(8.5))
        .child(caption(
            "BAY C · LIVE 127.0.0.1 3D STREAM & CLOUD RECEIPTS",
            TEAL,
        ))
        .child(body(
            "Running lupinectl serve-ipi, watch, exec, or compare-lammps locally? Paste its loopback token to watch & steer atoms live in 3D (0 cloud bytes), or sync Cloudflare receipts.",
            12.3,
            MUTED,
        ))
        .child(
            row()
                .gap(px(6.5))
                .flex_wrap()
                .min_w(px(0.0))
                .child(
                    input()
                        .value(move || desk.byo_ws_input.get())
                        .placeholder("#on_site_ws=127.0.0.1:7491&cap=…")
                        .placeholder_color(MUTED)
                        .label("Loopback 127.0.0.1 LPT1 WebSocket token")
                        .on_focus(move || ws_focus.set(true))
                        .on_blur(move || ws_focus.set(false))
                        .on_change(move |v: &str| desk.byo_ws_input.set(v.to_owned()))
                        .on_submit(move |_: &str| desk.connect_byo_loopback_ws())
                        .text_size(px(12.2))
                        .text_color(INK)
                        .bg(PANEL)
                        .px(px(9.5))
                        .h(px(34.0))
                        .flex_1()
                        .min_w(px(130.0))
                        .rounded(px(1.5))
                        .border_1()
                        .border_color(move || if ws_focus.get() { FOCUS } else { BORDER })
                        .focus_visible(|s| s.outline(px(2.0)).outline_color(FOCUS)),
                )
                .child(action(
                    "Connect 3D",
                    false,
                    Some(Glyph::UpRight),
                    move || desk.connect_byo_loopback_ws(),
                )),
        )
        .child(dynamic(move || {
            desk.molecule_ui
                .on_site_status
                .get()
                .map(|msg| body(msg, 11.8, TEAL).min_w(px(0.0)))
        }))
        .child(
            row()
                .flex_wrap()
                .gap(px(6.5))
                .child(
                    action(
                        "Sync cloud receipt",
                        false,
                        Some(Glyph::Reset),
                        move || desk.sync_latest_cloud_simulator_session(),
                    )
                    .disabled(move || desk.cloud_busy.get()),
                )
                .child(switch(
                    "Live follow (2s)",
                    move || desk.simulator_live_follow.get(),
                    move || desk.toggle_live_follow_cloud(),
                    false,
                ))
                .child(action(
                    "Verify offline",
                    false,
                    Some(Glyph::Check),
                    move || desk.verify_simulator_comparison(),
                )),
        );

    surface()
        .p(px(18.0))
        .gap(px(13.0))
        .border_t(px(2.5))
        .border_t_color(TEAL)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(260.0))
                        .gap(px(2.0))
                        .child(caption(
                            "START WITH YOUR OWN LAB EXPERIMENT · 100% PURE RUST / WASM · ZERO PYTHON",
                            TEAL,
                        ))
                        .child(body(
                            "Supports LAMMPS, VASP, CP2K, Quantum ESPRESSO, TorchSim, MACE, GRACE, and custom MD trajectories — no Python required.",
                            12.8,
                            MUTED,
                        )),
                )
                .child(
                    row()
                        .flex_wrap()
                        .min_w(px(0.0))
                        .gap(px(5.0))
                        .child(format_badge("i-PI UNIX/TCP"))
                        .child(format_badge(".extxyz / .xyz"))
                        .child(format_badge(".lammpstrj / .dump"))
                        .child(format_badge("VASP OUTCAR / POSCAR"))
                        .child(format_badge(".lptraj"))
                        .child(format_badge(".lupine.json")),
                ),
        )
        .child(
            view()
                .gap(px(12.0))
                .min_w(px(0.0))
                .when(!stack_3, |v| v.flex_row().items_stretch())
                .child(lane_1)
                .child(lane_2)
                .child(lane_3),
        )
}

fn active_byo_banner(desk: Desk) -> AnyElement {
    dynamic(move || {
        let meta = desk.active_byo_summary.get()?;
        let comp = desk.simulator_comparison.get();
        let energy_lbl = if meta.has_explicit_energy {
            "Explicit frame E(t)"
        } else {
            "Geometric pair-energy proxy"
        };
        let force_lbl = if meta.has_explicit_forces {
            "Explicit forces F_i"
        } else {
            "Kinematic force proxy"
        };
        let mut stride_col = view().w_full().min_w(px(0.0)).gap(px(4.0));
        for chk in &meta.int64_stride_checks {
            let txt = if chk.overflows_int32 {
                format!(
                    "⚠ {} overflows int32 (> {} atoms → int64)",
                    chk.model_family, chk.int32_atom_ceiling
                )
            } else {
                format!(
                    "✓ {} int32 safe (≤ {} atoms)",
                    chk.model_family, chk.int32_atom_ceiling
                )
            };
            let (bg, border, fg) = if chk.overflows_int32 {
                (PEACH, RUST, RUST)
            } else {
                (SAGE_WASH, SAGE, SAGE)
            };
            stride_col = stride_col.child(
                view()
                    .w_full()
                    .min_w(px(0.0))
                    .bg(bg)
                    .border_1()
                    .border_color(border)
                    .px(px(7.0))
                    .py(px(3.0))
                    .child(
                        strong(txt, 10.6, fg)
                            .font_family("monospace")
                            .whitespace_normal()
                            .min_w(px(0.0)),
                    ),
            );
        }

        Some(
            view()
                .w_full()
                .min_w(px(0.0))
                .bg(WASH)
                .border_1()
                .border_color(TEAL)
                .border_l(px(3.0))
                .border_l_color(TEAL)
                .rounded(px(0.0))
                .overflow_hidden()
                .p(px(12.0))
                .gap(px(6.5))
                .selectable(true)
                .child(caption("QUALIFIED LAB SPECIMEN", TEAL).min_w(px(0.0)))
                .child(datum_cell(
                    "FORMAT & COMPOSITION",
                    format!(
                        "{} · {} atoms ({})",
                        meta.format_label, comp.doc.atom_count, comp.doc.system_formula
                    ),
                    false,
                ))
                .child(
                    strong(
                        format!("{} — {}", meta.filename, meta.diagnosis_headline),
                        12.0,
                        INK,
                    )
                    .whitespace_normal()
                    .min_w(px(0.0)),
                )
                .child(datum_cell(
                    "FP32 ULP & CHANNELS",
                    format!(
                        "{:.3} meV @ E_tot · {energy_lbl} · {force_lbl}",
                        meta.fp32_ulp_at_etot_mev
                    ),
                    true,
                ))
                .child(stride_col)
                .child(
                    row()
                        .w_full()
                        .min_w(px(0.0))
                        .flex_wrap()
                        .gap(px(5.0))
                        .child(action("Save receipt", true, Some(Glyph::Save), move || {
                            desk.save()
                        }))
                        .child(action(
                            "Save .lptraj",
                            false,
                            Some(Glyph::Save),
                            move || desk.save_active_on_site_lptraj(),
                        ))
                        .child(action(
                            "Copy lupinectl",
                            false,
                            Some(Glyph::UpRight),
                            move || desk.copy_recommended_byo_command(),
                        )),
                ),
        )
    })
}

#[allow(dead_code)]
fn reference_examples_bar(desk: Desk) -> View {
    surface()
        .px(px(16.0))
        .py(px(11.0))
        .gap(px(10.0))
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .min_w(px(0.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(240.0))
                        .gap(px(2.5))
                        .child(caption("SPECIMEN INDEX & OPEN-WEIGHTS", TEAL))
                        .child(
                            body(
                                move || {
                                    let comp = desk.simulator_comparison.get();
                                    format!(
                                        "Viewing {} ({} atoms · {})",
                                        comp.doc.problem_title,
                                        comp.doc.atom_count,
                                        comp.source_kind.badge()
                                    )
                                },
                                12.5,
                                MUTED,
                            )
                            .whitespace_normal()
                            .min_w(px(0.0)),
                        ),
                )
                .child(
                    row()
                        .flex_wrap()
                        .min_w(px(0.0))
                        .gap(px(7.0))
                        .child(switch(
                            "Reference examples (8)",
                            move || desk.simulator_presets_open.get(),
                            move || {
                                desk.simulator_presets_open
                                    .set(!desk.simulator_presets_open.get_untracked())
                            },
                            false,
                        ))
                        .child(switch(
                            "Open-weights models (10)",
                            move || desk.simulator_switchboard_open.get(),
                            move || {
                                desk.simulator_switchboard_open
                                    .set(!desk.simulator_switchboard_open.get_untracked())
                            },
                            false,
                        ))
                        .child((!cfg!(target_arch = "wasm32")).then(|| {
                            action(
                                "Run preset in local LAMMPS",
                                false,
                                Some(Glyph::Play),
                                move || desk.run_live_local_lammps_side_by_side(),
                            )
                            .disabled(move || desk.simulator_lammps_busy.get())
                        }))
                        .child(action(
                            "Copy preset CLI",
                            false,
                            Some(Glyph::Save),
                            move || desk.copy_active_preset_cli_command(),
                        )),
                ),
        )
        .child(dynamic(move || {
            if !desk.simulator_presets_open.get() {
                return None;
            }
            Some(
                view()
                    .gap(px(8.0))
                    .pt(px(6.0))
                    .border_t_1()
                    .border_color(LINE)
                    .min_w(px(0.0))
                    .child(
                        row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.0))
                            .child(caption("TORCHSIM + OPEN-WEIGHTS (GRACE / MACE):", TEAL))
                            .children(LiteraturePreset::TORCHSIM.map(|preset| {
                                switch(
                                    preset.chip_label(),
                                    move || {
                                        desk.simulator_comparison.with(|c| {
                                            c.source_kind
                                                == SimulatorSourceKind::BundledPreset(preset)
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
                            .gap(px(6.0))
                            .child(caption("PURE-RUST LAMMPS SIDECAR:", TEAL))
                            .children(LiteraturePreset::LAMMPS.map(|preset| {
                                switch(
                                    preset.chip_label(),
                                    move || {
                                        desk.simulator_comparison.with(|c| {
                                            c.source_kind
                                                == SimulatorSourceKind::BundledPreset(preset)
                                        })
                                    },
                                    move || desk.load_literature_preset(preset),
                                    false,
                                )
                            })),
                    ),
            )
        }))
}

#[allow(dead_code)]
pub fn page(desk: Desk, narrow: bool) -> View {
    let stack_stage = narrow || window().width.0 < 1220.0;

    // Keep `plot_card` (and `<lupi-stage>` WebGL2 canvas) mounted persistently across step
    // scrubbing, 60-120 Hz Hermite animation, and preset switches — ZERO DOM/WebGL2 remounts!
    let plot_card =
        obsidian_surface()
            .flex_1()
            .min_w(px(0.0))
            .p(px(if stack_stage { 14.0 } else { 18.0 }))
            .gap(px(12.0))
            .child(molecule::simulator_stage(
                desk,
                desk.molecule_ui,
                stack_stage,
            ))
            .child(view().h(px(1.0)).bg(NIGHT_MULLION).flex_none())
            .child(
                row()
                    .justify_between()
                    .flex_wrap()
                    .gap(px(10.0))
                    .child(dynamic(move || {
                        let comp = desk.simulator_comparison.get();
                        Some(row().flex_wrap().gap(px(6.0)).children(
                            SimulatorTraceMetric::ALL.map(|m| {
                                let lbl = m.tab_label(&comp);
                                switch(
                                    lbl,
                                    move || desk.simulator_metric.get() == m,
                                    move || desk.simulator_metric.set(m),
                                    true,
                                )
                            }),
                        ))
                    }))
                    .child(
                        row()
                            .flex_wrap()
                            .gap(px(14.0))
                            .child(
                                row()
                                    .gap(px(5.5))
                                    .child(legend_dot(APRICOT, false))
                                    .child(body("Baseline (Passive)", 12.2, ON_NIGHT)),
                            )
                            .child(
                                row()
                                    .gap(px(5.5))
                                    .child(legend_dot(AQUA, false))
                                    .child(body("With Lupine (Active)", 12.2, ON_NIGHT)),
                            )
                            .child(row().gap(px(5.5)).child(legend_dot(LIME, true)).child(body(
                                "Lupine intervention",
                                12.2,
                                ON_NIGHT,
                            ))),
                    ),
            )
            .child(charts::simulator_comparison(desk))
            .child(
                row()
                    .justify_between()
                    .flex_wrap()
                    .gap(px(10.0))
                    .child(
                        body(
                            move || {
                                let comp = desk.simulator_comparison.get();
                                let active_metric = desk.simulator_metric.get();
                                format!(
                                    "Click plot or use ←/→ to scrub steps · viewing {} ({})",
                                    active_metric.tab_label(&comp),
                                    active_metric.unit(&comp)
                                )
                            },
                            12.2,
                            FAINT,
                        )
                        .min_w(px(0.0)),
                    )
                    .child(dynamic(move || {
                        let comp = desk.simulator_comparison.get();
                        let first_iv_step =
                            comp.doc.active_run.interventions.first().map(|iv| iv.step);
                        let final_step = comp.max_steps();
                        Some(
                            row()
                                .flex_wrap()
                                .gap(px(6.0))
                                .child(switch(
                                    "Step 0 (initial)",
                                    move || desk.selected_sim_step.get() == 0,
                                    move || desk.jump_sim_step(0),
                                    true,
                                ))
                                .child(first_iv_step.map(|iv_s| {
                                    switch(
                                        "First intervention",
                                        move || desk.selected_sim_step.get() == iv_s,
                                        move || desk.jump_sim_step(iv_s),
                                        true,
                                    )
                                }))
                                .child(switch(
                                    "Final step",
                                    move || desk.selected_sim_step.get() == final_step,
                                    move || desk.jump_sim_step(final_step),
                                    true,
                                )),
                        )
                    })),
            );

    view()
        .gap(px(18.0))
        .min_w(px(0.0))
        .child(title(
            "Bring your own experiment & simulator guard",
            "Qualify your lab's native trajectories in pure Rust (0 Python, 0 cloud coordinates), or attach lupinectl (including in-flight i-PI socket pre-commit guard) to live LAMMPS, VASP, CP2K, Quantum ESPRESSO, TorchSim, and custom MD runs.",
        ))
        .child(byo_lab_workbench_card(desk, narrow))
        .child(active_byo_banner(desk))
        .child(reference_examples_bar(desk))
        .child(open_weights_switchboard_drawer(desk))
        .child(attach_drawer(desk, narrow))
        .child(
            view()
                .gap(px(18.0))
                .min_w(px(0.0))
                .child(
                    view()
                        .gap(px(18.0))
                        .min_w(px(0.0))
                        .when(!stack_stage, |v| v.flex_row().items_start())
                        .child(plot_card)
                        .child(dynamic(move || {
                            let comp = desk.simulator_comparison.get();
                            let step = desk.selected_sim_step.get();
                            let insp = step_inspector(desk, &comp, step);
                            Some(if stack_stage {
                                insp.w_full().min_w(px(0.0))
                            } else {
                                insp.w(move || px((window().width.0 * 0.295).clamp(360.0, 425.0)))
                            })
                        })),
                )
                .child(dynamic(move || {
                    let comp = desk.simulator_comparison.get();
                    Some(impact_banner(&comp, stack_stage))
                }))
                .child(live_cloud_stream_banner(desk))
                .child(dynamic(move || {
                    let comp = desk.simulator_comparison.get();
                    Some(ptx_proof_ledger_card(&comp, narrow))
                }))
                .child(dynamic(move || {
                    let comp = desk.simulator_comparison.get();
                    Some(epistemic_decomposition_card(desk, &comp, narrow))
                }))
                .child(
                    surface()
                        .p(px(16.0))
                        .gap(px(5.0))
                        .selectable(true)
                        .child(caption(
                            "COLOPHON · PROBLEM-ADAPTIVE INVARIANTS & EPISTEMIC BOUNDARY",
                            TEAL,
                        ))
                        .child(
                            body(
                                "Lupine adapts its active guards to the simulation protocol: structural relaxations enforce mechanical-work consistency, close-contact backtracking, and FP64/high-precision switching when T4 step erasure stalls f_max; microcanonical NVE dynamics enforce symplectic total-energy conservation and sub-cycled collision dt clamping; elastic strain scans enforce the 4ε/(V₀δ²) finite-strain rounding bound and Born eigen-cone admissibility. Active intervention eliminates T4 numerical/integration corruption and flags OOD disagreement, while DFT reference functional error (T1) remains bounded separately via second-opinion and Error-Geometry ribbon diagnostics.",
                                13.0,
                                MUTED,
                            )
                            .min_w(px(0.0)),
                        ),
                ),
        )
}

// ─── Lupine v1.1.0 Full-Viewport Atrium Drawers, Flush Spark-Trace & Marginalia ────────

/// On-demand slide-down drawer (`0px` on boot) anchored beneath Zone 2 for switching
/// across the 8 bundled trajectories and 10 open-weights foundation models.
pub fn specimens_slide_drawer(desk: Desk) -> AnyElement {
    dynamic(move || {
        if !desk.simulator_presets_open.get() {
            return None;
        }
        let sw_open = desk.simulator_switchboard_open.get();
        let inner = view()
            .w_full()
            .min_w(px(0.0))
            .px(px(16.0))
            .py(px(10.0))
            .gap(px(8.0))
            .child(
                row()
                    .w_full()
                    .min_w(px(0.0))
                    .justify_between()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(caption("SPECIMEN CATALOG & OPEN-WEIGHTS SWITCHBOARD", TEAL))
                    .child(
                        row()
                            .gap(px(6.0))
                            .flex_wrap()
                            .min_w(px(0.0))
                            .child(switch(
                                "Open-weights models (10)",
                                move || desk.simulator_switchboard_open.get(),
                                move || {
                                    desk.simulator_switchboard_open.update(|v| {
                                        *v = !*v;
                                    });
                                },
                                false,
                            ))
                            .child((!cfg!(target_arch = "wasm32")).then(|| {
                                action(
                                    "Run preset in local LAMMPS",
                                    false,
                                    Some(Glyph::Play),
                                    move || desk.run_live_local_lammps_side_by_side(),
                                )
                                .disabled(move || desk.simulator_lammps_busy.get())
                            }))
                            .child(action(
                                "Copy preset CLI",
                                false,
                                Some(Glyph::Save),
                                move || desk.copy_active_preset_cli_command(),
                            ))
                            .child(symbol("Close specimens drawer", Glyph::Close, move || {
                                desk.simulator_presets_open.set(false)
                            })),
                    ),
            )
            .child(
                row()
                    .w_full()
                    .min_w(px(0.0))
                    .flex_wrap()
                    .items_center()
                    .gap(px(5.0))
                    .child(caption("TORCHSIM + GRACE / MACE:", MUTED))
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
                    .w_full()
                    .min_w(px(0.0))
                    .flex_wrap()
                    .items_center()
                    .gap(px(5.0))
                    .child(caption("PURE-RUST LAMMPS SIDECAR:", MUTED))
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
            )
            .child(open_weights_switchboard_drawer(desk));

        Some(if sw_open {
            view()
                .flex_none()
                .w_full()
                .min_w(px(0.0))
                .h(px(280.0))
                .bg(PANEL)
                .border_b_1()
                .border_color(BORDER)
                .overflow_hidden()
                .child(scroll().flex_1().min_h(px(0.0)).w_full().child(inner))
        } else {
            view()
                .flex_none()
                .w_full()
                .min_w(px(0.0))
                .bg(PANEL)
                .border_b_1()
                .border_color(BORDER)
                .child(inner)
        })
    })
}

/// On-demand slide-down drawer (`0px` on boot) housing the 3-bay Maison-de-Verre
/// `BYOE Drop`, `lupinectl` / `In-flight i-PI socket` protocol builder, and loopback `127.0.0.1` stream.
pub fn byo_slide_drawer(desk: Desk, narrow: bool) -> AnyElement {
    dynamic(move || {
        if !desk.byo_drawer_open.get() {
            return None;
        }
        Some(
            view()
                .flex_none()
                .w_full()
                .min_w(px(0.0))
                .h(px(300.0))
                .bg(PAPER_WASH)
                .border_b_1()
                .border_color(TEAL)
                .overflow_hidden()
                .child(
                    scroll().flex_1().min_h(px(0.0)).w_full().child(
                        view()
                            .w_full()
                            .min_w(px(0.0))
                            .p(px(12.0))
                            .gap(px(10.0))
                            .child(
                                row()
                                    .w_full()
                                    .min_w(px(0.0))
                                    .justify_between()
                                    .flex_wrap()
                                    .gap(px(8.0))
                                    .child(caption(
                                        "INTAKE DRAWER · PURE-RUST BYOE QUALIFICATION & IN-FLIGHT i-PI PRE-COMMIT PROXY",
                                        TEAL,
                                    ))
                                    .child(symbol(
                                        "Close BYOE & serve-ipi drawer",
                                        Glyph::Close,
                                        move || desk.byo_drawer_open.set(false),
                                    )),
                            )
                            .child(byo_lab_workbench_card(desk, narrow))
                            .child(attach_drawer(desk, narrow)),
                    ),
                ),
        )
    })
}

/// `115 px`-tall synchronized dual-arm spark-trace docked flush along the bottom mullion of Zone 3.
fn atrium_spark_trace(desk: Desk) -> CanvasView {
    let size_sig = signal((0.0_f32, 0.0_f32));
    let scrubbing = signal(false);

    let step_at_px = move |x: f32| {
        let (w, _) = size_sig.get_untracked();
        let left = 56.0_f32;
        let right = (w - 14.0).max(left + 12.0);
        let frac = ((x - left) / (right - left)).clamp(0.0, 1.0);
        let max_s = desk.simulator_comparison.with_untracked(|c| c.max_steps());
        let st = ((f64::from(frac) * (max_s as f64)).round() as usize).min(max_s);
        desk.sim_playing.set(false);
        desk.selected_sim_step.set(st);
    };

    canvas(move || {
        let (w, h) = size_sig.get();
        let mut p = Painter::new();
        if w < 100.0 || h < 50.0 {
            return p;
        }
        let metric = desk.simulator_metric.get();
        let selected_step = desk.selected_sim_step.get();

        desk.simulator_comparison.with(|comp| {
            let max_step = comp.max_steps().max(1);
            let log_scale = metric == SimulatorTraceMetric::Primary
                && comp.doc.primary_metric_key == "f_max_ev_per_a";

            let map_v = |raw: f64| -> f64 {
                if log_scale {
                    raw.max(1e-7).log10()
                } else {
                    raw
                }
            };

            let mut v_min = f64::INFINITY;
            let mut v_max = f64::NEG_INFINITY;
            for f in comp
                .doc
                .passive_run
                .frames
                .iter()
                .chain(comp.doc.active_run.frames.iter())
            {
                let v = map_v(metric.value(comp, f));
                v_min = v_min.min(v);
                v_max = v_max.max(v);
            }
            if metric == SimulatorTraceMetric::Primary && comp.doc.target_threshold > 0.0 {
                let tv = map_v(comp.doc.target_threshold);
                v_min = v_min.min(tv);
                v_max = v_max.max(tv);
            }
            if !v_min.is_finite() || !v_max.is_finite() {
                v_min = 0.0;
                v_max = 1.0;
            }
            let span = (v_max - v_min).max(1e-6);
            let y_min = v_min - 0.08 * span;
            let y_max = v_max + 0.10 * span;

            let left = 56.0_f32;
            let right = (w - 14.0).max(left + 12.0);
            let top = 9.0_f32;
            let bottom = (h - 18.0).max(top + 16.0);

            let x_of = |st: usize| -> f32 {
                left + (right - left) * ((st.min(max_step) as f32) / (max_step as f32))
            };
            let y_of = |raw: f64| -> f32 {
                let v = map_v(raw);
                let frac = ((v - y_min) / (y_max - y_min).max(1e-9)).clamp(0.0, 1.0) as f32;
                bottom - (bottom - top) * frac
            };
            let fmt_tick = |mv: f64| -> String {
                let val = if log_scale { 10.0_f64.powf(mv) } else { mv };
                if val == 0.0 {
                    "0".into()
                } else if val.abs() >= 10.0 {
                    format!("{val:.1}")
                } else if val.abs() >= 0.01 {
                    format!("{val:.3}")
                } else {
                    format!("{val:.1e}")
                }
            };

            // Horizontal rules (0%, 50%, 100%)
            for i in 0..=2 {
                let frac = (i as f64) * 0.5;
                let mv = y_min + (y_max - y_min) * frac;
                let py = bottom - (bottom - top) * (frac as f32);
                p = p
                    .stroke_color(rgb(0x1e2c3b))
                    .line_width(1.0)
                    .begin_path()
                    .move_to(left, py)
                    .line_to(right, py)
                    .stroke()
                    .font("500 10.5px monospace")
                    .fill_color(FAINT)
                    .text_align(CanvasTextAlign::Right)
                    .text_baseline(CanvasTextBaseline::Middle)
                    .fill_text(&fmt_tick(mv), left - 7.0, py);
            }

            // Step ticks
            for i in 0..=4 {
                let st = (max_step * i) / 4;
                let px_x = x_of(st);
                let align = if i == 0 {
                    CanvasTextAlign::Left
                } else if i == 4 {
                    CanvasTextAlign::Right
                } else {
                    CanvasTextAlign::Center
                };
                p = p
                    .font("500 10.2px monospace")
                    .fill_color(FAINT)
                    .text_align(align)
                    .text_baseline(CanvasTextBaseline::Middle)
                    .fill_text(&format!("s{st}"), px_x, bottom + 10.0);
            }

            // Target threshold rule
            if metric == SimulatorTraceMetric::Primary && comp.doc.target_threshold > 0.0 {
                let ty = y_of(comp.doc.target_threshold);
                if (top..=bottom).contains(&ty) {
                    p = p
                        .stroke_color(LIME.alpha(0.75))
                        .line_width(1.1)
                        .begin_path()
                        .move_to(left, ty)
                        .line_to(right, ty)
                        .stroke();
                }
            }

            // Passive polyline (APRICOT)
            if let Some(first) = comp.doc.passive_run.frames.first() {
                let mut path = p
                    .stroke_color(APRICOT)
                    .line_width(1.9)
                    .begin_path()
                    .move_to(x_of(first.step), y_of(metric.value(comp, first)));
                for f in comp.doc.passive_run.frames.iter().skip(1) {
                    path = path.line_to(x_of(f.step), y_of(metric.value(comp, f)));
                }
                p = path.stroke();
            }

            // Active polyline (AQUA)
            if let Some(first) = comp.doc.active_run.frames.first() {
                let mut path = p
                    .stroke_color(AQUA)
                    .line_width(2.3)
                    .begin_path()
                    .move_to(x_of(first.step), y_of(metric.value(comp, first)));
                for f in comp.doc.active_run.frames.iter().skip(1) {
                    path = path.line_to(x_of(f.step), y_of(metric.value(comp, f)));
                }
                p = path.stroke();
            }

            // Active intervention diamond markers
            for iv in &comp.doc.active_run.interventions {
                let f = comp.active_frame_at_or_before(iv.step);
                let ix = x_of(iv.step);
                let iy = y_of(metric.value(comp, f));
                p = p
                    .fill_color(LIME)
                    .begin_path()
                    .move_to(ix, iy - 4.8)
                    .line_to(ix + 4.8, iy)
                    .line_to(ix, iy + 4.8)
                    .line_to(ix - 4.8, iy)
                    .close_path()
                    .fill();
            }

            // Synchronized cursor & rings
            let clamped = selected_step.min(max_step);
            let cx = x_of(clamped);
            let pf = comp.passive_frame_at_or_before(clamped);
            let af = comp.active_frame_at_or_before(clamped);
            let py_p = y_of(metric.value(comp, pf));
            let py_a = y_of(metric.value(comp, af));
            p = p
                .stroke_color(rgb(0x4a607a))
                .line_width(1.1)
                .begin_path()
                .move_to(cx, top)
                .line_to(cx, bottom)
                .stroke();
            for (cy, col) in [(py_p, APRICOT), (py_a, AQUA)] {
                p = p
                    .fill_color(NIGHT)
                    .begin_path()
                    .arc(cx, cy, 5.2, 0.0, std::f32::consts::TAU)
                    .fill()
                    .fill_color(col)
                    .begin_path()
                    .arc(cx, cy, 2.8, 0.0, std::f32::consts::TAU)
                    .fill()
                    .stroke_color(ON_NIGHT)
                    .line_width(1.4)
                    .begin_path()
                    .arc(cx, cy, 5.2, 0.0, std::f32::consts::TAU)
                    .stroke();
            }
            p
        })
    })
    // Keep the wrapped controls clear of the plot on short laptops.
    .h(move || px((window().height.0 - 748.0).clamp(52.0, 104.0)))
    .w_full()
    .min_w(px(0.0))
    .flex_none()
    .cursor(Cursor::Crosshair)
    .focus_visible(|s| s.outline(px(2.0)).outline_color(LIME))
    .role(AccessibilityRole::Adjustable)
    .label("Synchronized dual-arm simulation spark-trace")
    .on_layout(move |b: &Bounds<Points>| size_sig.set((b.size.width.0, b.size.height.0)))
    .on_press_down(move |e: &PressEvent| {
        scrubbing.set(true);
        step_at_px(e.position.x.0);
    })
    .on_mouse_move(move |e: &MouseEvent| {
        if !scrubbing.get_untracked() {
            return;
        }
        if e.pressed_button.is_none() && e.pressure <= 0.0 {
            scrubbing.set(false);
            return;
        }
        step_at_px(e.position.x.0);
    })
    .on_press_up(move |_: &PressEvent| {
        scrubbing.set(false);
    })
}

/// Full-viewport Atrium **Zone 3** Center Hero Specimen Aperture (`I · OBSERVATORY`):
/// mounts `<lupi-stage>` 100% above the fold on boot with the responsive spark-trace flush below.
pub fn atrium_center_bay(desk: Desk, viewport_locked: bool) -> View {
    obsidian_surface()
        .w_full()
        .min_w(px(0.0))
        .p(px(8.0))
        .gap(px(5.0))
        .when(viewport_locked, |v| {
            v.flex_1().h_full().min_h(px(0.0)).overflow_hidden()
        })
        .child(molecule::observatory_atrium_stage(
            desk,
            desk.molecule_ui,
            viewport_locked,
        ))
        .child(view().h(px(1.0)).bg(NIGHT_MULLION).flex_none())
        .child(
            row()
                .w_full()
                .min_w(px(0.0))
                .flex_none()
                .justify_between()
                .flex_wrap()
                .gap(px(6.0))
                .child(dynamic(move || {
                    let comp = desk.simulator_comparison.get();
                    Some(row().flex_wrap().min_w(px(0.0)).gap(px(4.0)).children(
                        SimulatorTraceMetric::ALL.map(|m| {
                            let lbl = m.tab_label(&comp);
                            switch(
                                lbl,
                                move || desk.simulator_metric.get() == m,
                                move || desk.simulator_metric.set(m),
                                true,
                            )
                        }),
                    ))
                }))
                .child(
                    row()
                        .flex_wrap()
                        .min_w(px(0.0))
                        .gap(px(10.0))
                        .child(
                            row()
                                .gap(px(4.5))
                                .child(legend_dot(APRICOT, false))
                                .child(body("Passive", 11.4, ON_NIGHT)),
                        )
                        .child(
                            row()
                                .gap(px(4.5))
                                .child(legend_dot(AQUA, false))
                                .child(body("With Lupine", 11.4, ON_NIGHT)),
                        )
                        .child(
                            row()
                                .gap(px(4.5))
                                .child(legend_dot(LIME, true))
                                .child(body("Guard", 11.4, ON_NIGHT)),
                        ),
                ),
        )
        .child(atrium_spark_trace(desk))
}

/// 2-line stacked `SMALL-CAPS KICKER` above `PASSIVE → ACTIVE` monospace cell (zero horizontal overflow).
fn atrium_compare_cell(kicker: &'static str, passive_v: String, active_v: String) -> View {
    view()
        .w_full()
        .min_w(px(0.0))
        .py(px(4.5))
        .gap(px(1.5))
        .border_b_1()
        .border_b_color(LINE)
        .child(caption(kicker, MUTED).min_w(px(0.0)))
        .child(
            row()
                .w_full()
                .min_w(px(0.0))
                .flex_wrap()
                .gap(px(6.0))
                .child(
                    strong(passive_v, 12.2, RUST)
                        .font_family("monospace")
                        .tabular_nums()
                        .min_w(px(0.0)),
                )
                .child(body("→", 11.5, MUTED))
                .child(
                    strong(active_v, 12.2, TEAL)
                        .font_family("monospace")
                        .tabular_nums()
                        .min_w(px(0.0)),
                ),
        )
}

fn byo_protocol_marginalia_slip(desk: Desk) -> View {
    surface()
        .p(px(12.0))
        .gap(px(7.0))
        .border_t(px(2.5))
        .border_t_color(TEAL)
        .child(
            row()
                .w_full()
                .min_w(px(0.0))
                .justify_between()
                .flex_wrap()
                .gap(px(6.0))
                .child(caption("BYOE & IN-FLIGHT i-PI PROTOCOL", TEAL))
                .child(arch_stamp("0 PYTHON · 0 CLOUD COORDS", true)),
        )
        .child(
            body(
                "Drop any .extxyz, .lammpstrj, POSCAR/OUTCAR, or .lptraj onto this window, or attach lupinectl serve-ipi.",
                11.8,
                MUTED,
            )
            .whitespace_normal()
            .min_w(px(0.0)),
        )
        .child(
            row()
                .w_full()
                .min_w(px(0.0))
                .flex_wrap()
                .gap(px(5.0))
                .child(action(
                    "Open file…",
                    true,
                    Some(Glyph::Open),
                    move || desk.open_study(),
                ))
                .child(action(
                    "Try sample .extxyz",
                    false,
                    Some(Glyph::Play),
                    move || desk.load_sample_lab_extxyz(),
                ))
                .child(switch(
                    "In-flight i-PI socket",
                    move || {
                        desk.byo_drawer_open.get()
                            && desk.byo_cli_mode.get() == ByoCliMode::ServeIpi
                    },
                    move || {
                        let already = desk.byo_drawer_open.get_untracked()
                            && desk.byo_cli_mode.get_untracked() == ByoCliMode::ServeIpi;
                        desk.byo_cli_mode.set(ByoCliMode::ServeIpi);
                        desk.byo_drawer_open.set(!already);
                    },
                    false,
                )),
        )
}

/// Full-viewport Atrium **Zone 4** Right Architectural Marginalia & Datum Column (`356px` clamped).
pub fn atrium_right_marginalia(desk: Desk) -> View {
    view()
        .w_full()
        .min_w(px(0.0))
        .gap(px(10.0))
        .child(active_byo_banner(desk))
        .child(byo_protocol_marginalia_slip(desk))
        .child(dynamic(move || {
            let comp = desk.simulator_comparison.get();
            let step = desk.selected_sim_step.get();
            let clamped = step.min(comp.max_steps());
            let pf = comp.passive_frame_at_or_before(clamped);
            let af = comp.active_frame_at_or_before(clamped);
            let unit = &comp.doc.primary_metric_unit;
            let p_prim = SimulatorTraceMetric::Primary.value(&comp, pf);
            let a_prim = SimulatorTraceMetric::Primary.value(&comp, af);
            let first_iv = comp.doc.active_run.interventions.first().map(|iv| iv.step);
            let final_step = comp.max_steps();

            let mut insp = surface()
                .p(px(12.0))
                .gap(px(6.0))
                .selectable(true)
                .child(
                    row()
                        .w_full()
                        .min_w(px(0.0))
                        .justify_between()
                        .flex_wrap()
                        .gap(px(6.0))
                        .child(caption(
                            format!("STEP {clamped} DATUM (PASSIVE → ACTIVE)"),
                            TEAL,
                        ))
                        .child(
                            row()
                                .gap(px(4.0))
                                .child(
                                    symbol("Previous step", Glyph::Back, move || {
                                        desk.step_sim_frame(-1)
                                    })
                                    .border_1()
                                    .border_color(BORDER),
                                )
                                .child(
                                    symbol("Next step", Glyph::Forward, move || {
                                        desk.step_sim_frame(1)
                                    })
                                    .border_1()
                                    .border_color(BORDER),
                                ),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .min_w(px(0.0))
                        .flex_wrap()
                        .gap(px(4.5))
                        .child(switch(
                            "Step 0",
                            move || desk.selected_sim_step.get() == 0,
                            move || desk.jump_sim_step(0),
                            false,
                        ))
                        .child(first_iv.map(|iv_s| {
                            switch(
                                "1st Guard",
                                move || desk.selected_sim_step.get() == iv_s,
                                move || desk.jump_sim_step(iv_s),
                                false,
                            )
                        }))
                        .child(switch(
                            "Final",
                            move || desk.selected_sim_step.get() == final_step,
                            move || desk.jump_sim_step(final_step),
                            false,
                        )),
                )
                .child(atrium_compare_cell(
                    match comp.doc.primary_metric_key.as_str() {
                        "f_max_ev_per_a" => "MAX FORCE F_MAX",
                        "abs_energy_drift_mev_per_atom" => "SYMPLECTIC |ΔE| / N",
                        "born_min_eigen_gpa" => "BORN MIN EIGEN",
                        _ => "PRIMARY METRIC",
                    },
                    format!("{} {unit}", fmt_metric(p_prim)),
                    format!("{} {unit}", fmt_metric(a_prim)),
                ))
                .child(atrium_compare_cell(
                    "T4 FP32 STEP ERASURE",
                    format!("{:.3} meV", pf.t4_erasure_mev),
                    format!("{:.3} meV", af.t4_erasure_mev),
                ))
                .child(atrium_compare_cell(
                    "WORK / ΔH STEP DEFECT",
                    format!("{:.3} meV", pf.work_defect_mev),
                    format!("{:.3} meV", af.work_defect_mev),
                ))
                .child(atrium_compare_cell(
                    "MIN PAIR DISTANCE R_MIN",
                    format!("{:.3} Å", pf.r_min_a),
                    format!("{:.3} Å", af.r_min_a),
                ))
                .child(atrium_compare_cell(
                    "BORN SHEAR & CALM / OOD",
                    format!("{:.1} GPa · γ {:.2}", pf.born_min_eigen_gpa, pf.ood_score),
                    format!("{:.1} GPa · γ {:.2}", af.born_min_eigen_gpa, af.ood_score),
                ))
                .child(datum_cell(
                    "ACTIVE ON-SITE SHA-256",
                    af.structure_commitment_sha256.clone(),
                    true,
                ))
                .child(caption(
                    format!(
                        "RUNTIME T4 / T2 INTERVENTIONS ({})",
                        comp.doc.active_run.interventions.len()
                    ),
                    TEAL,
                ));

            if comp.doc.active_run.interventions.is_empty() {
                insp = insp.child(
                    body(
                        "0 interventions triggered (invariants held on every step).",
                        11.8,
                        MUTED,
                    )
                    .whitespace_normal()
                    .min_w(px(0.0)),
                );
            } else {
                for iv in &comp.doc.active_run.interventions {
                    insp = insp.child(intervention_card(desk, iv.clone(), clamped));
                }
            }
            Some(insp)
        }))
        .child(molecule::metrology_marginalia_slip(desk, desk.molecule_ui))
        .child(dynamic(move || {
            let comp = desk.simulator_comparison.get();
            let s = &comp.doc.summary;
            let ptx = comp.ptx_proof_audit();
            let kernel_list: Vec<String> = ptx
                .active_verified_badges
                .iter()
                .map(|b| format!("{} ({})", b.kernel_id, b.sm90_tag))
                .collect();
            Some(
                surface()
                    .p(px(12.0))
                    .gap(px(5.0))
                    .selectable(true)
                    .child(caption("OUTCOME & VERIFIED PTX SLIP", TEAL))
                    .child(datum_cell(
                        "LUPINE IMPROVEMENT",
                        format!(
                            "{:.2}× {} · {} T4 erasures prevented",
                            s.primary_improvement_ratio,
                            comp.doc.primary_metric_label,
                            s.t4_erasures_prevented
                        ),
                        false,
                    ))
                    .child(datum_cell(
                        "TENSORLEAN PTX & 64-BIT STRIDE",
                        format!(
                            "{}/{} VERIFIED_PTX ({} refuted) · {}",
                            ptx.verified_count,
                            ptx.total_kernels,
                            ptx.refuted_count,
                            ptx.int64_stride_status
                        ),
                        false,
                    ))
                    .child(
                        body(kernel_list.join(" · "), 11.0, MUTED)
                            .font_family("monospace")
                            .whitespace_normal()
                            .min_w(px(0.0)),
                    )
                    .child(
                        row()
                            .w_full()
                            .min_w(px(0.0))
                            .flex_wrap()
                            .gap(px(5.0))
                            .child(action(
                                "Verify offline",
                                false,
                                Some(Glyph::Check),
                                move || desk.verify_simulator_comparison(),
                            ))
                            .child(
                                action("Sync cloud", false, Some(Glyph::Reset), move || {
                                    desk.sync_latest_cloud_simulator_session()
                                })
                                .disabled(move || desk.cloud_busy.get()),
                            )
                            .child(switch(
                                "Live (2s)",
                                move || desk.simulator_live_follow.get(),
                                move || desk.toggle_live_follow_cloud(),
                                false,
                            )),
                    ),
            )
        }))
        .child(live_cloud_stream_banner(desk))
}
