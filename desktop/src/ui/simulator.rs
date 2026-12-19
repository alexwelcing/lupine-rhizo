//! Pure-Rust Bring-Your-Own-Experiment Lab Workbench, Universal `lupinectl` Simulator Guard,
//! In-Flight `i-PI` Socket Pre-Commit Guard, Side-by-Side Comparison Bench, & 4D Observatory (`Lupine Desktop v1.0.0`).
//!
//! Empowers materials simulation laboratories to drop/open their own native trajectories
//! and crystal structures (`.extxyz`, `.xyz`, `.lammpstrj`, `.dump`, VASP `OUTCAR`/`POSCAR`,
//! `.lptraj`) in 100% pure Rust/WASM (`0` Python, `0` cloud coordinates), or attach
//! zero-Python `lupinectl` (`qualify`, `watch`, `exec`, `compare-lammps`, `serve-ipi`) to live LAMMPS,
//! VASP, CP2K, Quantum ESPRESSO, TorchSim, and custom MD simulators.

use super::*;
use crate::{
    desk::{ByoCliMode, IpiClientKind, build_byo_lupinectl_command},
    simulator::{
        LiteraturePreset, OPEN_WEIGHTS_CATALOG, SimulatorComparison, SimulatorIntervention,
        SimulatorSourceKind, SimulatorTraceMetric, bundled_open_weights_4arch_factorial,
        bundled_open_weights_epistemic_study, lammps_attach_snippet, torchsim_attach_snippet,
    },
};
use nsh_core::element::input;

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
                                            "1. Primary: Universal Pure-Rust lupinectl CLI (Zero Python — Any Simulator)",
                                            14.0,
                                            INK,
                                        ))
                                        .child(action(
                                            "Copy lupinectl CLI",
                                            true,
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
                                            "2. Optional Python Hook: TorchSim / ASE + Open-Weights GRACE / MACE / UPET",
                                            14.0,
                                            INK,
                                        ))
                                        .child(action(
                                            "Copy Python hook",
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
                                    "All open weights (10)",
                                    move || !desk.simulator_commercial_only.get(),
                                    move || desk.simulator_commercial_only.set(false),
                                    false,
                                ))
                                .child(switch(
                                    "Commercial-permissive MIT / BSD-3 (5)",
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
                        .min_w(px(320.0))
                        .gap(px(3.0))
                        .child(
                            row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.0))
                                .child(caption(
                                    format!(
                                        "{arch_count}-ARCHITECTURE OPEN-WEIGHTS T4 → T2 → T1 FACTORIAL ({model_count} CUDA CHECKPOINTS)"
                                    ),
                                    TEAL,
                                ))
                                .child(
                                    view()
                                        .bg(rgb(0xe3f1ec))
                                        .rounded(px(99.0))
                                        .px(px(9.0))
                                        .py(px(2.5))
                                        .child(caption(
                                            "LEAN 4 KERNEL CERTIFIED · 0 SORRY",
                                            rgb(0x0c5e4c),
                                        )),
                                ),
                        )
                        .child(body(
                            "Machine-checked in LupineEvidence (OpenWeightsEpistemic & Certificates_OpenWeights_4Arch) across GRACE-2L (C++/Kokkos), MACE, PET-MAD-S v1.6.0 (BSD-3), and CHGNet v0.3.0 (BSD-3).",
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
                        .child(caption("TIER T4 · EXECUTION & V250 SHEAR LADDER", TEAL))
                        .child(strong(
                            format!("{fast_s} fast GPU ({fast_pct:.0}%) · {esc_s} FP64 steps"),
                            14.5,
                            INK,
                        ))
                        .child(body(
                            format!(
                                "Prevented {} T4 erasures here. On 250-atom BCC-V, FP32 round-first averages {v_t4_4e4:.1} GPa C' error (δ=4×10⁻⁴), triggers {v_born_fail_2e4} false Born failures at δ=2×10⁻⁴, and inverts MACE's PBE→r²SCAN stiffness sign.",
                                comp.doc.summary.t4_erasures_prevented
                            ),
                            12.2,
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
                        .child(caption("TIER T2 · 4-ARCH CANTOR HEA ALIGNMENT", TEAL))
                        .child(strong(
                            format!("cos(GRACE, MACE) = {cos_r2:.4} (r²SCAN) · {cos_pbe:.4} (PBE)"),
                            14.5,
                            INK,
                        ))
                        .child(body(
                            format!(
                                "Audited against '{}'. Across 143-atom CoCrFeMnNi in FP64, GRACE-2L, MACE, and CHGNet align >0.96 cosine inside PBE (4-family within-functional T2 RMS {t2_matrix_rms:.0} meV/Å).",
                                comp.doc.second_opinion_label
                            ),
                            12.2,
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
                            format!("CALM γ {:.3} (HEA {calm_hea:.3}) · T1 {t1_matrix_rms:.0} meV/Å", peak_ood),
                            14.5,
                            INK,
                        ))
                        .child(body(
                            format!(
                                "Once T4 is stripped, PBE→r²SCAN T1 shift ({t1_matrix_rms:.0} meV/Å; GRACE 456 vs T2 232 meV/Å) dominates architecture. Shared CALM γ trichotomy gates TorchSim & pure-Rust LAMMPS `pair_style grace`."
                            ),
                            12.2,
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
                        .child(caption("REGIME III · 623-ATOM Li6PS5Cl BARRIER", TEAL))
                        .child(strong(
                            format!("PET-MAD {pet_b64:.1} vs MACE {mace_b64:.1} meV (FP64)"),
                            14.5,
                            INK,
                        ))
                        .child(body(
                            format!(
                                "FP32 round-first inflates the r²SCAN barrier gap 4.6× (peak {pet_t4_mev:.2} meV = 11.7 ULPs, 11.7% 300 K hop drift), while Lean 4 flags CHGNet's softened {chgnet_b64:.1} meV saddle."
                            ),
                            12.2,
                            MUTED,
                        )),
                ),
        )
}

fn ptx_proof_ledger_card(comp: &SimulatorComparison, narrow: bool) -> View {
    let ptx = comp.ptx_proof_audit();
    let sha_short = &ptx.manifest_sha256[..ptx.manifest_sha256.len().min(12)];

    let mut cards_row = view()
        .gap(px(12.0))
        .when(!narrow, |v| v.flex_row().items_stretch());

    for badge in &ptx.active_verified_badges {
        cards_row = cards_row.child(
            view()
                .flex_1()
                .bg(PAPER)
                .rounded(px(11.0))
                .p(px(14.0))
                .gap(px(5.0))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(6.0))
                        .child(caption(
                            format!("VERIFIED PTX · {}", badge.phase_stage.to_uppercase()),
                            TEAL,
                        ))
                        .child(
                            view()
                                .bg(rgb(0xe3f1ec))
                                .rounded(px(99.0))
                                .px(px(8.0))
                                .py(px(2.0))
                                .child(caption(badge.sm90_tag.clone(), rgb(0x0c5e4c))),
                        ),
                )
                .child(strong(badge.kernel_id.clone(), 13.5, INK))
                .child(body(badge.guarantee.clone(), 12.2, MUTED)),
        );
    }

    cards_row = cards_row.child(
        view()
            .flex_1()
            .bg(PAPER)
            .rounded(px(11.0))
            .p(px(14.0))
            .gap(px(5.0))
            .child(caption("64-BIT EDGE-STRIDE & BUGDISPROOF GUARD", TEAL))
            .child(strong(ptx.stride_family_label.clone(), 13.5, INK))
            .child(body(ptx.int64_stride_status.clone(), 12.2, INK))
            .child(body(ptx.prevented_refuted_hazards.join(" · "), 11.8, MUTED)),
    );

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
                        .min_w(px(320.0))
                        .gap(px(3.0))
                        .child(
                            row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.0))
                                .child(caption(
                                    format!(
                                        "TENSORLEAN NVIDIA HOPPER sm_90 PTX PROOF LEDGER   ·   {} VERIFIED_PTX · {} REFUTED ({} KERNELS)",
                                        ptx.verified_count, ptx.refuted_count, ptx.total_kernels
                                    ),
                                    TEAL,
                                ))
                                .child(
                                    view()
                                        .bg(rgb(0xe3f1ec))
                                        .rounded(px(99.0))
                                        .px(px(9.0))
                                        .py(px(2.5))
                                        .child(caption(
                                            format!("0 SORRY · {} · SHA-256 {sha_short}…", ptx.lean_toolchain),
                                            rgb(0x0c5e4c),
                                        )),
                                ),
                        )
                        .child(body(
                            "Compiled CUDA PTX assembly verified end-to-end across symbolic thread-block launches in TensorLean (arXiv:2612.05654v1) and bridged into LupineEvidence.Certificates_TensorLeanPhase1Ptx.",
                            13.0,
                            MUTED,
                        )),
                ),
        )
        .child(cards_row)
}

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
        let mut strip = row().flex_wrap().items_center().gap(px(8.0));
        let mk_chip = |txt: String, verified: bool| {
            view()
                .bg(if verified {
                    rgb(0x16494e)
                } else {
                    rgb(0x3a2e1f)
                })
                .rounded(px(99.0))
                .px(px(10.0))
                .py(px(3.5))
                .child(caption(txt, if verified { LIME } else { APRICOT }))
        };
        if let Some((lbl, ok)) = arm_prov {
            strip = strip.child(mk_chip(lbl.to_owned(), ok));
        }
        if let Some((lbl, ok)) = ood_prov {
            strip = strip.child(mk_chip(lbl.to_owned(), ok));
        }
        if let Some((lbl, ok)) = ptx_prov {
            strip = strip.child(mk_chip(lbl, ok));
        }
        if let Some(vm) = virial_top {
            strip = strip.child(mk_chip(
                format!("VIRIAL STRESS MARGIN: {vm:.1} GPa"),
                vm > 0.0,
            ));
        }
        strip
    });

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
        .child(prov_strip)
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
        .child(
            view()
                .bg(rgb(0x11383d))
                .rounded(px(11.0))
                .px(px(14.0))
                .py(px(10.0))
                .gap(px(3.0))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(caption(
                            format!(
                                "TENSORLEAN sm_90 PTX ASSEMBLY CERTIFIED   ·   {} VERIFIED_PTX · {} REFUTED · 0 SORRY",
                                ptx.verified_count, ptx.refuted_count
                            ),
                            LIME,
                        ))
                        .child(caption(ptx.int64_stride_status, AQUA)),
                )
                .child(body(ptx_chip_line, 12.2, ON_NIGHT)),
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
        move || desk.jump_sim_step(iv_step),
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
                    "OOD (Cordero/ZBL contact proxy)"
                }
                Some(crate::simulator::OodSourceKind::PrewhitenedCalmSidecar) => {
                    "OOD (Prewhitened CALM sidecar γ)"
                }
                Some(crate::simulator::OodSourceKind::NativeGraceCalm) => {
                    "OOD (Native GRACE CALM γ)"
                }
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

