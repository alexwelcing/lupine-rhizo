//! Provenance, interpretation limits and instructions travel with the data.

use super::*;
use crate::study::{AUTHORS, DATA_SHA256, DATA_TITLE, DOI, LICENSE};

fn paragraph(title: &'static str, body_text: &'static str) -> View {
    view()
        .gap(px(6.0))
        .child(strong(title, 19.0, INK).role(AccessibilityRole::Header))
        .child(body(body_text, 15.0, MUTED).line_height(px(22.0)))
}

fn calculation(
    name: &'static str,
    formula: &'static str,
    outcome: &'static str,
    color: Rgba,
) -> View {
    view()
        .gap(px(6.0))
        .flex_1()
        .child(strong(name, 15.0, color))
        .child(body(formula, 14.0, ON_NIGHT).tabular_nums())
        .child(strong(outcome, 19.0, ON_NIGHT))
}

fn arithmetic() -> View {
    view()
        .bg(NIGHT)
        .rounded(px(15.0))
        .p(px(20.0))
        .gap(px(14.0))
        .child(caption("REFERENCE STUDY   /   1.5 meV LIMIT", FAINT))
        .child(
            view()
                .gap(px(20.0))
                .flex_row()
                .child(calculation(
                    "Round first",
                    "f32(frame) − f32(base)",
                    "174 outside",
                    APRICOT,
                ))
                .child(calculation(
                    "Subtract first",
                    "f32(frame − base)",
                    "0 outside",
                    AQUA,
                )),
        )
        .child(body(
            "f32 rounds to 32 bits. The original totals and reference difference use 64 bits.",
            14.0,
            FAINT,
        ))
}

fn sources(desk: Desk) -> View {
    surface().p(px(21.0)).gap(px(11.0)).selectable(true)
        .child(caption("DATA SOURCE",TEAL))
        .child(strong(DATA_TITLE,18.0,INK))
        .child(body(AUTHORS,15.0,INK))
        .child(body("Materials Cloud Archive 2026.157\nDOI 10.24435/materialscloud:6r-r1",14.0,MUTED))
        .child(row().gap(px(12.0)).flex_wrap()
            .child(external(desk,"Dataset",DOI))
            .child(external(desk,"Paper","https://arxiv.org/abs/2511.15402"))
            .child(external(desk,"CC BY 4.0",LICENSE)))
        .child(line())
        .child(body("Lupine derived the pairs, applied the filters and evaluated precision. No endorsement by the source authors is implied.",14.0,MUTED))
        .child(strong("halides.csv   ·   SHA-256",13.0,INK))
        .child(body(format!("{}\n{}", &DATA_SHA256[..32], &DATA_SHA256[32..]),13.0,MUTED).font_family("monospace"))
}

fn shortcuts() -> View {
    let modifier = if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl"
    };
    let commands = [
        ("Switch tabs", format!("{modifier} + 1 / 2 / 3 / 4 / 5")),
        ("Browse pairs, metals or samples", "←    →".into()),
        ("Open and verify", format!("{modifier} + O")),
        ("Save study or run", format!("{modifier} + S")),
        ("Stop playback", "Esc".into()),
    ];
    view()
        .gap(px(10.0))
        .child(strong("Keyboard", 18.0, INK))
        .children(commands.into_iter().map(|(name, key)| {
            row()
                .justify_between()
                .gap(px(12.0))
                .child(body(name, 14.0, MUTED))
                .child(strong(key, 14.0, INK))
        }))
}

