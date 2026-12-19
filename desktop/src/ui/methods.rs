//! Provenance, interpretation limits, and instructions travel with the data
//! — `GOHOME` Architectural Monograph Layout.

use super::*;
use crate::study::{AUTHORS, DATA_SHA256, DATA_TITLE, DOI, LICENSE};

fn paragraph(kicker: &'static str, title_txt: &'static str, body_text: &'static str) -> View {
    view()
        .gap(px(4.0))
        .min_w(px(0.0))
        .pb(px(13.0))
        .border_b_1()
        .border_b_color(LINE)
        .child(caption(kicker, TEAL))
        .child(strong(title_txt, 17.5, INK).role(AccessibilityRole::Header))
        .child(
            body(body_text, 14.2, MUTED)
                .line_height(px(21.0))
                .min_w(px(0.0)),
        )
}

fn calculation(
    name: &'static str,
    formula_txt: &'static str,
    outcome: &'static str,
    color: Rgba,
) -> View {
    view()
        .gap(px(5.0))
        .flex_1()
        .min_w(px(200.0))
        .p(px(13.0))
        .bg(NIGHT_RAISED)
        .border_1()
        .border_color(NIGHT_MULLION)
        .border_l(px(3.0))
        .border_l_color(color)
        .child(strong(name, 14.5, color))
        .child(
            body(formula_txt, 13.0, ON_NIGHT)
                .font_family("monospace")
                .tabular_nums(),
        )
        .child(strong(outcome, 18.5, ON_NIGHT).tabular_nums())
}

fn arithmetic() -> View {
    obsidian_surface()
        .p(px(19.0))
        .gap(px(12.0))
        .child(caption(
            "PLATE 01 · REFERENCE ARITHMETIC STUDY · 1.5 MEV LIMIT",
            AQUA,
        ))
        .child(
            row()
                .gap(px(14.0))
                .flex_wrap()
                .items_stretch()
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
            13.2,
            FAINT,
        ))
}

fn sources(desk: Desk) -> View {
    surface()
        .p(px(19.0))
        .gap(px(10.0))
        .selectable(true)
        .child(caption("COLOPHON · ARCHIVAL DATA SOURCE", TEAL))
        .child(strong(DATA_TITLE, 17.0, INK))
        .child(body(AUTHORS, 14.0, INK))
        .child(body(
            "Materials Cloud Archive 2026.157\nDOI 10.24435/materialscloud:6r-r1",
            13.2,
            MUTED,
        ))
        .child(
            row()
                .gap(px(10.0))
                .flex_wrap()
                .child(external(desk, "Dataset", DOI))
                .child(external(desk, "Paper", "https://arxiv.org/abs/2511.15402"))
                .child(external(desk, "CC BY 4.0", LICENSE)),
        )
        .child(line())
        .child(body(
            "Lupine derived the pairs, applied the filters and evaluated precision. No endorsement by the source authors is implied.",
            13.2,
            MUTED,
        ))
        .child(datum_cell("HALIDES.CSV · SHA-256", DATA_SHA256.to_owned(), true))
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
    surface()
        .p(px(18.0))
        .gap(px(8.0))
        .child(caption("INSTRUMENT INDEX · KEYBOARD SHORTCUTS", TEAL))
        .child(line())
        .children(commands.into_iter().map(|(name, key)| {
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .py(px(3.5))
                .border_b_1()
                .border_b_color(LINE)
                .child(body(name, 13.2, MUTED).min_w(px(0.0)))
                .child(
                    strong(key, 12.8, INK)
                        .font_family("monospace")
                        .min_w(px(0.0)),
                )
        }))
}