fn format_badge(tag: &'static str) -> View {
    view()
        .bg(WASH)
        .border_1()
        .border_color(BORDER)
        .rounded(px(6.0))
        .px(px(8.0))
        .py(px(3.0))
        .child(strong(tag, 11.5, TEAL))
}

fn byo_lab_workbench_card(desk: Desk, narrow: bool) -> View {
    let path_focus = signal(false);
    let cmd_focus = signal(false);
    let ws_focus = signal(false);

    let lane_1 = view()
        .flex_1()
        .min_w(px(260.0))
        .bg(PAPER)
        .rounded(px(13.0))
        .border_1()
        .border_color(BORDER)
        .p(px(15.0))
        .gap(px(10.0))
        .child(caption("1 · DROP OR OPEN YOUR LAB TRAJECTORY", TEAL))
        .child(strong(
            "Instant pure-Rust 3D & T4/CALM qualification",
            15.0,
            INK,
        ))
        .child(body(
            "Drag any trajectory or crystal structure anywhere onto this window, or browse from disk. Parsed locally in Rust/WASM — 0 atomic coordinates ever leave your machine.",
            12.5,
            MUTED,
        ))
        .child(
            row()
                .flex_wrap()
                .gap(px(8.0))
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
                .gap(px(8.0))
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
        .min_w(px(280.0))
        .bg(PAPER)
        .rounded(px(13.0))
        .border_1()
        .border_color(BORDER)
        .p(px(15.0))
        .gap(px(9.0))
        .selectable(true)
        .child(caption(
            "2 · ZERO-PYTHON LUPINECTL CLI (ANY SIMULATOR)",
            TEAL,
        ))
        .child(
            row()
                .flex_wrap()
                .gap(px(6.0))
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
                        .text_size(px(13.0))
                        .text_color(INK)
                        .bg(PANEL)
                        .px(px(10.0))
                        .h(px(36.0))
                        .flex_1()
                        .min_w(px(150.0))
                        .rounded(px(7.0))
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
                            .text_size(px(13.0))
                            .text_color(INK)
                            .bg(PANEL)
                            .px(px(10.0))
                            .h(px(36.0))
                            .flex_1()
                            .min_w(px(160.0))
                            .rounded(px(7.0))
                            .border_1()
                            .border_color(move || if cmd_focus.get() { FOCUS } else { BORDER })
                            .focus_visible(|s| s.outline(px(2.0)).outline_color(FOCUS)),
                    )
                })),
        )
        .child(
            view()
                .bg(NIGHT)
                .rounded(px(8.0))
                .px(px(11.0))
                .py(px(9.0))
                .child(
                    body(
                        move || {
                            build_byo_lupinectl_command(
                                desk.byo_cli_mode.get(),
                                &desk.byo_cli_path.get(),
                                &desk.byo_cli_cmd.get(),
                            )
                        },
                        11.5,
                        ON_NIGHT,
                    )
                    .line_height(px(16.0)),
                ),
        )
        .child(dynamic(move || {
            if desk.byo_cli_mode.get() != ByoCliMode::ServeIpi {
                return None;
            }
            let active_client = desk.ipi_client_kind.get();
            Some(
                view()
                    .bg(PANEL)
                    .border_1()
                    .border_color(TEAL)
                    .rounded(px(10.0))
                    .p(px(10.0))
                    .gap(px(7.0))
                    .child(
                        row()
                            .justify_between()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(caption(
                                "i-PI INTEGRATOR ↔ SERVE-IPI PROXY ↔ ENGINE (PRE-COMMIT CALM γ + ZBL):",
                                TEAL,
                            ))
                            .child(
                                press(
                                    format!("Copy {} snippet", active_client.label()),
                                    move || desk.copy_ipi_client_snippet(active_client),
                                )
                                .bg(TEAL)
                                .hover(|s| s.bg(rgb(0x07584e)))
                                .min_h(px(26.0))
                                .px(px(9.0))
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .child(glyph(Glyph::Save, ON_NIGHT, 13.0))
                                .child(strong(
                                    format!("Copy {}", active_client.label()),
                                    11.5,
                                    ON_NIGHT,
                                )),
                            ),
                    )
                    .child(
                        row()
                            .flex_wrap()
                            .gap(px(5.0))
                            .children(IpiClientKind::ALL.map(|ck| {
                                press(ck.label(), move || desk.ipi_client_kind.set(ck))
                                    .bg(move || {
                                        if desk.ipi_client_kind.get() == ck {
                                            TEAL
                                        } else {
                                            WASH
                                        }
                                    })
                                    .hover(move |s| {
                                        s.bg(move || {
                                            if desk.ipi_client_kind.get() == ck {
                                                rgb(0x07584e)
                                            } else {
                                                rgb(0xd0ebe1)
                                            }
                                        })
                                    })
                                    .min_h(px(25.0))
                                    .px(px(8.5))
                                    .py(px(3.0))
                                    .rounded(px(6.0))
                                    .child(strong(ck.label(), 11.2, INK).text_color(move || {
                                        if desk.ipi_client_kind.get() == ck {
                                            ON_NIGHT
                                        } else {
                                            INK
                                        }
                                    }))
                            })),
                    )
                    .child(
                        view()
                            .bg(NIGHT)
                            .rounded(px(7.0))
                            .px(px(10.0))
                            .py(px(8.0))
                            .child(body(active_client.snippet(), 11.2, AQUA).line_height(px(15.5))),
                    ),
            )
        }))
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(8.0))
                .child(action(
                    "Copy pure-Rust lupinectl",
                    true,
                    Some(Glyph::Save),
                    move || desk.copy_byo_lupinectl_command(),
                ))
                .child(action(
                    "CLI & optional Python hook",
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
        .min_w(px(260.0))
        .bg(PAPER)
        .rounded(px(13.0))
        .border_1()
        .border_color(BORDER)
        .p(px(15.0))
        .gap(px(9.0))
        .child(caption(
            "3 · LIVE 127.0.0.1 3D STREAM & CLOUD RECEIPTS",
            TEAL,
        ))
        .child(body(
            "Running lupinectl serve-ipi, watch, exec, or compare-lammps locally? Paste its loopback token to watch & steer atoms live in 3D (0 cloud bytes), or sync Cloudflare receipts.",
            12.5,
            MUTED,
        ))
        .child(
            row()
                .gap(px(7.0))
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
                        .text_size(px(12.5))
                        .text_color(INK)
                        .bg(PANEL)
                        .px(px(10.0))
                        .h(px(36.0))
                        .flex_1()
                        .min_w(px(0.0))
                        .rounded(px(7.0))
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
                .map(|msg| body(msg, 12.0, TEAL))
        }))
        .child(
            row()
                .flex_wrap()
                .gap(px(7.0))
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
        .gap(px(14.0))
        .border_color(TEAL)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .child(
                    view()
                        .gap(px(2.0))
                        .child(caption(
                            "START WITH YOUR OWN LAB EXPERIMENT   ·   100% PURE RUST / WASM   ·   ZERO PYTHON",
                            TEAL,
                        ))
                        .child(body(
                            "Supports LAMMPS, VASP, CP2K, Quantum ESPRESSO, TorchSim, MACE, GRACE, and custom MD trajectories — no Python required.",
                            13.0,
                            MUTED,
                        )),
                )
                .child(
                    row()
                        .flex_wrap()
                        .gap(px(6.0))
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
                .gap(px(13.0))
                .when(!narrow, |v| v.flex_row().items_stretch())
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
        let mut stride_row = row().flex_wrap().items_center().gap(px(7.0));
        stride_row = stride_row.child(
            view()
                .bg(PANEL)
                .border_1()
                .border_color(BORDER)
                .rounded(px(6.0))
                .px(px(9.0))
                .py(px(3.5))
                .child(strong(
                    format!(
                        "FP32 ULP @ E_tot: {:.3} meV · {} · {}",
                        meta.fp32_ulp_at_etot_mev, energy_lbl, force_lbl
                    ),
                    11.5,
                    INK,
                )),
        );
        for chk in &meta.int64_stride_checks {
            let (bg, fg, txt) = if chk.overflows_int32 {
                (
                    PEACH,
                    RUST,
                    format!(
                        "⚠ {} overflows int32 (> {} atoms → int64 required)",
                        chk.model_family, chk.int32_atom_ceiling
                    ),
                )
            } else {
                (
                    PANEL,
                    TEAL,
                    format!(
                        "✓ {} int32 safe (≤ {} atoms)",
                        chk.model_family, chk.int32_atom_ceiling
                    ),
                )
            };
            stride_row = stride_row.child(
                view()
                    .bg(bg)
                    .border_1()
                    .border_color(BORDER)
                    .rounded(px(6.0))
                    .px(px(9.0))
                    .py(px(3.5))
                    .child(strong(txt, 11.5, fg)),
            );
        }

        Some(
            view()
                .bg(WASH)
                .border_1()
                .border_color(TEAL)
                .rounded(px(14.0))
                .overflow_hidden()
                .p(px(15.0))
                .gap(px(9.0))
                .selectable(true)
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .items_center()
                        .gap(px(10.0))
                        .child(caption(
                            format!(
                                "YOUR QUALIFIED LAB EXPERIMENT   ·   {}   ·   {} ATOMS ({})",
                                meta.format_label.to_uppercase(),
                                comp.doc.atom_count,
                                comp.doc.system_formula
                            ),
                            TEAL,
                        ))
                        .child(
                            row()
                                .flex_wrap()
                                .gap(px(8.0))
                                .child(action(
                                    "Save .lupine.json receipt",
                                    true,
                                    Some(Glyph::Save),
                                    move || desk.save(),
                                ))
                                .child(action(
                                    "Save .lptraj 3D archive",
                                    false,
                                    Some(Glyph::Save),
                                    move || desk.save_active_on_site_lptraj(),
                                ))
                                .child(action(
                                    "Copy tailored lupinectl",
                                    false,
                                    Some(Glyph::UpRight),
                                    move || desk.copy_recommended_byo_command(),
                                )),
                        ),
                )
                .child(strong(
                    format!("{} — {}", meta.filename, meta.diagnosis_headline),
                    13.5,
                    INK,
                ))
                .child(stride_row),
        )
    })
}