pub fn page(desk: Desk, narrow: bool) -> View {
    let methods = view().gap(px(20.0))
        .child(arithmetic())
        .child(paragraph("Where the error enters",
            "On all 1,238 pairs, subtraction of the two rounded inputs was exact. Rounding each large total before subtracting had already discarded information. The largest discrepancy fell from 6.45938 to 0.0017824 meV when only the gap was rounded."))
        .child(paragraph("Bring your own pairs",
            "Open a UTF-8 CSV with the header base_ev,frame_ev or label,base_ev,frame_ev. Use eV per cell. The first energy is subtracted from the second. Labels may have up to 28 characters. Compare up to 2,048 pairs and 256 KiB at a time. An imported chart uses row numbers so it can show negative and zero gaps."))
        .child(paragraph("Verify all pairs",
            "A second implementation uses integers to calculate each gap from the stored 64-bit inputs. It checks rounding, the result fingerprint and the counts at your current settings. Both calculations share the parsed inputs. A matching result cannot detect a wrong unit or an inaccurate simulation."))
        .child(paragraph("How to read the plot",
            "Each point in the halide study pairs frames with identical element counts. The vertical axis shows the stored difference minus the original 64-bit gap. Diamonds have absolute error strictly greater than the tolerance. Arrow keys move in order of absolute error, largest first."))
        .child(paragraph("What the offset changes",
            "Add an equal offset to each total before rounding. In exact arithmetic the gap stays constant. Large totals can have coarser 32-bit spacing. The comparison always uses the original unshifted 64-bit gap. Reset returns to 1.5 meV and zero offset."))
        .child(line())
        .child(paragraph("How the pairs were chosen",
            "Lupine grouped 2,279 frames by composition and used the lowest total energy in each group as its reference. Ties follow file order. Frame numbers start at zero. All 1,238 non-reference pairs in 45 groups are included. The retained flag marks a separate 963-pair subset and does not filter this study."))
        .child(paragraph("Scope of the evidence",
            "The original T4 and L4 runs agreed bit for bit on single- and double-precision subtractions. The subtract-first variant was evaluated on CPU. These checks concern arithmetic on recorded cell energies. They establish neither DFT accuracy nor a migration barrier."))
        .child(paragraph("Durable run recovery (pipeline check)",
            "Open an exported dev.lupine.durable-run/v1 bundle offline in Run recovery. Lupine checks the input digest, the two 619-row shards, any mid-flight hold and replacement authorization, refused late submissions, and all 19,808 packed <dff bytes against integer significands. Download A.bin and B.bin for local replay. This arithmetic pipeline check stays outside the MLIP release gate."))
        .child(line())
        .child(paragraph("Elastic error geometry and Born-cone gating",
            "Error geometry evaluates 165 empirical cubic elastic predictions across 15 metals (8 FCC, 7 BCC) and 11 foundation MLIPs, including the 8-model MatPES 4×2 architecture-by-functional factorial ({M3GNet, TensorNet, CHGNet-MatPES, QET} × {PBE, r²SCAN}) plus MACE-MP-0, CHGNet-0.4.2 and Orb-v3. Partner labs can also open their own cubic elasticity CSV (minimum columns: material, model_id, ref_c11_gpa, ref_c12_gpa, ref_c44_gpa, pred_c11_gpa, pred_c12_gpa, pred_c44_gpa, plus optional structure, architecture, functional, a0_angstrom, supercell_k, coh_ev_per_atom), save offline-verifiable dev.lupine.error-geometry-study/v1 reports, and dispatch custom batches directly to Cloud GPU PTX verification. Because participation ratio (PR) and Rank-1 share are computed from the uncentered second-moment matrix M = (1/m) Σ r_a r_aᵀ, axis confinement is sign-invariant: an element can confine residuals tightly to one stiffness axis (high Rank-1 share) while models either agree in sign (consensus ribbon on Pt and Au) or flip sign across models (decoupled ribbon on Nb, V and Mo). Across Born-stable FCC metals in the 4×2 factorial, errors cluster by exchange-correlation functional rather than architecture (S_functional = +0.317 vs. S_architecture = −0.093, exact 70-labeling permutation p = 0.0286)."))
        .child(paragraph("Taxonomy T4 finite-strain curvature and scope limits",
            "Second-difference finite-strain curvatures (E(+δ) − 2E(0) + E(−δ)) / (V₀ δ²) amplify single-precision total-energy rounding by up to 4ε / (V₀ δ²), exceeding 48 GPa on shifted cubic supercells at δ = 0.1% (machine-checked in BornConeFiniteStrain.lean). Eleven of the 165 empirical predictions violate cubic Born mechanical stability (K > 0, C′ > 0, C₄₄ > 0) and are refused fail-closed in error-geometry-audit@v1 with zero gated residual leakage. Scope limit: these measurements characterize single-element cubic equilibrium tensors; Round-2 cross-chemistry transfer showed that a single global correction vector fails across chemical families."))
        .child(line())
        .child(paragraph("Independent dynamics check",
            "The two particles start at rest, 1.2 σ apart. One unit each of mass, length σ and energy ε gives a time unit τ = σ√(m/ε). Velocity Verlet advances 400 steps of 0.005 τ at constant particle number, volume and energy. The pair potential is 4 ε [(σ/r)¹² − (σ/r)⁶]."))
        .child(paragraph("Acceptance criteria",
            "A scalar implementation checks the distance and three energy values every five steps to 10⁻⁸ in reduced units. The maximum sampled energy drift must stay below 0.0001 ε. Lupine also compares the 81 samples to an archived LAMMPS run. This dimer is a separate test system from the halides."))
        .child(paragraph("PyTorch and TensorLean",
            "PyTorch computes the dimer forces and replays the built-in halide study at zero offset and 1.5 meV on CPU. Your imported data stays out of the simulator. Lupine compares the hash of all three gaps per pair with its own calculation. It checks the recorded Lean evidence for specific subtraction kernels by hash. The optional folder compares proof sources with that record. No Lean compiler runs here. The complete simulation has no formal proof."));
    let side = view().gap(px(21.0))
        .child(sources(desk))
        .child(paragraph("Save and verify",
            "Save study includes your entire CSV, selection, settings and results. Opening a study recomputes it offline. Even a formatting change causes a mismatch. A match shows reproducibility, without authenticating the author."))
        .child(paragraph("Local files",
            "The lab remembers your environment and paths on this computer. Save run exports a separate JSON receipt of a successful local run. Only study files can be reopened."))
        .child(line()).child(shortcuts()).child(line())
        .child(body(concat!("Lupine ",env!("CARGO_PKG_VERSION"),"   ·   Native Shell 0.9.0"),13.0,MUTED));
    view()
        .gap(px(21.0))
        .child(title(
            "Methods and sources",
            "The precision study runs offline. Local engine checks are optional.",
        ))
        .child(
            view()
                .gap(px(32.0))
                .when(!narrow, |v| v.flex_row().items_start())
                .child(methods.when(!narrow, |v| v.flex_1().min_w(px(0.0))))
                .child(side.when(!narrow, |v| {
                    // Allocate 31.8% of the window to the reference column.
                    let side_fraction = 31.8 / 100.0;
                    v.w(move || px((window().width.0 * side_fraction).clamp(340.0, 430.0)))
                })),
        )
}