pub fn page(desk: Desk, narrow: bool) -> View {
    let methods = view()
        .gap(px(16.0))
        .min_w(px(0.0))
        .child(arithmetic())
        .child(
            surface()
                .p(px(20.0))
                .gap(px(14.0))
                .child(paragraph(
                    "SECTION 01 · NUMERICAL PRECISION",
                    "Where the error enters",
                    "On all 1,238 pairs, subtraction of the two rounded inputs was exact. Rounding each large total before subtracting had already discarded information. The largest discrepancy fell from 6.45938 to 0.0017824 meV when only the gap was rounded.",
                ))
                .child(paragraph(
                    "SECTION 02 · LOCAL CSV IMPORT",
                    "Bring your own pairs",
                    "Open a UTF-8 CSV with the header base_ev,frame_ev or label,base_ev,frame_ev. Use eV per cell. The first energy is subtracted from the second. Labels may have up to 28 characters. Compare up to 2,048 pairs and 256 KiB at a time. An imported chart uses row numbers so it can show negative and zero gaps.",
                ))
                .child(paragraph(
                    "SECTION 03 · INTEGER SIGNIFICAND REPLAY",
                    "Verify all pairs",
                    "A second implementation uses integers to calculate each gap from the stored 64-bit inputs. It checks rounding, the result fingerprint and the counts at your current settings. Both calculations share the parsed inputs. A matching result cannot detect a wrong unit or an inaccurate simulation.",
                ))
                .child(paragraph(
                    "SECTION 04 · PLOT READING & OFFSET INVARIANCE",
                    "How to read the plot and offset",
                    "Each point in the halide study pairs frames with identical element counts. The vertical axis shows the stored difference minus the original 64-bit gap. Diamonds have absolute error strictly greater than the tolerance. Adding an equal offset to each total leaves exact arithmetic unchanged while exposing coarser 32-bit spacing. Reset returns to 1.5 meV and zero offset.",
                ))
                .child(paragraph(
                    "SECTION 05 · COHORT CONSTRUCTION & SCOPE",
                    "How the pairs were chosen and scope of evidence",
                    "Lupine grouped 2,279 frames by composition and used the lowest total energy in each group as its reference. All 1,238 non-reference pairs in 45 groups are included. The original T4 and L4 runs agreed bit for bit on single- and double-precision subtractions; these checks concern arithmetic on recorded cell energies and establish neither DFT accuracy nor a migration barrier.",
                ))
                .child(paragraph(
                    "SECTION 06 · PIPELINE RECOVERY",
                    "Durable run recovery (pipeline check)",
                    "Open an exported dev.lupine.durable-run/v1 bundle offline in Run recovery. Lupine checks the input digest, the two 619-row shards, any mid-flight hold and replacement authorization, refused late submissions, and all 19,808 packed <dff bytes against integer significands. Download A.bin and B.bin for local replay. This arithmetic pipeline check stays outside the MLIP release gate.",
                )),
        )
        .child(
            surface()
                .p(px(20.0))
                .gap(px(14.0))
                .child(paragraph(
                    "SECTION 07 · ELASTIC ERROR GEOMETRY",
                    "Elastic error geometry and Born-cone gating",
                    "Error geometry evaluates 165 empirical cubic elastic predictions across 15 metals (8 FCC, 7 BCC) and 11 foundation MLIPs, including the 8-model MatPES 4×2 architecture-by-functional factorial ({M3GNet, TensorNet, CHGNet-MatPES, QET} × {PBE, r²SCAN}) plus MACE-MP-0, CHGNet-0.4.2 and Orb-v3. Partner labs can open their own cubic or 6×6 Kelvin elasticity CSV, save offline-verifiable dev.lupine.error-geometry-study/v1 reports, and dispatch batches directly to Cloud GPU PTX verification. Across Born-stable FCC metals in the 4×2 factorial, errors cluster by exchange-correlation functional rather than architecture (S_functional = +0.317 vs. S_architecture = −0.093, exact 70-labeling permutation p = 0.0286).",
                ))
                .child(paragraph(
                    "SECTION 08 · TAXONOMY T4 FINITE-STRAIN CURVATURE",
                    "Second-difference rounding amplification and scope limits",
                    "Second-difference finite-strain curvatures (E(+δ) − 2E(0) + E(−δ)) / (V₀ δ²) amplify single-precision total-energy rounding by up to 4ε / (V₀ δ²), exceeding 48 GPa on shifted cubic supercells at δ = 0.1% (machine-checked in BornConeFiniteStrain.lean). Eleven of the 165 empirical predictions violate cubic Born mechanical stability (K > 0, C′ > 0, C₄₄ > 0) and are refused fail-closed in error-geometry-audit@v1 with zero gated residual leakage.",
                ))
                .child(paragraph(
                    "SECTION 09 · SYMPLECTIC DYNAMICS & TENSORLEAN",
                    "Independent dynamics check, PyTorch, and TensorLean",
                    "Two Argon particles start at rest 1.2 σ apart under Velocity Verlet (400 steps of 0.005 τ at constant NVE; maximum sampled energy drift < 0.0001 ε, checked against archived LAMMPS). PyTorch computes the dimer forces and replays the built-in halide study on CPU while checking recorded TensorLean subtraction kernel evidence by SHA-256 hash.",
                )),
        );

    let side = view()
        .gap(px(16.0))
        .min_w(px(0.0))
        .child(sources(desk))
        .child(
            surface()
                .p(px(18.0))
                .gap(px(12.0))
                .child(paragraph(
                    "ARCHIVAL INTEGRITY",
                    "Save and verify",
                    "Save study includes your entire CSV, selection, settings and results. Opening a study recomputes it offline. Even a formatting change causes a mismatch.",
                ))
                .child(paragraph(
                    "LOCAL RECEIPTS",
                    "Local files",
                    "The lab remembers your environment and paths on this computer. Save run exports a separate JSON receipt of a successful local run.",
                )),
        )
        .child(shortcuts())
        .child(
            body(
                concat!(
                    "Lupine ",
                    env!("CARGO_PKG_VERSION"),
                    "   ·   Native Shell 0.9.0   ·   GOHOME Monograph Edition"
                ),
                12.5,
                MUTED,
            )
            .font_family("monospace"),
        );

    view()
        .gap(px(18.0))
        .min_w(px(0.0))
        .child(title(
            "Methods and sources",
            "The precision study runs offline. Local engine checks are optional.",
        ))
        .child(
            view()
                .gap(px(22.0))
                .min_w(px(0.0))
                .when(!narrow, |v| v.flex_row().items_start())
                .child(methods.when(!narrow, |v| v.flex_1().min_w(px(0.0))))
                .child(side.when(!narrow, |v| {
                    let side_fraction = 31.8 / 100.0;
                    v.w(move || px((window().width.0 * side_fraction).clamp(345.0, 430.0)))
                })),
        )
}
