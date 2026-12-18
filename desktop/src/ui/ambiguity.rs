#![forbid(unsafe_code)]
//! Interactive 3-Domain Ambiguity & Lean-Receipt Explorer (`Lupine Desktop 0.9.0`).
//!
//! Renders offline-verified `dev.lupine.ambiguity-campaign-master-receipt/v1` and
//! `dev.lupine.experiment-receipt/v1` documents:
//! - Per-domain 4-arm comparison table (`Policy` vs `Nearest-Example` vs
//!   `Simple Scale` vs `Fixed-Budget Uniform`),
//! - Visual 95% cluster-bootstrap CI bar chart (`policy_vs_nearest`,
//!   `policy_vs_scale`, `policy_vs_uniform`) with `Δ = 0` promotion gate and
//!   `leave_one_family_out_min` markers,
//! - Pre-registered falsification gate audit (`ARCHIVE_NEGATIVE` vs `PROMOTED`),
//! - Colab T4 GPU training & `0.00 CCU/hr` teardown audit,
//! - `Lupine.GeneratedReceiptCheck.campaign_receipts_valid` axiom footprint
//!   `[propext, Classical.choice, Quot.sound]` and live native Lean 4 kernel +
//!   negative-control verification.

use super::*;
use crate::ambiguity::{
    AmbiguityArmMetrics, AmbiguityCampaign, AmbiguityDomainView, BootstrapComparatorCi,
    BundledLeanReceiptCert, ColabGpuTrainingAudit, PairedBootstrapSummary,
};
use nsh_core::canvas::{CanvasTextAlign as TextAlign, CanvasTextBaseline as TextBaseline};
use std::f32::consts::TAU;

fn fmt_signed(v: f64, decimals: usize) -> String {
    format!("{v:+.decimals$}").replace('-', "−")
}

fn short_sha(s: &str) -> String {
    if s.len() > 20 {
        format!("{}…{}", &s[..12], &s[s.len() - 8..])
    } else {
        s.to_owned()
    }
}

fn status_pill(label: impl Into<String>, good: bool) -> View {
    let (bg, fg) = if good { (WASH, TEAL) } else { (PEACH, RUST) };
    row()
        .bg(bg)
        .rounded(px(999.0))
        .px(px(11.0))
        .py(px(4.0))
        .gap(px(6.0))
        .child(good.then(|| glyph(Glyph::Check, fg, 13.5)))
        .child(strong(label.into(), 11.8, fg).letter_spacing(px(0.55)))
}

fn selected_domain(desk: Desk) -> AmbiguityDomainView {
    desk.ambiguity_campaign.with(|c| {
        let idx = desk
            .selected_ambiguity_domain
            .get()
            .min(c.domains.len().saturating_sub(1));
        c.domains[idx].clone()
    })
}

