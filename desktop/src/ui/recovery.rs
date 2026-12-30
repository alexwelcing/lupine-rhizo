//! Offline inspector for exported durable experiment runs (`dev.lupine.durable-run/v1`)
//! — `GOHOME` Architectural Monograph & Mullion Standard.
//!
//! Displays input identity, sharded parts, mid-flight interruption and hold,
//! refused late submissions, verified combined result, and local `<dff` / `<dddd`
//! binary replay downloads with 100% zero-overflow stacked datum cells.

use super::*;
use crate::{
    cloud::CloudGpuWorkload,
    durable::{
        DurableAttemptEntry, DurableTaskKind, PartPayloadDetail, RefusedSubmission,
        VerifiedDurableRun, VerifiedPartReplay,
    },
    simulator::RuntimePtxAttestation,
};

fn summary_banner(run: &VerifiedDurableRun, narrow: bool) -> View {
    let ok = run.bundle.run.can_claim_success;
    let status_label = if ok {
        "COMPLETED & VERIFIED"
    } else {
        "INCOMPLETE"
    };
    let banner_caption = match run.task_kind {
        DurableTaskKind::HalideRoundingAudit => "HALIDE REPLAY   /   PIPELINE CHECK ONLY",
        DurableTaskKind::BoundedSimulationBatch => "VELOCITY VERLET   /   BINARY64 REPLAY",
        DurableTaskKind::MlipRefusalAudit => "BARRIER AND REFUSAL   /   BINARY64 REPLAY",
        DurableTaskKind::ErrorGeometryAudit => "CUBIC ELASTICITY   /   BORN STABILITY",
        DurableTaskKind::PartnerSummaryEvaluation => "PARTNER SUMMARY   /   COORDINATES ON SITE",
        DurableTaskKind::TrajectoryArchiveStage => "TRAJECTORY ARCHIVE   /   MULTIPART SHA-256",
        DurableTaskKind::SimulatorComparisonAudit => "SIMULATOR COMPARISON   /   PASSIVE VS ACTIVE",
    };
    let bytes_summary = match run.bundle.run.combined_byte_length {
        Some(n) => format!("{n} packed bytes"),
        None => format!(
            "{}/{} parts verified",
            run.verified_parts_count,
            run.parts.len()
        ),
    };
    let payload_subline = match run.task_kind {
        DurableTaskKind::HalideRoundingAudit => {
            let early_total: usize = run.parts.iter().map(|p| p.early_outside_1_5_mev).sum();
            let late_total: usize = run.parts.iter().map(|p| p.late_outside_1_5_mev).sum();
            let lost_frames: Vec<String> = run
                .parts
                .iter()
                .flat_map(|p| p.lost_frame_ids_early.iter().map(u32::to_string))
                .collect();
            let lost_summary = if lost_frames.is_empty() {
                "0 lost".to_owned()
            } else {
                format!("Frame {} recovered", lost_frames.join(", "))
            };
            format!("{early_total} → {late_total} outside 1.5 meV · {lost_summary}")
        }
        DurableTaskKind::BoundedSimulationBatch => format!(
            "{} radial trajectories replayed bit-for-bit in IEEE-754 binary64",
            run.total_rows
        ),
        DurableTaskKind::MlipRefusalAudit => format!(
            "{} supercell barrier & prewhitened Mahalanobis refusal rows replayed bit-for-bit",
            run.total_rows
        ),
        DurableTaskKind::ErrorGeometryAudit => {
            let stable_sum: usize = run
                .parts
                .iter()
                .map(|p| match p.payload_detail {
                    PartPayloadDetail::ErrorGeometryAudit { born_stable, .. } => born_stable,
                    _ => 0,
                })
                .sum();
            let refused_sum: usize = run
                .parts
                .iter()
                .map(|p| match p.payload_detail {
                    PartPayloadDetail::ErrorGeometryAudit { born_refused, .. } => born_refused,
                    _ => 0,
                })
                .sum();
            format!(
                "{} cubic MLIP cells replayed bit-for-bit ({stable_sum} Born-stable · {refused_sum} Born-refused)",
                run.total_rows
            )
        }
        DurableTaskKind::PartnerSummaryEvaluation => format!(
            "{} on-site SHA-256 structure commitments verified · 0 raw coordinates",
            run.total_rows
        ),
        DurableTaskKind::TrajectoryArchiveStage => format!(
            "{} content-addressed trajectory/checkpoint slabs verified against pinned SHA-256 manifest",
            run.total_rows
        ),
        DurableTaskKind::SimulatorComparisonAudit => {
            match run.parts.first().map(|p| &p.payload_detail) {
                Some(PartPayloadDetail::SimulatorComparison {
                    simulator,
                    atom_count,
                    improvement_display,
                    ..
                }) => format!(
                    "{simulator} ({atom_count} atoms) · Passive → Active lift {improvement_display}"
                ),
                _ => "Side-by-side simulator plugin session verified".to_owned(),
            }
        }
    };
    let device_subline = match run.task_kind {
        DurableTaskKind::HalideRoundingAudit => {
            "Recomputed bit-for-bit against exact integer significands."
        }
        DurableTaskKind::BoundedSimulationBatch => {
            "Recomputed bit-for-bit against deterministic Velocity-Verlet dynamics."
        }
        DurableTaskKind::MlipRefusalAudit => {
            "Recomputed bit-for-bit: FP64 supercell barrier readout + zero-leakage causal refusal."
        }
        DurableTaskKind::ErrorGeometryAudit => {
            "Recomputed bit-for-bit: FP64 vs FP32 T4 strain curvature + Born eigen-cone gate."
        }
        DurableTaskKind::PartnerSummaryEvaluation => {
            "Raw coordinates retained on-site; summary schema & SHA-256 commitments verified."
        }
        DurableTaskKind::TrajectoryArchiveStage => {
            "Multipart R2 streaming SHA-256 verified against manifest expected_bytes & expected_sha256."
        }
        DurableTaskKind::SimulatorComparisonAudit => {
            "Initial SHA-256 structure equality & zero raw coordinate leakage verified offline."
        }
    };

    let (ptx_badge_txt, ptx_badge_col) = if run.attested_ptx_parts_count > 0 {
        ("TENSORLEAN PTX", LIME)
    } else if run.cuda_verified_parts_count > 0 {
        ("UNATTESTED CUDA PTX", APRICOT)
    } else {
        ("NO CUDA ATTESTATION", AQUA)
    };

    obsidian_surface()
        .p(px(14.0))
        .gap(px(12.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .min_w(px(0.0))
                .gap(px(10.0))
                .child(caption(banner_caption, LIME).min_w(px(0.0)))
                .child(
                    row()
                        .flex_wrap()
                        .min_w(px(0.0))
                        .items_center()
                        .gap(px(10.0))
                        .child(night_stamp(ptx_badge_txt, ptx_badge_col))
                        .child(strong(status_label, 12.5, if ok { AQUA } else { APRICOT })),
                ),
        )
        .child(view().h(px(1.0)).bg(NIGHT_MULLION).flex_none())
        .child(
            view()
                .gap(px(12.0))
                .min_w(px(0.0))
                .when(!narrow, |v| v.flex_row().items_stretch())
                .child(
                    view()
                        .when(!narrow, |v| v.flex_1())
                        .min_w(px(0.0))
                        .p(px(12.0))
                        .bg(NIGHT_RAISED)
                        .border_1()
                        .border_color(NIGHT_MULLION)
                        .gap(px(4.0))
                        .child(caption("VERIFIED OUTPUT", FAINT))
                        .child(strong(bytes_summary, 20.0, ON_NIGHT).tabular_nums())
                        .child(body(payload_subline, 13.0, AQUA).min_w(px(0.0))),
                )
                .child(
                    view()
                        .when(!narrow, |v| v.flex_1())
                        .min_w(px(0.0))
                        .p(px(12.0))
                        .bg(NIGHT_RAISED)
                        .border_1()
                        .border_color(NIGHT_MULLION)
                        .gap(px(4.0))
                        .child(caption("RECOVERY LIFECYCLE", FAINT))
                        .child(
                            strong(
                                format!(
                                    "{} attempts  /  {} held  /  {} refused",
                                    run.bundle.attempts.len(),
                                    run.interrupted_holds_count,
                                    run.refused_submissions.len()
                                ),
                                18.5,
                                ON_NIGHT,
                            )
                            .tabular_nums(),
                        )
                        .child(
                            body(
                                format!(
                                    "Authorized replacements {} · no automatic paid retries",
                                    run.replacements_authorized_count
                                ),
                                13.0,
                                FAINT,
                            )
                            .min_w(px(0.0)),
                        ),
                )
                .child(
                    view()
                        .when(!narrow, |v| v.flex_1())
                        .min_w(px(0.0))
                        .p(px(12.0))
                        .bg(NIGHT_RAISED)
                        .border_1()
                        .border_color(NIGHT_MULLION)
                        .gap(px(4.0))
                        .child(caption("DEVICE & PTX ATTESTATION", FAINT))
                        .child(strong(
                            if run.attested_ptx_parts_count > 0 {
                                format!(
                                    "{}/{} TensorLean PTX parts attested",
                                    run.attested_ptx_parts_count, run.cuda_verified_parts_count
                                )
                            } else if run.cuda_verified_parts_count > 0 {
                                format!(
                                    "{} legacy / unattested CUDA PTX parts",
                                    run.cuda_verified_parts_count
                                )
                            } else {
                                "No verified CUDA parts".to_owned()
                            },
                            18.5,
                            ON_NIGHT,
                        ))
                        .child(body(device_subline, 13.0, FAINT).min_w(px(0.0))),
                ),
        )
}

fn part_card(desk: Desk, part: &VerifiedPartReplay) -> View {
    let idx = part.part_index;
    let part_name = part.part_id.clone();
    let can_download = part.verified && part.raw_bytes.is_some();
    let actual_bytes = part
        .raw_bytes
        .as_ref()
        .map(Vec::len)
        .unwrap_or(part.expected_bytes);
    let row_span = format!(
        "Rows {}..{} ({} records · {} B)",
        part.start_row,
        part.end_row,
        part.end_row - part.start_row,
        actual_bytes
    );
    let (metric_a_label, metric_a_val, metric_b_label, metric_b_val) = match &part.payload_detail {
        PartPayloadDetail::Halide => {
            let lost_text = if part.lost_frame_ids_early.is_empty() {
                "0 nonzero gaps erased".to_owned()
            } else {
                format!(
                    "Frame {} erased in round-first → 0 in subtract-first",
                    part.lost_frame_ids_early
                        .iter()
                        .map(u32::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            let disc = if part.verified {
                format!(
                    "{} round-first → {} subtract-first",
                    part.early_outside_1_5_mev, part.late_outside_1_5_mev
                )
            } else {
                "—".to_owned()
            };
            (
                "ERRORS ABOVE 1.5 meV",
                disc,
                "ERASED NONZERO GAPS",
                lost_text,
            )
        }
        PartPayloadDetail::SimulationBatch {
            configs,
            max_abs_drift_display,
        } => (
            "VELOCITY-VERLET TRAJECTORIES",
            format!("{configs} dimers (<dddd bit-exact)"),
            "MAX |ΔE| SYMPLECTIC DRIFT",
            max_abs_drift_display.clone(),
        ),
        PartPayloadDetail::MlipRefusalAudit {
            structures,
            accepted,
            refused_ood,
            max_fp32_error_display,
            max_mahalanobis_display,
        } => (
            "LAYERWISE CAUSAL REFUSAL GATE",
            format!("{structures} structures ({accepted} accepted · {refused_ood} OOD refused)"),
            "MAX PREVENTED FP32 ULP DRIFT",
            format!("{max_fp32_error_display} (max D = {max_mahalanobis_display})"),
        ),
        PartPayloadDetail::ErrorGeometryAudit {
            cells,
            born_stable,
            born_refused,
            mean_fp64_mae_display,
            max_fp32_t4_display,
        } => (
            "BORN MECHANICAL STABILITY GATE",
            format!("{cells} cells ({born_stable} Born-stable · {born_refused} Born-refused)"),
            "MEAN FP64 MAE · MAX T4 FP32 NOISE",
            format!("{mean_fp64_mae_display} · T4 {max_fp32_t4_display}"),
        ),
        PartPayloadDetail::PartnerSummary {
            evaluated_records,
            keep_baseline,
            intervene,
            abstain,
            harmful_interventions,
            mean_baseline_loss_display,
            mean_policy_loss_display,
        } => (
            "SELECTIVE POLICY COUNTS",
            format!(
                "{evaluated_records} total ({keep_baseline} keep · {intervene} act · {abstain} abstain · {harmful_interventions} harmful)"
            ),
            "MEAN LOSS (BASELINE → POLICY)",
            format!("{mean_baseline_loss_display} → {mean_policy_loss_display} (coords on-site)"),
        ),
        PartPayloadDetail::TrajectoryArchive {
            artifact_id,
            verified_bytes,
            delivery_mode,
        } => (
            "CONTENT-ADDRESSED TRAJECTORY SLAB",
            format!("{artifact_id} ({verified_bytes} B)"),
            "VERIFICATION DELIVERY MODE",
            delivery_mode.clone(),
        ),
        PartPayloadDetail::SimulatorComparison {
            simulator,
            problem_profile,
            atom_count,
            improvement_display,
            interventions_count,
        } => (
            "ATTACHED SIMULATOR & PROFILE",
            format!(
                "{simulator} · {problem_profile} ({atom_count} atoms, {interventions_count} interventions)"
            ),
            "SIDE-BY-SIDE IMPROVEMENT (PASSIVE → ACTIVE)",
            improvement_display.clone(),
        ),
    };
    let device_line = match &part.accepted_device {
        Some(dev) if dev.cuda_used => format!(
            "{} ({}) · CUDA PTX {} µs",
            dev.gpu_name.as_deref().unwrap_or("NVIDIA GPU"),
            dev.compute_capability.as_deref().unwrap_or("sm"),
            dev.kernel_elapsed_us.unwrap_or(0)
        ),
        Some(_) => "CPU IEEE-754 binary64 / binary32".to_owned(),
        None => "Uncommitted · awaiting operator replacement".to_owned(),
    };
    let ptx_attestation_line = match &part.ptx_attestation {
        Some(RuntimePtxAttestation::VerifiedTensorLean {
            kernel_id,
            sm90_hash10,
            ..
        }) => format!(
            "TensorLean · {} · sm90_{sm90_hash10}",
            kernel_id.replace('_', " ")
        ),
        Some(RuntimePtxAttestation::UnattestedLegacyOrDriverCubin) => {
            "LEGACY / UNATTESTED CUDA PTX".to_owned()
        }
        None if part.accepted_device.is_some() => "CPU IEEE-754 FP64".to_owned(),
        None => "Uncommitted".to_owned(),
    };
    let download_label: &'static str = match part.part_id.as_str() {
        "A" => "Download A.bin",
        "B" => "Download B.bin",
        "C" => "Download C.bin",
        "D" => "Download D.bin",
        _ => "Download part.bin",
    };

    surface()
        .flex_grow(1.0)
        .basis(px(360.0))
        .min_w(px(0.0))
        .p(px(14.0))
        .gap(px(8.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .min_w(px(0.0))
                .gap(px(10.0))
                .child(strong(format!("Part {part_name}"), 19.0, INK))
                .child(arch_stamp(
                    if part.verified {
                        format!("VERIFIED · ATTEMPTS {}", part.attempt_count)
                    } else {
                        format!("{} · UNVERIFIED", part.status.to_uppercase())
                    },
                    part.verified,
                )),
        )
        .child(body(row_span, 13.2, MUTED).tabular_nums())
        .child(line())
        .child(datum_cell(metric_a_label, metric_a_val, false))
        .child(datum_cell(metric_b_label, metric_b_val, false))
        .child(datum_cell(
            "ACCEPTED OUTPUT SHA-256",
            part.output_sha256
                .as_deref()
                .map(fmt_sha64_lines)
                .unwrap_or_else(|| "none (uncommitted)".into()),
            true,
        ))
        .child(datum_cell(
            "ACCEPTED RECEIPT",
            part.accepted_receipt_id
                .clone()
                .unwrap_or_else(|| "none".into()),
            true,
        ))
        .child(datum_cell("VERIFIED DEVICE", device_line, false))
        .child(datum_cell(
            "RUNTIME PTX ATTESTATION",
            ptx_attestation_line,
            true,
        ))
        .child(
            row()
                .pt(px(4.0))
                .flex_wrap()
                .min_w(px(0.0))
                .justify_end()
                .child(
                    action(download_label, false, Some(Glyph::Save), move || {
                        desk.save_durable_part(idx)
                    })
                    .label(format!(
                        "Save verified binary replay bytes for Part {part_name}"
                    ))
                    .disabled(move || !can_download || desk.file_busy.get()),
                ),
        )
}

fn attempt_row(att: &DurableAttemptEntry) -> View {
    let good = att.status == "completed";
    let title_text = format!("Part {}   /   Generation {}", att.part_id, att.generation);
    let device_desc = if att.device.cuda_used {
        format!(
            "{} · {}",
            att.device.gpu_name.as_deref().unwrap_or("CUDA GPU"),
            att.device.compute_capability.as_deref().unwrap_or("sm"),
        )
    } else {
        att.device
            .runtime
            .clone()
            .unwrap_or_else(|| "CPU session".into())
    };
    let outcome = match (att.status.as_str(), att.close_reason.as_deref()) {
        ("completed", _) => format!(
            "Committed & verified ({})",
            att.receipt_id.as_deref().unwrap_or("receipt recorded")
        ),
        ("expired_hold", reason) => format!(
            "Interrupted before D1 commit → explicit hold ({})",
            reason.unwrap_or("lease_expired")
        ),
        (other, reason) => format!("{other} ({})", reason.unwrap_or("closed")),
    };

    view()
        .w_full()
        .min_w(px(0.0))
        .p(px(13.0))
        .rounded(px(0.0))
        .border_1()
        .border_color(if good { LINE } else { RUST })
        .border_l(px(3.0))
        .border_l_color(if good { SAGE } else { RUST })
        .bg(if good { PAPER } else { PEACH })
        .gap(px(5.0))
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .min_w(px(0.0))
                .gap(px(8.0))
                .child(strong(title_text, 14.0, INK).min_w(px(0.0)))
                .child(arch_stamp(att.status.to_uppercase(), good)),
        )
        .child(body(outcome, 13.2, if good { SAGE } else { RUST }).min_w(px(0.0)))
        .child(datum_cell("SESSION", att.session_id.clone(), true))
        .child(datum_cell("ATTEMPT", att.attempt_id.clone(), true))
        .child(datum_cell(
            "RUNNER AND DEVICE",
            format!("{} · {}", att.runner_revision, device_desc),
            false,
        ))
        .child(
            att.device
                .ptx_sha256
                .as_ref()
                .map(|sha| datum_cell("PTX SHA-256", sha.clone(), true)),
        )
}

fn refused_row(item: &RefusedSubmission) -> View {
    view()
        .w_full()
        .min_w(px(0.0))
        .p(px(12.0))
        .rounded(px(0.0))
        .border_1()
        .border_color(RUST)
        .border_l(px(3.0))
        .border_l_color(RUST)
        .bg(PEACH)
        .gap(px(4.0))
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .min_w(px(0.0))
                .gap(px(8.0))
                .child(
                    strong(
                        format!(
                            "Decision #{} · Part {} late submission refused",
                            item.seq, item.part_id
                        ),
                        13.8,
                        RUST,
                    )
                    .min_w(px(0.0)),
                )
                .child(
                    strong(item.reason_code.clone(), 12.0, RUST)
                        .font_family("monospace")
                        .min_w(px(0.0)),
                ),
        )
        .child(datum_cell(
            "ATTEMPT",
            item.attempt_id
                .clone()
                .unwrap_or_else(|| "Unknown".to_owned()),
            true,
        ))
        .child(datum_cell(
            "DECISION",
            format!("{} · {}", item.decision, item.created_at),
            false,
        ))
}

pub fn page(desk: Desk, narrow: bool) -> View {
    let narrow = narrow && window().width.0 < 900.0;
    let run = desk.durable_run.get();
    let header_meta = &run.bundle.run;
    let cloud_busy = desk.cloud_busy.get();
    let cloud_status = desk.cloud_status.get();

    let cloud_card = surface()
        .p(px(14.0))
        .gap(px(11.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap().min_w(px(0.0))
                .gap(px(10.0))
                .child(caption(
                    "05   /   CLOUD GPU WORKLOADS",
                    TEAL,
                ))
                .child(
                    strong(
                        if cloud_busy {
                            "SYNCING LIVE…"
                        } else {
                            "CLOUDFLARE + COLAB GPU"
                        },
                        11.8,
                        TEAL,
                    )
                    .font_family("monospace"),
                ),
        )
        .child(body(
            "Dispatch starts a remote job. To resume a run, sync the latest receipt. Workers connect over outbound HTTPS. You can verify saved results offline.",
            13.8,
            MUTED,
        ))
        .child(
            view()
                .w_full()
                .min_w(px(0.0))
                .overflow_hidden()
                .bg(WASH)
                .rounded(px(0.0))
                .border_1()
                .border_color(BORDER)
                .px(px(12.0))
                .py(px(8.5))
                .child(
                    strong(cloud_status, 12.8, INK)
                        .font_family("monospace")
                        .whitespace_normal()
                        .min_w(px(0.0)),
                ),
        )
        .child(
            row()
                .flex_wrap().min_w(px(0.0))
                .gap(px(8.0))
                .child(
                    action(
                        "Dispatch elasticity · 165 cells",
                        true,
                        Some(Glyph::Play),
                        move || {
                            desk.dispatch_cloud_gpu(CloudGpuWorkload::ErrorGeometryAudit165)
                        },
                    )
                    .disabled(move || desk.cloud_busy.get()),
                )
                .child(
                    action(
                        "Dispatch refusal · 36 supercells",
                        false,
                        Some(Glyph::Play),
                        move || desk.dispatch_cloud_gpu(CloudGpuWorkload::MlipRefusalAudit36),
                    )
                    .disabled(move || desk.cloud_busy.get()),
                )
                .child(
                    action(
                        "Dispatch Verlet · 8 dimers",
                        false,
                        Some(Glyph::Play),
                        move || desk.dispatch_cloud_gpu(CloudGpuWorkload::VelocityVerletDimers8),
                    )
                    .disabled(move || desk.cloud_busy.get()),
                )
                .child(
                    action(
                        "Sync latest cloud run",
                        false,
                        Some(Glyph::Reset),
                        move || desk.sync_latest_cloud_run(),
                    )
                    .disabled(move || desk.cloud_busy.get()),
                )
                .child(action(
                    "Copy GPU worker command",
                    false,
                    Some(Glyph::Save),
                    move || desk.copy_gpu_worker_command(),
                ))
                .child(link("Falsification", move || {
                    desk.go(Page::Ambiguity)
                })),
        );

    let identity_card = surface()
        .p(px(14.0))
        .gap(px(8.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .min_w(px(0.0))
                .gap(px(10.0))
                .child(caption("01   /   RUN IDENTITY", TEAL)),
        )
        .child(line())
        .child(
            view()
                .gap(px(12.0))
                .min_w(px(0.0))
                .when(!narrow, |v| v.flex_row().items_start())
                .child(
                    view()
                        .when(!narrow, |v| v.flex_1())
                        .min_w(px(0.0))
                        .child(datum_cell(
                            "RUN IDENTIFIER",
                            header_meta.run_id.clone(),
                            true,
                        ))
                        .child(datum_cell("TASK", header_meta.task_id.clone(), true))
                        .child(datum_cell(
                            "CATEGORY",
                            format!(
                                "{} · {}",
                                run.bundle.category,
                                if run.bundle.outside_mlip_release_gate {
                                    "Outside MLIP release gate"
                                } else {
                                    "In MLIP release scope"
                                }
                            ),
                            false,
                        ))
                        .child(datum_cell("FIXTURE", header_meta.fixture_id.clone(), true))
                        .child(datum_cell(
                            "SOURCE COMMIT",
                            header_meta.source_commit.clone(),
                            true,
                        ))
                        .child(datum_cell(
                            "RUNNER REVISION",
                            header_meta.expected_runner_revision.clone(),
                            true,
                        )),
                )
                .child(
                    view()
                        .when(!narrow, |v| v.flex_1())
                        .min_w(px(0.0))
                        .child(datum_cell(
                            "PINNED INPUT SHA-256",
                            header_meta.input_sha256.clone(),
                            true,
                        ))
                        .child(datum_cell(
                            "IMMUTABLE SPEC SHA-256",
                            header_meta.spec_sha256.clone(),
                            true,
                        ))
                        .child(datum_cell(
                            "COMBINED OUTPUT SHA-256",
                            header_meta
                                .combined_sha256
                                .clone()
                                .unwrap_or_else(|| "incomplete (run not finished)".into()),
                            true,
                        ))
                        .child(datum_cell(
                            "EXPORT BUNDLE SHA-256",
                            run.file_sha256.clone(),
                            true,
                        )),
                ),
        );

    let parts_row = view()
        .gap(px(12.0))
        .min_w(px(0.0))
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_stretch()
        .children(run.parts.iter().map(|part| part_card(desk, part)));

    let attempts_card = surface()
        .p(px(14.0))
        .gap(px(11.0))
        .selectable(true)
        .child(caption("03   /   ATTEMPTS AND REPLACEMENTS", TEAL))
        .child(body(
            "If the lease expires before commit, the unfinished part waits for an operator to authorize its replacement.",
            13.8,
            MUTED,
        ))
        .children(run.bundle.attempts.iter().map(attempt_row));

    let refusals_card = surface()
        .p(px(14.0))
        .gap(px(11.0))
        .selectable(true)
        .child(caption("04   /   REFUSED SUBMISSIONS", RUST))
        .child(if run.refused_submissions.is_empty() {
            view().child(body(
                "No stale or conflicting submissions were recorded in this run.",
                13.8,
                MUTED,
            ))
        } else {
            view()
                .gap(px(10.0))
                .min_w(px(0.0))
                .children(run.refused_submissions.iter().map(refused_row))
        })
        .child(line())
        .child(
            body(
                match run.task_kind {
                    DurableTaskKind::HalideRoundingAudit => {
                        "The halide replay checks recovery, rejection of stale writes and exact output bytes. Model accuracy needs separate evidence."
                    }
                    DurableTaskKind::BoundedSimulationBatch => {
                        "Lupine independently replays the trajectory of each verified part offline, using binary64 Velocity Verlet integration."
                    }
                    DurableTaskKind::MlipRefusalAudit => {
                        "Offline replay recomputes each barrier and Mahalanobis score in binary64. A refused structure must return no barrier."
                    }
                    DurableTaskKind::ErrorGeometryAudit => {
                        "Offline replay checks finite-strain rounding and cubic Born stability (K, C′ and C₄₄). Mechanically unstable cells must return no residual."
                    }
                    DurableTaskKind::PartnerSummaryEvaluation => {
                        "The inspector checks the receipt for coordinates and matches each structure digest against the manifest. Raw coordinates stay on site."
                    }
                    DurableTaskKind::TrajectoryArchiveStage => {
                        "Each part must match the byte length and SHA-256 digest in the trajectory manifest. Retrieve slabs above 8 MiB with lupinectl download-part."
                    }
                    DurableTaskKind::SimulatorComparisonAudit => {
                        "Both simulation arms must start with the same structure digest. Raw atomic coordinates stay on site."
                    }
                },
                13.2,
                MUTED,
            )
            .min_w(px(0.0)),
        );

    view()
        .gap(px(12.0))
        .min_w(px(0.0))
        .child(
            row()
                .w_full()
                .min_w(px(0.0))
                .flex_wrap()
                .justify_between()
                .gap(px(10.0))
                .child(methods::folio("IV · 02", "Durable run replay"))
                .child(
                    row()
                        .gap(px(8.0))
                        .flex_wrap()
                        .min_w(px(0.0))
                        .child(action(
                            "Verify offline replay",
                            true,
                            Some(Glyph::Check),
                            move || desk.verify_durable(),
                        ))
                        .child(action(
                            "Bundled Stage 3 run",
                            false,
                            Some(Glyph::Reset),
                            move || desk.reset_durable(),
                        )),
                ),
        )
        .child(summary_banner(&run, narrow))
        .child(identity_card)
        .child(caption("02   /   OUTPUT PARTS", TEAL))
        .child(parts_row)
        .child(
            view()
                .gap(px(12.0))
                .min_w(px(0.0))
                .when(!narrow, |v| v.flex_row().items_start())
                .child(attempts_card.when(!narrow, |v| v.flex_1().min_w(px(0.0))))
                .child(refusals_card.when(!narrow, |v| v.flex_1().min_w(px(0.0)))),
        )
        .child(cloud_card)
}
