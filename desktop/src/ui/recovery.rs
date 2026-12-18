//! Offline inspector for exported durable experiment runs (`dev.lupine.durable-run/v1`).
//!
//! Displays input identity, the two parts, the mid-flight interruption and hold,
//! the refused late submissions, the verified combined result, and local `<dff`
//! binary replay downloads without any network dependence.

use super::*;
use crate::{
    cloud::CloudGpuWorkload,
    durable::{
        DurableAttemptEntry, DurableTaskKind, PartPayloadDetail, RefusedSubmission,
        VerifiedDurableRun, VerifiedPartReplay,
    },
    simulator::RuntimePtxAttestation,
};

fn pill(label: String, good: bool) -> View {
    let (bg, fg) = if good { (WASH, TEAL) } else { (PEACH, RUST) };
    row()
        .bg(bg)
        .rounded(px(999.0))
        .px(px(11.0))
        .py(px(4.0))
        .gap(px(6.0))
        .child(good.then(|| glyph(Glyph::Check, fg, 14.0)))
        .child(strong(label, 12.0, fg).letter_spacing(px(0.6)))
}

fn kv_row(label: &'static str, value: String, mono: bool) -> View {
    row()
        .justify_between()
        .items_start()
        .gap(px(14.0))
        .child(body(label, 14.0, MUTED))
        .child({
            let t = strong(value, 13.5, INK).tabular_nums();
            if mono { t.font_family("monospace") } else { t }
        })
}

fn short_hash(hash: &str) -> String {
    if hash.len() > 20 {
        format!("{}…{}", &hash[..12], &hash[hash.len() - 8..])
    } else {
        hash.to_owned()
    }
}