fn campaign_header_card(desk: Desk, camp: &AmbiguityCampaign) -> View {
    let lean_busy = desk.ambiguity_lean_busy.get();
    let promoted = camp.promoted_domains_count;
    let total_doms = camp.domains.len();
    let all_negative = promoted == 0;

    surface()
        .p(px(20.0))
        .gap(px(13.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .child(
                    row()
                        .gap(px(8.0))
                        .flex_wrap()
                        .child(caption(
                            format!("VERIFIED RECEIPT   ·   {}", camp.schema),
                            TEAL,
                        ))
                        .child(status_pill("0 RAW COORDINATES", true))
                        .child(status_pill(
                            if all_negative {
                                format!("0/{total_doms} PROMOTED · HONEST ARCHIVE_NEGATIVE")
                            } else {
                                format!("{promoted}/{total_doms} DOMAINS PROMOTED")
                            },
                            !all_negative,
                        )),
                )
                .child(
                    body(
                        format!(
                            "{} held-out cases  ·  SHA-256 {}",
                            camp.total_held_out_cases,
                            short_sha(&camp.file_sha256)
                        ),
                        12.5,
                        MUTED,
                    )
                    .font_family("monospace")
                    .tabular_nums(),
                ),
        )
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .child(row().gap(px(6.0)).flex_wrap().children(
                    camp.domains.iter().enumerate().map(|(idx, d)| {
                        let label_txt = d.short_tab_label.clone();
                        let active = move || desk.selected_ambiguity_domain.get() == idx;
                        press(label_txt.clone(), move || desk.select_ambiguity_domain(idx))
                            .accessibility_state(move || AccessibilityState {
                                selected: active(),
                                ..Default::default()
                            })
                            .bg(move || if active() { TEAL } else { rgb(0xe9efec) })
                            .hover(move |s| {
                                s.bg(move || {
                                    if active() {
                                        rgb(0x08584f)
                                    } else {
                                        rgb(0xd6e7e0)
                                    }
                                })
                            })
                            .min_h(px(36.0))
                            .px(px(13.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .child(
                                strong(label_txt, 13.5, INK)
                                    .text_color(move || if active() { ON_NIGHT } else { INK }),
                            )
                    }),
                ))
                .child(
                    row()
                        .gap(px(8.0))
                        .flex_wrap()
                        .child((!camp.is_bundled_3domain).then(|| {
                            action(
                                "Load bundled 3-domain campaign",
                                false,
                                Some(Glyph::Reset),
                                move || desk.load_bundled_ambiguity_campaign(),
                            )
                        }))
                        .child(action(
                            "Verify ledgers offline",
                            false,
                            Some(Glyph::Check),
                            move || desk.verify_active_ambiguity_offline(),
                        ))
                        .child((!cfg!(target_arch = "wasm32")).then(|| {
                            press("Verify with Lean 4 kernel & negative controls", move || {
                                desk.run_ambiguity_lean_verification()
                            })
                            .disabled(move || desk.ambiguity_lean_busy.get())
                            .bg(TEAL)
                            .rounded(px(9.0))
                            .border_1()
                            .border_color(TEAL)
                            .min_h(px(40.0))
                            .px(px(15.0))
                            .py(px(8.0))
                            .hover(|s| s.bg(rgb(0x05584d)))
                            .when(lean_busy, |v| v.opacity(0.58))
                            .child(glyph(Glyph::Play, PANEL, 16.5))
                            .child(strong(
                                if lean_busy {
                                    "Running Lean 4 kernel…"
                                } else {
                                    "Verify with Lean 4 kernel & negative controls"
                                },
                                13.5,
                                PANEL,
                            ))
                        })),
                ),
        )
        .child(dynamic(move || {
            desk.ambiguity_lean_status.get().map(|(is_err, msg)| {
                let (bg, fg) = if is_err { (PEACH, RUST) } else { (WASH, TEAL) };
                view()
                    .bg(bg)
                    .rounded(px(10.0))
                    .px(px(13.0))
                    .py(px(9.0))
                    .child(strong(msg, 13.0, fg).font_family("monospace"))
            })
        }))
}

fn gate_check_chip(label: String, passed: bool) -> View {
    let (bg, fg) = if passed { (WASH, TEAL) } else { (PEACH, RUST) };
    row()
        .bg(bg)
        .rounded(px(8.0))
        .px(px(10.0))
        .py(px(5.0))
        .gap(px(6.0))
        .child(strong(if passed { "PASS" } else { "FAIL" }, 11.0, fg))
        .child(body(label, 12.2, INK).tabular_nums())
}

fn domain_verdict_and_gates_card(dom: &AmbiguityDomainView) -> View {
    let l = &dom.ledger;
    let g_acct = l.abstained_cases + l.admissible_cases == l.total_cases
        && l.purchased_cases + l.unpurchased_cases == l.admissible_cases
        && l.purchased_cases <= l.budget_cap
        && l.caught_disagreements + l.missed_disagreements == l.total_disagreements;
    let g_scale = l.ci_low_vs_scale_ppm > 0;
    let g_nearest = l.ci_low_vs_nearest_ppm > 0;
    let g_uniform = l.ci_low_vs_uniform_ppm > 0;
    let g_harm = l.harmful_interventions <= l.min_control_harm + 1;
    let g_loo = l.leave_one_out_min_gain_ppm > 0;

    surface()
        .p(px(20.0))
        .gap(px(12.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .items_start()
                .flex_wrap()
                .gap(px(10.0))
                .child(
                    view()
                        .gap(px(3.0))
                        .flex_1()
                        .min_w(px(240.0))
                        .child(strong(dom.display_title.clone(), 21.0, INK))
                        .child(body(dom.subtitle.clone(), 13.5, MUTED)),
                )
                .child(status_pill(
                    format!("VERDICT: {}", dom.verdict),
                    dom.promoted,
                )),
        )
        .child(
            row()
                .flex_wrap()
                .gap(px(8.0))
                .child(gate_check_chip(
                    format!(
                        "Ledger accounting (B = {}/{})",
                        l.purchased_cases, l.budget_cap
                    ),
                    g_acct,
                ))
                .child(gate_check_chip(
                    format!(
                        "CI95_low vs Scale ({})",
                        fmt_signed(l.ci_low_vs_scale_ppm as f64 / 1_000_000.0, 3)
                    ),
                    g_scale,
                ))
                .child(gate_check_chip(
                    format!(
                        "CI95_low vs Nearest ({})",
                        fmt_signed(l.ci_low_vs_nearest_ppm as f64 / 1_000_000.0, 3)
                    ),
                    g_nearest,
                ))
                .child(gate_check_chip(
                    format!(
                        "CI95_low vs Uniform ({})",
                        fmt_signed(l.ci_low_vs_uniform_ppm as f64 / 1_000_000.0, 3)
                    ),
                    g_uniform,
                ))
                .child(gate_check_chip(
                    format!(
                        "Harm ≤ min_ctrl + 1 ({} ≤ {})",
                        l.harmful_interventions,
                        l.min_control_harm + 1
                    ),
                    g_harm,
                ))
                .child(gate_check_chip(
                    format!(
                        "LOO family min ({})",
                        fmt_signed(l.leave_one_out_min_gain_ppm as f64 / 1_000_000.0, 3)
                    ),
                    g_loo,
                )),
        )
        .child(if dom.promoted {
            view()
                .bg(WASH)
                .rounded(px(10.0))
                .p(px(12.0))
                .child(strong(
                    "All 6 pre-registered Lean DomainLedger.qualifiesForPromotion gates passed strictly (> 0 across all 3 cluster-bootstrap comparators, leave-one-family-out min > 0, and bounded harm).",
                    13.0,
                    TEAL,
                ))
        } else {
            view()
                .bg(PEACH)
                .rounded(px(10.0))
                .p(px(12.0))
                .gap(px(5.0))
                .child(caption(
                    "PRE-REGISTERED FALSIFICATION GATES TRIGGERED (WHY ARCHIVE_NEGATIVE)",
                    RUST,
                ))
                .children(dom.failed_promotion_gates.iter().map(|g| {
                    body(format!("• {g}"), 12.8, INK)
                        .font_family("monospace")
                        .tabular_nums()
                }))
        })
}

fn arm_table_header() -> View {
    row()
        .px(px(11.0))
        .py(px(7.0))
        .bg(PAPER)
        .rounded(px(8.0))
        .gap(px(8.0))
        .child(caption("ACQUISITION ARM", MUTED).flex_1().min_w(px(155.0)))
        .child(caption("USABLE VALIDATED", MUTED).w(px(125.0)).text_right())
        .child(caption("CAUGHT DISAGREE", MUTED).w(px(125.0)).text_right())
        .child(caption("HARMFUL INT.", MUTED).w(px(100.0)).text_right())
        .child(caption("NET SAVING", MUTED).w(px(125.0)).text_right())
        .child(caption("REF CALLS", MUTED).w(px(90.0)).text_right())
}

fn arm_table_row(arm: &AmbiguityArmMetrics, unit: &str, is_policy: bool) -> View {
    let usable_str = match (
        arm.usable_validated_results,
        arm.usable_results_per_reference_call,
    ) {
        (Some(u), Some(rate)) => format!("{u} ({rate:.2}/call)"),
        (Some(u), None) => format!("{u}"),
        _ => "—".to_owned(),
    };
    let caught_str = format!(
        "{} / {}",
        arm.caught_consequential_disagreements, arm.total_consequential_disagreements
    );
    let net_str = format!("{} {unit}", fmt_signed(arm.net_saving_total, 1));
    let calls_str = match arm.reference_calls_spent {
        Some(c) => format!("{} ({c})", arm.purchased_cases),
        None => format!("{}", arm.purchased_cases),
    };

    row()
        .px(px(11.0))
        .py(px(9.0))
        .rounded(px(8.0))
        .bg(if is_policy { WASH } else { PANEL })
        .border_1()
        .border_color(if is_policy { BORDER } else { LINE })
        .gap(px(8.0))
        .child(
            strong(
                arm.arm_label.clone(),
                13.2,
                if is_policy { TEAL } else { INK },
            )
            .flex_1()
            .min_w(px(155.0)),
        )
        .child(
            strong(usable_str, 13.0, INK)
                .w(px(125.0))
                .text_right()
                .tabular_nums(),
        )
        .child(
            strong(caught_str, 13.0, INK)
                .w(px(125.0))
                .text_right()
                .tabular_nums(),
        )
        .child(
            strong(
                format!("{}", arm.harmful_interventions),
                13.0,
                if arm.harmful_interventions > 0 {
                    RUST
                } else {
                    TEAL
                },
            )
            .w(px(100.0))
            .text_right()
            .tabular_nums(),
        )
        .child(
            strong(
                net_str,
                13.0,
                if arm.net_saving_total >= 0.0 {
                    TEAL
                } else {
                    RUST
                },
            )
            .w(px(125.0))
            .text_right()
            .tabular_nums(),
        )
        .child(
            body(calls_str, 12.8, MUTED)
                .w(px(90.0))
                .text_right()
                .tabular_nums(),
        )
}

fn four_arm_comparison_card(dom: &AmbiguityDomainView) -> View {
    if let Some(ref arms) = dom.four_arms {
        surface()
            .p(px(20.0))
            .gap(px(10.0))
            .selectable(true)
            .child(
                row()
                    .justify_between()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(caption(
                        "4-ARM HELD-OUT COMPARISON   ·   POLICY VS MATCHED-BUDGET CONTROLS",
                        TEAL,
                    ))
                    .child(
                        body(
                            format!(
                                "{} total cases ({} admissible, {} abstained, budget B = {})",
                                dom.ledger.total_cases,
                                dom.ledger.admissible_cases,
                                dom.ledger.abstained_cases,
                                dom.ledger.budget_cap
                            ),
                            12.5,
                            MUTED,
                        )
                        .tabular_nums(),
                    ),
            )
            .child(arm_table_header())
            .child(arm_table_row(&arms.policy, &dom.observable_unit, true))
            .child(arm_table_row(&arms.nearest, &dom.observable_unit, false))
            .child(arm_table_row(&arms.scale, &dom.observable_unit, false))
            .child(arm_table_row(&arms.uniform, &dom.observable_unit, false))
    } else {
        let l = &dom.ledger;
        surface()
            .p(px(20.0))
            .gap(px(8.0))
            .selectable(true)
            .child(caption(
                "VERIFIED CONCRETE DOMAIN LEDGER (LEAN FIXED-POINT PPM)",
                TEAL,
            ))
            .child(body(
                format!(
                    "Total cases: {} ({} admissible, {} abstained)  ·  Purchased: {} / budget {}  ·  Caught disagreements: {} / {}  ·  Harmful interventions: {} (min control harm: {})  ·  Net saving: {} ({} ppm)",
                    l.total_cases,
                    l.admissible_cases,
                    l.abstained_cases,
                    l.purchased_cases,
                    l.budget_cap,
                    l.caught_disagreements,
                    l.total_disagreements,
                    l.harmful_interventions,
                    l.min_control_harm,
                    fmt_signed(l.net_saving_ppm as f64 / 1_000_000.0, 4),
                    l.net_saving_ppm
                ),
                13.2,
                INK,
            ))
    }
}

fn draw_bootstrap_ci_canvas(w: f32, h: f32, boot: &PairedBootstrapSummary) -> Painter {
    let mut p = Painter::new().fill_color(NIGHT).fill_rect(0.0, 0.0, w, h);
    if w < 120.0 || h < 90.0 {
        return p;
    }

    let items: [&BootstrapComparatorCi; 3] = [
        &boot.policy_vs_nearest,
        &boot.policy_vs_scale,
        &boot.policy_vs_uniform,
    ];

    let mut min_x = -0.05_f64;
    let mut max_x = 0.05_f64;
    for it in items {
        min_x = min_x
            .min(it.ci95_low)
            .min(it.mean_gain)
            .min(it.leave_one_family_out_min);
        max_x = max_x
            .max(it.ci95_high)
            .max(it.mean_gain)
            .max(it.leave_one_family_out_min);
    }
    let span = (max_x - min_x).max(0.10);
    min_x -= 0.12 * span;
    max_x += 0.12 * span;

    let left_pad = 195.0_f32.min(w * 0.34);
    let right_pad = 24.0_f32;
    let top_pad = 24.0_f32;
    let bot_pad = 28.0_f32;
    let plot_w = (w - left_pad - right_pad).max(40.0);
    let plot_h = (h - top_pad - bot_pad).max(40.0);

    let x_of = |v: f64| -> f32 {
        let t = ((v - min_x) / (max_x - min_x)).clamp(0.0, 1.0) as f32;
        left_pad + t * plot_w
    };

    // Zero-gain threshold line (`ci95_low > 0` promotion gate)
    let x_zero = x_of(0.0);
    p = p
        .stroke_color(LIME.alpha(0.75))
        .line_width(1.6)
        .begin_path()
        .move_to(x_zero, top_pad - 6.0)
        .line_to(x_zero, top_pad + plot_h + 4.0)
        .stroke()
        .font("600 11px system-ui")
        .fill_color(LIME)
        .text_align(TextAlign::Center)
        .text_baseline(TextBaseline::Bottom)
        .fill_text("Δ = 0 gate", x_zero, top_pad - 8.0);

    for (idx, it) in items.iter().enumerate() {
        let y = top_pad + ((idx as f32 + 0.5) / 3.0) * plot_h;
        let x_lo = x_of(it.ci95_low);
        let x_hi = x_of(it.ci95_high);
        let x_mean = x_of(it.mean_gain);
        let x_loo = x_of(it.leave_one_family_out_min);
        let passes = it.ci95_low > 0.0 && it.leave_one_family_out_min > 0.0;
        let col = if passes { AQUA } else { APRICOT };

        // Row guide
        p = p
            .stroke_color(FAINT.alpha(0.14))
            .line_width(1.0)
            .begin_path()
            .move_to(left_pad, y)
            .line_to(left_pad + plot_w, y)
            .stroke();

        // Comparator label
        p = p
            .font("600 12px system-ui")
            .fill_color(ON_NIGHT)
            .text_align(TextAlign::Right)
            .text_baseline(TextBaseline::Middle)
            .fill_text(&it.comparator_label, left_pad - 12.0, y);

        // 95% CI horizontal bar + end caps
        p = p
            .stroke_color(col)
            .line_width(3.4)
            .begin_path()
            .move_to(x_lo, y)
            .line_to(x_hi, y)
            .stroke()
            .line_width(2.0)
            .begin_path()
            .move_to(x_lo, y - 6.0)
            .line_to(x_lo, y + 6.0)
            .move_to(x_hi, y - 6.0)
            .line_to(x_hi, y + 6.0)
            .stroke();

        // Mean gain circle
        p = p
            .fill_color(col)
            .begin_path()
            .arc(x_mean, y, 5.2, 0.0, TAU)
            .fill();

        // Leave-one-family-out min diamond
        p = p
            .fill_color(LIME)
            .begin_path()
            .move_to(x_loo, y - 5.2)
            .line_to(x_loo + 5.2, y)
            .line_to(x_loo, y + 5.2)
            .line_to(x_loo - 5.2, y)
            .close_path()
            .fill();
    }

    // Min/max axis ticks
    p = p
        .font("500 11px monospace")
        .fill_color(FAINT)
        .text_align(TextAlign::Left)
        .text_baseline(TextBaseline::Bottom)
        .fill_text(&fmt_signed(min_x, 2), left_pad, h - 5.0)
        .text_align(TextAlign::Right)
        .fill_text(&fmt_signed(max_x, 2), left_pad + plot_w, h - 5.0);

    p
}

fn bootstrap_ci_row(ci: &BootstrapComparatorCi) -> View {
    let passes = ci.ci95_low > 0.0 && ci.leave_one_family_out_min > 0.0;
    let fam_detail = match (
        &ci.most_favorable_family,
        ci.policy_helped_cases,
        ci.policy_harmed_cases,
    ) {
        (Some(fam), Some(helped), Some(harmed)) => {
            format!("helped {helped} / harmed {harmed} · top family {fam}")
        }
        _ => "fixed-point ledger bound".to_owned(),
    };

    row()
        .justify_between()
        .flex_wrap()
        .gap(px(8.0))
        .px(px(11.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .bg(rgb(0x133c41))
        .child(
            view()
                .gap(px(2.0))
                .child(strong(ci.comparator_label.clone(), 13.0, ON_NIGHT))
                .child(body(fam_detail, 11.8, FAINT).tabular_nums()),
        )
        .child(
            strong(
                format!(
                    "mean {}  ·  95% CI [{}, {}]  ·  LOO min {}",
                    fmt_signed(ci.mean_gain, 3),
                    fmt_signed(ci.ci95_low, 3),
                    fmt_signed(ci.ci95_high, 3),
                    fmt_signed(ci.leave_one_family_out_min, 3)
                ),
                12.5,
                if passes { AQUA } else { APRICOT },
            )
            .font_family("monospace")
            .tabular_nums(),
        )
}

fn paired_bootstrap_card(desk: Desk) -> AnyElement {
    let size_sig = signal((0.0_f32, 0.0_f32));
    dynamic(move || {
        let dom = selected_domain(desk);
        let boot = dom.paired_bootstrap?;
        let boot_for_canvas = boot.clone();
        Some(
            view()
                .bg(NIGHT)
                .rounded(px(17.0))
                .p(px(20.0))
                .gap(px(11.0))
                .selectable(true)
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(caption(
                            format!(
                                "95% CLUSTER-BOOTSTRAP CONFIDENCE INTERVALS & LOO FAMILY MIN   ·   {}",
                                dom.observable_unit
                            ),
                            AQUA,
                        ))
                        .child(body(
                            "● mean gain   ━ 95% cluster CI   ◆ leave-one-family-out min   │ Δ = 0 promotion gate",
                            12.0,
                            FAINT,
                        )),
                )
                .child(
                    view()
                        .h(px(172.0))
                        .w_full()
                        .rounded(px(11.0))
                        .border_1()
                        .border_color(rgb(0x204c51))
                        .overflow_hidden()
                        .child(
                            canvas(move || {
                                let (w, h) = size_sig.get();
                                draw_bootstrap_ci_canvas(w, h, &boot_for_canvas)
                            })
                            .size_full()
                            .on_layout(move |b: &Bounds<Points>| {
                                size_sig.set((b.size.width.0, b.size.height.0))
                            }),
                        ),
                )
                .child(bootstrap_ci_row(&boot.policy_vs_nearest))
                .child(bootstrap_ci_row(&boot.policy_vs_scale))
                .child(bootstrap_ci_row(&boot.policy_vs_uniform)),
        )
    })
}

fn kv_audit_row(label: &'static str, val: String, mono: bool) -> View {
    row()
        .justify_between()
        .items_start()
        .gap(px(10.0))
        .child(body(label, 13.0, MUTED))
        .child({
            let t = strong(val, 13.0, INK).tabular_nums();
            if mono { t.font_family("monospace") } else { t }
        })
}

fn colab_teardown_card(gpu_opt: Option<&ColabGpuTrainingAudit>, dom: &AmbiguityDomainView) -> View {
    let Some(gpu) = gpu_opt else {
        return surface()
            .p(px(19.0))
            .gap(px(8.0))
            .selectable(true)
            .child(caption("COLAB GPU TRAINING & TEARDOWN AUDIT", MUTED))
            .child(body(
                "No Colab GPU training block attached to this standalone experiment receipt.",
                13.2,
                MUTED,
            ));
    };

    let clean_teardown = gpu.post_teardown_active_runtimes == 0
        && gpu.post_teardown_burn_rate_ccu_per_hr == 0.0
        && !gpu.held_out_data_uploaded;

    surface()
        .p(px(19.0))
        .gap(px(9.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(8.0))
                .child(caption("COLAB GPU TRAINING & 0.00 CCU/HR TEARDOWN", TEAL))
                .child(status_pill(
                    if clean_teardown {
                        "0.00 CCU/HR · 0 HELD-OUT UPLOAD"
                    } else {
                        "TEARDOWN UNVERIFIED"
                    },
                    clean_teardown,
                )),
        )
        .child(kv_audit_row(
            "Accelerator & runtime",
            format!(
                "{} · CUDA {} · PyTorch {}",
                gpu.gpu_name, gpu.cuda_version, gpu.torch_version
            ),
            false,
        ))
        .child(kv_audit_row(
            "Elapsed GPU / CCU spent",
            format!(
                "{:.1} s GPU  ·  {:.4} CCU spent",
                gpu.elapsed_gpu_seconds, gpu.ccu_spent
            ),
            true,
        ))
        .child(kv_audit_row(
            "Post-teardown active runtimes",
            format!(
                "{} active  ·  {:.2} CCU/hr burn",
                gpu.post_teardown_active_runtimes, gpu.post_teardown_burn_rate_ccu_per_hr
            ),
            true,
        ))
        .child(kv_audit_row(
            "Held-out split uploaded to GPU",
            format!("{} (dev-only firewall enforced)", gpu.held_out_data_uploaded),
            true,
        ))
        .child(gpu.adviser_weights_json_sha256.as_ref().map(|sha| {
            kv_audit_row("Adviser weights SHA-256", short_sha(sha), true)
        }))
        .child(dom.dev_training.as_ref().map(|dt| {
            view()
                .bg(PAPER)
                .rounded(px(9.0))
                .p(px(10.0))
                .gap(px(3.0))
                .child(caption("SELECTED DOMAIN DEV-SPLIT TELEMETRY", MUTED))
                .child(
                    body(
                        format!(
                            "{} dev cases ({} families)  ·  family-CV OOF r = {}  ·  8-seed top-B overlap = {:.1}% (min {:.1}%)",
                            dt.n_dev_admissible,
                            dt.n_dev_families,
                            fmt_signed(dt.family_cv_oof_corr, 3),
                            dt.mean_pairwise_top_b_seed_overlap * 100.0,
                            dt.min_pairwise_top_b_seed_overlap * 100.0
                        ),
                        12.4,
                        INK,
                    )
                    .tabular_nums(),
                )
        }))
        .child(gpu.teardown_notes.as_ref().map(|note| {
            body(note.clone(), 12.0, MUTED).line_height(px(17.0))
        }))
}

fn lean_certificate_card(desk: Desk, cert_opt: Option<&BundledLeanReceiptCert>) -> View {
    let lean_busy = desk.ambiguity_lean_busy.get();
    surface()
        .p(px(19.0))
        .gap(px(10.0))
        .selectable(true)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(8.0))
                .child(caption("LEAN 4 RECEIPT CERTIFICATE & AXIOM AUDIT", TEAL))
                .child(status_pill(
                    if cert_opt.is_some_and(|c| c.standard_axioms_verified) {
                        "AXIOMS: [propext, Classical.choice, Quot.sound]"
                    } else {
                        "PURE-RUST VERIFIED · READY FOR LEAN 4"
                    },
                    true,
                )),
        )
        .child(if let Some(cert) = cert_opt {
            view()
                .gap(px(8.0))
                .child(kv_audit_row(
                    "Generated Lean module",
                    cert.generated_lean_file.clone(),
                    true,
                ))
                .child(kv_audit_row(
                    "Generated Lean SHA-256",
                    short_sha(&cert.generated_lean_sha256),
                    true,
                ))
                .child(
                    view()
                        .bg(NIGHT)
                        .rounded(px(10.0))
                        .p(px(11.0))
                        .child(
                            body(cert.lean_stdout.clone(), 12.0, AQUA)
                                .font_family("monospace"),
                        ),
                )
        } else {
            view().child(body(
                "Standalone experiment receipt verified algebraically in pure Rust. Run the live Lean 4 kernel below to emit and compile `GeneratedReceiptCheck.lean` plus 2 forged negative controls (`ForgedPromotion.lean` and `ForgedBudget.lean`).",
                13.0,
                MUTED,
            ))
        })
        .child(body(
            "Theorem `Lupine.AmbiguityReceipt.validDecision_sound` proves accounting conservation and ensures `promoted = true` implies strictly positive 95% cluster-bootstrap lower bounds across all 3 controls, bounded harm (`≤ minControlHarm + 1`), and positive leave-one-family-out minimum gain.",
            12.5,
            MUTED,
        ))
        .child((!cfg!(target_arch = "wasm32")).then(|| {
            row().justify_end().child(
                press(
                    "Verify with Lean 4 kernel & negative controls",
                    move || desk.run_ambiguity_lean_verification(),
                )
                .disabled(move || desk.ambiguity_lean_busy.get())
                .bg(INK)
                .rounded(px(9.0))
                .min_h(px(38.0))
                .px(px(14.0))
                .py(px(7.0))
                .hover(|s| s.bg(TEAL))
                .when(lean_busy, |v| v.opacity(0.58))
                .child(glyph(Glyph::Check, PANEL, 15.5))
                .child(strong(
                    if lean_busy {
                        "Compiling Lean 4 + negative controls…"
                    } else {
                        "Verify with Lean 4 kernel & negative controls"
                    },
                    13.0,
                    PANEL,
                )),
            )
        }))
}

pub fn page(desk: Desk, narrow: bool) -> View {
    let camp = desk.ambiguity_campaign.get();
    let dom = selected_domain(desk);

    let main_left = view()
        .gap(px(16.0))
        .child(domain_verdict_and_gates_card(&dom))
        .child(four_arm_comparison_card(&dom))
        .child(paired_bootstrap_card(desk));

    let side_right = view()
        .gap(px(16.0))
        .child(colab_teardown_card(camp.colab_gpu_training.as_ref(), &dom))
        .child(lean_certificate_card(
            desk,
            camp.lean_receipt_certificate.as_ref(),
        ));

    view()
        .gap(px(18.0))
        .child(title(
            "3-domain ambiguity & Lean receipts",
            "Pre-registered multi-domain acquisition triage, 95% cluster-bootstrap falsification gates, 0.00 CCU/hr GPU teardown, and Lean 4 kernel certificates.",
        ))
        .child(campaign_header_card(desk, &camp))
        .child(
            view()
                .gap(px(20.0))
                .when(!narrow, |v| v.flex_row().items_start())
                .child(main_left.when(!narrow, |v| v.flex_1().min_w(px(0.0))))
                .child(side_right.when(!narrow, |v| {
                    v.w(move || px((window().width.0 * 0.34).clamp(350.0, 450.0)))
                })),
        )
}