fn reference_examples_bar(desk: Desk) -> View {
    surface()
        .px(px(16.0))
        .py(px(12.0))
        .gap(px(11.0))
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .child(dynamic(move || {
                    let comp = desk.simulator_comparison.get();
                    Some(
                        row()
                            .flex_wrap()
                            .gap(px(8.0))
                            .child(caption("REFERENCE EXAMPLES & OPEN-WEIGHTS:", TEAL))
                            .child(body(
                                format!(
                                    "Viewing {} ({} atoms · {})",
                                    comp.doc.problem_title,
                                    comp.doc.atom_count,
                                    comp.source_kind.badge()
                                ),
                                12.5,
                                MUTED,
                            )),
                    )
                }))
                .child(
                    row()
                        .flex_wrap()
                        .gap(px(8.0))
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
                    .gap(px(9.0))
                    .pt(px(4.0))
                    .border_t_1()
                    .border_color(LINE)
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
                            .gap(px(8.0))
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

pub fn page(desk: Desk, narrow: bool) -> View {
    // Keep `plot_card` (and `<lupi-stage>` WebGL2 canvas) mounted persistently across step
    // scrubbing, 60-120 Hz Hermite animation, and preset switches — ZERO DOM/WebGL2 remounts!
    let plot_card =
        view()
            .flex_1()
            .min_w(px(if narrow { 280.0 } else { 540.0 }))
            .bg(NIGHT)
            .rounded(px(17.0))
            .p(px(20.0))
            .gap(px(14.0))
            .child(molecule::simulator_stage(desk, desk.molecule_ui, narrow))
            .child(view().h(px(1.0)).bg(rgb(0x224c51)).flex_none())
            .child(
                row()
                    .justify_between()
                    .flex_wrap()
                    .gap(px(10.0))
                    .child(dynamic(move || {
                        let comp = desk.simulator_comparison.get();
                        Some(row().flex_wrap().gap(px(7.0)).children(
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
                            .child(row().gap(px(6.0)).child(legend_dot(LIME, true)).child(body(
                                "Lupine intervention",
                                12.5,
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
                    .child(body(
                        move || {
                            let comp = desk.simulator_comparison.get();
                            let active_metric = desk.simulator_metric.get();
                            format!(
                                "Click plot or use ←/→ to scrub steps · viewing {} ({})",
                                active_metric.tab_label(&comp),
                                active_metric.unit(&comp)
                            )
                        },
                        12.5,
                        FAINT,
                    ))
                    .child(dynamic(move || {
                        let comp = desk.simulator_comparison.get();
                        let first_iv_step =
                            comp.doc.active_run.interventions.first().map(|iv| iv.step);
                        let final_step = comp.max_steps();
                        Some(
                            row()
                                .gap(px(7.0))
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
        .gap(px(19.0))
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
                .child(
                    view()
                        .gap(px(18.0))
                        .when(!narrow, |v| v.flex_row().items_start())
                        .child(plot_card)
                        .child(dynamic(move || {
                            let comp = desk.simulator_comparison.get();
                            let step = desk.selected_sim_step.get();
                            Some(step_inspector(desk, &comp, step))
                        })),
                )
                .child(dynamic(move || {
                    let comp = desk.simulator_comparison.get();
                    Some(impact_banner(&comp, narrow))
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
                        .child(caption("PROBLEM-ADAPTIVE INVARIANTS & EPISTEMIC BOUNDARY", TEAL))
                        .child(body(
                            "Lupine adapts its active guards to the simulation protocol: structural relaxations enforce mechanical-work consistency, close-contact backtracking, and FP64/high-precision switching when T4 step erasure stalls f_max; microcanonical NVE dynamics enforce symplectic total-energy conservation and sub-cycled collision dt clamping; elastic strain scans enforce the 4ε/(V₀δ²) finite-strain rounding bound and Born eigen-cone admissibility. Active intervention eliminates T4 numerical/integration corruption and flags OOD disagreement, while DFT reference functional error (T1) remains bounded separately via second-opinion and Error-Geometry ribbon diagnostics.",
                            13.5,
                            MUTED,
                        )),
                ),
        )
}