fn summary_banner(run: &VerifiedDurableRun, narrow: bool) -> View {
    let ok = run.bundle.run.can_claim_success;
    let status_label = if ok {
        "COMPLETED & VERIFIED"
    } else {
        "INCOMPLETE · ON HOLD"
    };
    let banner_caption = match run.task_kind {
        DurableTaskKind::HalideRoundingAudit => {
            "PIPELINE CHECK   ·   OUTSIDE MLIP RELEASE GATE   ·   OFFLINE VERIFIED"
        }
        DurableTaskKind::BoundedSimulationBatch => {
            "SCIENTIFIC BATCH   ·   VELOCITY-VERLET <dddd   ·   OFFLINE VERIFIED"
        }
        DurableTaskKind::MlipRefusalAudit => {
            "SCIENTIFIC BATCH   ·   FP64 BARRIER & CAUSAL REFUSAL <dddd   ·   OFFLINE VERIFIED"
        }
        DurableTaskKind::ErrorGeometryAudit => {
            "SCIENTIFIC BATCH   ·   CUBIC ERROR GEOMETRY & BORN CONE <dddd   ·   OFFLINE VERIFIED"
        }
        DurableTaskKind::PartnerSummaryEvaluation => {
            "PARTNER ON-SITE SUMMARY   ·   ZERO RAW COORDINATES   ·   OFFLINE VERIFIED"
        }
        DurableTaskKind::TrajectoryArchiveStage => {
            "SCIENTIFIC BATCH   ·   MULTIPART R2 TRAJECTORY ARCHIVE   ·   SHA-256 VERIFIED"
        }
        DurableTaskKind::SimulatorComparisonAudit => {
            "SIMULATOR PLUGIN SESSION   ·   PASSIVE VS ACTIVE SIDE-BY-SIDE   ·   ZERO RAW COORDINATES"
        }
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
                    "{simulator} ({atom_count} atoms) · Passive -> Active lift {improvement_display}"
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

    let attested_kernel = run.parts.iter().find_map(|p| match &p.ptx_attestation {
        Some(RuntimePtxAttestation::VerifiedTensorLean { kernel_id, .. }) => {
            Some(kernel_id.as_str())
        }
        _ => None,
    });
    let (ptx_badge_txt, ptx_badge_col) = if let Some(kid) = attested_kernel {
        (format!("LIVE TENSORLEAN PTX ATTESTED ({kid})"), LIME)
    } else if run.cuda_verified_parts_count > 0 {
        ("LEGACY / UNATTESTED CUDA PTX".to_owned(), APRICOT)
    } else {
        ("CPU IEEE-754 FP64".to_owned(), AQUA)
    };

    view()
        .bg(NIGHT)
        .rounded(px(16.0))
        .p(px(22.0))
        .gap(px(16.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(12.0))
                .child(caption(banner_caption, LIME))
                .child(
                    row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            view()
                                .bg(rgb(0x163d42))
                                .rounded(px(99.0))
                                .px(px(10.0))
                                .py(px(3.0))
                                .child(caption(ptx_badge_txt.clone(), ptx_badge_col)),
                        )
                        .child(strong(status_label, 13.0, if ok { AQUA } else { APRICOT })),
                ),
        )
        .child(
            view()
                .gap(px(18.0))
                .when(!narrow, |v| v.flex_row())
                .child(
                    view()
                        .flex_1()
                        .gap(px(4.0))
                        .child(caption("VERIFIED OUTPUT", FAINT))
                        .child(strong(bytes_summary, 22.0, ON_NIGHT).tabular_nums())
                        .child(body(payload_subline, 14.0, AQUA)),
                )
                .child(
                    view()
                        .flex_1()
                        .gap(px(4.0))
                        .child(caption("RECOVERY LIFECYCLE", FAINT))
                        .child(
                            strong(
                                format!(
                                    "{} attempts · {} hold · {} refused late",
                                    run.bundle.attempts.len(),
                                    run.interrupted_holds_count,
                                    run.refused_submissions.len()
                                ),
                                20.0,
                                ON_NIGHT,
                            )
                            .tabular_nums(),
                        )
                        .child(body(
                            format!(
                                "{} explicit replacement authorized · 0 automatic paid retries",
                                run.replacements_authorized_count
                            ),
                            14.0,
                            FAINT,
                        )),
                )
                .child(
                    view()
                        .flex_1()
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
                                "CPU IEEE-754 FP64 verified".to_owned()
                            },
                            20.0,
                            ON_NIGHT,
                        ))
                        .child(body(device_subline, 14.0, FAINT)),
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
                "Discrepancies > 1.5 meV",
                disc,
                "Erased nonzero gaps",
                lost_text,
            )
        }
        PartPayloadDetail::SimulationBatch {
            configs,
            max_abs_drift_display,
        } => (
            "Velocity-Verlet trajectories",
            format!("{configs} dimers (<dddd bit-exact)"),
            "Max |ΔE| symplectic drift",
            max_abs_drift_display.clone(),
        ),
        PartPayloadDetail::MlipRefusalAudit {
            structures,
            accepted,
            refused_ood,
            max_fp32_error_display,
            max_mahalanobis_display,
        } => (
            "Layerwise causal refusal gate",
            format!("{structures} structures ({accepted} accepted · {refused_ood} OOD refused)"),
            "Max prevented FP32 ULP drift",
            format!("{max_fp32_error_display} (max D = {max_mahalanobis_display})"),
        ),
        PartPayloadDetail::ErrorGeometryAudit {
            cells,
            born_stable,
            born_refused,
            mean_fp64_mae_display,
            max_fp32_t4_display,
        } => (
            "Born mechanical stability gate",
            format!("{cells} cells ({born_stable} Born-stable · {born_refused} Born-refused)"),
            "Mean FP64 MAE · Max T4 FP32 noise",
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
            "Selective policy counts",
            format!(
                "{evaluated_records} total ({keep_baseline} keep · {intervene} act · {abstain} abstain · {harmful_interventions} harmful)"
            ),
            "Mean loss (baseline → policy)",
            format!("{mean_baseline_loss_display} → {mean_policy_loss_display} (coords on-site)"),
        ),
        PartPayloadDetail::TrajectoryArchive {
            artifact_id,
            verified_bytes,
            delivery_mode,
        } => (
            "Content-addressed trajectory slab",
            format!("{artifact_id} ({verified_bytes} B)"),
            "Verification delivery mode",
            delivery_mode.clone(),
        ),
        PartPayloadDetail::SimulatorComparison {
            simulator,
            problem_profile,
            atom_count,
            improvement_display,
            interventions_count,
        } => (
            "Attached simulator & profile",
            format!(
                "{simulator} · {problem_profile} ({atom_count} atoms, {interventions_count} interventions)"
            ),
            "Side-by-side improvement (Passive → Active)",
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
        }) => format!("LIVE TENSORLEAN PTX ATTESTED ({kernel_id}@sm90_{sm90_hash10})"),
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
        .flex_1()
        .p(px(20.0))
        .gap(px(11.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .gap(px(10.0))
                .child(strong(format!("Part {part_name}"), 20.0, INK))
                .child(pill(
                    if part.verified {
                        format!("VERIFIED · {} ATTEMPT(S)", part.attempt_count)
                    } else {
                        format!("{} · UNVERIFIED", part.status.to_uppercase())
                    },
                    part.verified,
                )),
        )
        .child(body(row_span, 14.0, MUTED).tabular_nums())
        .child(line())
        .child(kv_row(metric_a_label, metric_a_val, false))
        .child(kv_row(metric_b_label, metric_b_val, false))
        .child(kv_row(
            "Accepted output SHA-256",
            part.output_sha256
                .as_deref()
                .map(short_hash)
                .unwrap_or_else(|| "none (uncommitted)".into()),
            true,
        ))
        .child(kv_row(
            "Accepted receipt",
            part.accepted_receipt_id
                .clone()
                .unwrap_or_else(|| "none".into()),
            true,
        ))
        .child(kv_row("Verified device", device_line, false))
        .child(kv_row(
            "Runtime PTX attestation",
            ptx_attestation_line,
            true,
        ))
        .child(
            row().pt(px(4.0)).justify_end().child(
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
    let title_text = format!(
        "Part {} · Attempt generation {} ({})",
        att.part_id, att.generation, att.session_id
    );
    let device_desc = if att.device.cuda_used {
        format!(
            "{} · {} · PTX {}",
            att.device.gpu_name.as_deref().unwrap_or("CUDA GPU"),
            att.device.compute_capability.as_deref().unwrap_or("sm"),
            att.device
                .ptx_sha256
                .as_deref()
                .map(short_hash)
                .unwrap_or_else(|| "verified".into())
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
        .p(px(14.0))
        .rounded(px(11.0))
        .border_1()
        .border_color(LINE)
        .bg(if good { PAPER } else { PEACH })
        .gap(px(5.0))
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(8.0))
                .child(strong(title_text, 15.0, INK))
                .child(pill(att.status.to_uppercase(), good)),
        )
        .child(body(outcome, 14.0, if good { TEAL } else { RUST }))
        .child(
            body(
                format!(
                    "Attempt ID {} · Revision {} · {}",
                    att.attempt_id, att.runner_revision, device_desc
                ),
                13.0,
                MUTED,
            )
            .font_family("monospace"),
        )
}

fn refused_row(item: &RefusedSubmission) -> View {
    view()
        .p(px(13.0))
        .rounded(px(10.0))
        .bg(PEACH)
        .gap(px(4.0))
        .child(
            row()
                .justify_between()
                .gap(px(8.0))
                .child(strong(
                    format!(
                        "Decision #{} · Part {} late submission refused",
                        item.seq, item.part_id
                    ),
                    14.5,
                    RUST,
                ))
                .child(strong(item.reason_code.clone(), 12.5, RUST).font_family("monospace")),
        )
        .child(
            body(
                format!(
                    "Attempt {} · {} at {}",
                    item.attempt_id.as_deref().unwrap_or("unknown"),
                    item.decision,
                    item.created_at
                ),
                13.0,
                INK,
            )
            .font_family("monospace"),
        )
}

pub fn page(desk: Desk, narrow: bool) -> View {
    let run = desk.durable_run.get();
    let header_meta = &run.bundle.run;
    let cloud_busy = desk.cloud_busy.get();
    let cloud_status = desk.cloud_status.get();

    let cloud_card = surface()
        .p(px(21.0))
        .gap(px(12.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .child(caption("CLOUD CONTROL PLANE & DATACENTER GPU DISPATCH", TEAL))
                .child(
                    strong(
                        if cloud_busy { "SYNCING LIVE…" } else { "CLOUDFLARE + COLAB GPU" },
                        12.0,
                        TEAL,
                    )
                    .font_family("monospace"),
                ),
        )
        .child(body(
            "Dispatch sharded GPU experiments from your browser or laptop, close your lid without interrupting active runs, attach any Colab or university SLURM CUDA node over outbound HTTPS (zero inbound firewall ports), and verify every returned <dddd IEEE-754 binary64 shard bit-for-bit in this client.",
            14.5,
            MUTED,
        ))
        .child(
            view()
                .bg(WASH)
                .rounded(px(10.0))
                .px(px(14.0))
                .py(px(10.0))
                .child(strong(cloud_status, 13.5, INK).font_family("monospace")),
        )
        .child(
            row()
                .flex_wrap()
                .gap(px(10.0))
                .child(
                    action(
                        "Dispatch GPU Error-Geometry (165 cells)",
                        true,
                        Some(Glyph::Play),
                        move || {
                            desk.dispatch_cloud_gpu(CloudGpuWorkload::ErrorGeometryAudit165)
                        },
                    )
                    .when(cloud_busy, |v| v.opacity(0.55)),
                )
                .child(
                    action(
                        "Dispatch GPU MLIP refusal (36 supercells)",
                        false,
                        Some(Glyph::Play),
                        move || desk.dispatch_cloud_gpu(CloudGpuWorkload::MlipRefusalAudit36),
                    )
                    .when(cloud_busy, |v| v.opacity(0.55)),
                )
                .child(
                    action(
                        "Dispatch GPU Velocity-Verlet (8 dimers)",
                        false,
                        Some(Glyph::Play),
                        move || desk.dispatch_cloud_gpu(CloudGpuWorkload::VelocityVerletDimers8),
                    )
                    .when(cloud_busy, |v| v.opacity(0.55)),
                )
                .child(
                    action(
                        "Sync latest cloud run",
                        false,
                        Some(Glyph::Reset),
                        move || desk.sync_latest_cloud_run(),
                    )
                    .when(cloud_busy, |v| v.opacity(0.55)),
                )
                .child(action(
                    "Copy GPU worker command",
                    false,
                    Some(Glyph::Save),
                    move || desk.copy_gpu_worker_command(),
                ))
                .child(link("3-domain ambiguity & Lean receipts", move || {
                    desk.go(Page::Ambiguity)
                })),
        );

    let identity_card = surface()
        .p(px(21.0))
        .gap(px(10.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .child(caption("INPUT & SPECIFICATION IDENTITY", TEAL))
                .child(
                    row()
                        .gap(px(8.0))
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
        .child(kv_row("Run identifier", header_meta.run_id.clone(), true))
        .child(kv_row(
            "Allowlisted task",
            format!(
                "{} ({}, outside_mlip_release_gate={})",
                header_meta.task_id, run.bundle.category, run.bundle.outside_mlip_release_gate
            ),
            true,
        ))
        .child(kv_row(
            "Fixture & source commit",
            format!(
                "{} @ {}",
                header_meta.fixture_id,
                short_hash(&header_meta.source_commit)
            ),
            true,
        ))
        .child(kv_row(
            "Pinned input SHA-256",
            header_meta.input_sha256.clone(),
            true,
        ))
        .child(kv_row(
            "Immutable spec SHA-256",
            header_meta.spec_sha256.clone(),
            true,
        ))
        .child(kv_row(
            "Combined output SHA-256",
            header_meta
                .combined_sha256
                .clone()
                .unwrap_or_else(|| "incomplete (run not finished)".into()),
            true,
        ))
        .child(kv_row(
            "Runner revision",
            header_meta.expected_runner_revision.clone(),
            true,
        ))
        .child(kv_row(
            "Export bundle SHA-256",
            short_hash(&run.file_sha256),
            true,
        ));

    let parts_row = view()
        .gap(px(18.0))
        .when(!narrow, |v| v.flex_row().items_stretch())
        .children(run.parts.iter().map(|part| part_card(desk, part)));

    let attempts_card = surface()
        .p(px(21.0))
        .gap(px(12.0))
        .selectable(true)
        .child(caption("ATTEMPTS, INTERRUPTION & REPLACEMENT", TEAL))
        .child(body(
            "When a compute session disappears between R2 staging and D1 commit, lease expiry places the unfinished part on an explicit hold without automatic paid retries. A fresh operator decision authorizes one replacement generation for the unfinished part only.",
            14.5,
            MUTED,
        ))
        .children(run.bundle.attempts.iter().map(attempt_row));

    let refusals_card = surface()
        .p(px(21.0))
        .gap(px(12.0))
        .selectable(true)
        .child(caption("REFUSED STALE & DUPLICATE SUBMISSIONS", RUST))
        .child(if run.refused_submissions.is_empty() {
            view().child(body(
                "No stale or conflicting submissions were recorded in this run.",
                14.5,
                MUTED,
            ))
        } else {
            view()
                .gap(px(10.0))
                .children(run.refused_submissions.iter().map(refused_row))
        })
        .child(line())
        .child(body(
            match run.task_kind {
                DurableTaskKind::HalideRoundingAudit => {
                    "Epistemic boundary: this halide rounding audit is an infrastructure pipeline check verifying durable session recovery, stale-writer fencing, and IEEE-754 packed-byte reproducibility. It is explicitly excluded from the MLIP physical accuracy release gate."
                }
                DurableTaskKind::BoundedSimulationBatch => {
                    "Scientific batch verification: every verified part's packed <dddd trajectory is independently recomputed offline via deterministic IEEE-754 binary64 Velocity-Verlet integration."
                }
                DurableTaskKind::MlipRefusalAudit => {
                    "MLIP refusal audit verification: every verified part's packed <dddd record is independently recomputed offline in IEEE-754 binary64 for supercell barrier readout and prewhitened Mahalanobis causal refusal, enforcing zero barrier leakage on refused out-of-distribution structures."
                }
                DurableTaskKind::ErrorGeometryAudit => {
                    "Error geometry & Born-cone audit verification: every verified part's packed <dddd record is independently recomputed offline in IEEE-754 binary64 across finite-strain second differences, Taxonomy Type T4 single-precision rounding amplification, and cubic Born eigen-stiffness (K, C′, C₄₄) screening, enforcing zero residual leakage on the 11 mechanically unstable cells."
                }
                DurableTaskKind::PartnerSummaryEvaluation => {
                    "Partner privacy boundary: raw atomic coordinates remain strictly on the partner site; this inspector verifies zero coordinate leakage and checks every part's SHA-256 structure commitment against the immutable manifest."
                }
                DurableTaskKind::TrajectoryArchiveStage => {
                    "Multipart trajectory archive verification: every part's exact byte length and streaming SHA-256 digest are verified against the immutable dev.lupine.trajectory-stage-manifest/v1 contract; slabs >8 MiB remain content-addressed in R2 for streaming retrieval via lupinectl download-part."
                }
                DurableTaskKind::SimulatorComparisonAudit => {
                    "Simulator plugin verification: both Passive (unassisted baseline) and Active (With-Lupine) arms are verified to start from the identical SHA-256 atomic structure commitment while retaining all raw atomic coordinates strictly on site."
                }
            },
            14.0,
            MUTED,
        ));

    view()
        .gap(px(21.0))
        .child(title(
            "Cloud GPU & durable run recovery",
            "Dispatch sharded GPU experiments to Cloudflare + Colab accelerators and verify every binary replay bit-for-bit.",
        ))
        .child(cloud_card)
        .child(summary_banner(&run, narrow))
        .child(identity_card)
        .child(parts_row)
        .child(
            view()
                .gap(px(20.0))
                .when(!narrow, |v| v.flex_row().items_start())
                .child(attempts_card.when(!narrow, |v| v.flex_1().min_w(px(0.0))))
                .child(refusals_card.when(!narrow, |v| v.flex_1().min_w(px(0.0)))),
        )
}
