//! Provenance, interpretation limits, and instructions travel with the data
//! — `GOHOME` Architectural Monograph Layout.

use super::*;
use crate::study::{AUTHORS, DATA_SHA256, DATA_TITLE, DOI, LICENSE};

/// A short running head beneath the lens and index controls.
pub(super) fn folio(mark: &'static str, name: impl IntoReactive<SharedString>) -> View {
    row()
        .gap(px(10.0))
        .min_w(px(0.0))
        .child(
            strong(mark, 11.5, PANEL)
                .font_family("monospace")
                .bg(TEAL)
                .px(px(8.0))
                .py(px(4.0))
                .tabular_nums(),
        )
        .child(
            strong(name, 18.0, INK)
                .role(AccessibilityRole::Header)
                .whitespace_normal()
                .min_w(px(0.0)),
        )
}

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
        .p(px(14.0))
        .gap(px(12.0))
        .child(caption("HALIDE REPLAY   /   ±1.5 meV", AQUA))
        .child(
            row()
                .gap(px(12.0))
                .flex_wrap()
                .min_w(px(0.0))
                .w_full()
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

/// A single fixed case from the command-line audit. Cache the numbers only,
/// so opening this page again or resizing the window never repeats the sums.
fn gaussian_control() -> View {
    use lupine_atomistic::{GaussianCheck, verify_periodic_gaussian};
    use std::sync::OnceLock;

    static CHECK: OnceLock<std::result::Result<GaussianCheck, &'static str>> = OnceLock::new();
    let result = CHECK.get_or_init(|| {
        verify_periodic_gaussian(
            [6., 0., 0., 1.5, 5.5, 0., -0.8, 1., 6.5],
            [5.8, 0.7, 0.2],
            1.2,
            9,
        )
    });
    let panel = surface()
        .p(px(14.0))
        .gap(px(8.0))
        .selectable(true)
        .child(caption("OFFLINE CHECK   /   SKEW CELL", TEAL).whitespace_normal().min_w(px(0.0)))
        .child(strong("Periodic Gaussian pair", 17.5, INK)
            .role(AccessibilityRole::Header)
            .whitespace_normal().min_w(px(0.0)))
        .child(body(
            "For the unrotated skew-2 test pair, Lupine computes energy and force in real and reciprocal space. Both sums use a Gaussian width of 1.2 Å and indices from −9 to 9 on each axis.",
            13.5, MUTED,
        ).whitespace_normal().min_w(px(0.0)));
    let panel = match result {
        Ok(check) => {
            let rows = [
                ("Energy difference", check.energy_abs_error_ev, 1e-11, "eV"),
                (
                    "Largest force component difference",
                    check.force_max_abs_error_ev_per_a,
                    1e-11,
                    "eV/Å",
                ),
                (
                    "Force check by finite differences",
                    check.finite_difference_max_abs_error_ev_per_a,
                    1e-8,
                    "eV/Å",
                ),
            ];
            let passed = rows.iter().all(|(_, error, limit, _)| error <= limit);
            let (status, color) = if passed {
                ("All three differences are within tolerance", SAGE)
            } else {
                ("One or more differences exceed tolerance", RUST)
            };
            panel
                .child(
                    strong(status, 13.5, color)
                        .whitespace_normal()
                        .min_w(px(0.0)),
                )
                .children(rows.into_iter().map(|(name, error, limit, units)| {
                    view()
                        .min_w(px(0.0))
                        .border_t_1()
                        .border_t_color(LINE)
                        .pt(px(6.0))
                        .child(body(name, 13.0, MUTED).whitespace_normal().min_w(px(0.0)))
                        .child(
                            strong(
                                format!("{error:.3e} {units}   ·   limit {limit:.0e} {units}"),
                                13.0,
                                if error <= limit { INK } else { RUST },
                            )
                            .tabular_nums()
                            .whitespace_normal()
                            .min_w(px(0.0)),
                        )
                }))
        }
        Err(reason) => panel.child(
            strong(format!("Check unavailable. {reason}"), 13.5, RUST)
                .whitespace_normal()
                .min_w(px(0.0)),
        ),
    };
    panel
        .child(line())
        .child(body(
            "This checks numerical agreement for one synthetic pair. It cannot establish the physical accuracy of a potential or validate a loaded trajectory.",
            13.2, MUTED,
        ).whitespace_normal().min_w(px(0.0)))
        .child(body(
            "For all six cases, including rotations and cutoff changes, run this command in a terminal.",
            13.2, MUTED,
        ).whitespace_normal().min_w(px(0.0)))
        .child(strong("lupinectl gln-check", 13.0, TEAL)
            .font_family("monospace").whitespace_normal().min_w(px(0.0)))
}

fn sources(desk: Desk) -> View {
    surface()
        .p(px(14.0))
        .gap(px(10.0))
        .selectable(true)
        .child(caption("SOURCE   /   LITHIUM HALIDES", TEAL))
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
                .flex_wrap().min_w(px(0.0)).w_full()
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

fn shortcuts(desk: Desk) -> View {
    let modifier = if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl"
    };
    surface()
        .p(px(14.0))
        .gap(px(6.0))
        .child(caption("FOUR LENSES   /   KEYBOARD INDEX", TEAL))
        .child(body(
            "Open any page below, or press the matching shortcut.",
            12.5,
            MUTED,
        ))
        .children(Page::ALL.into_iter().enumerate().map(move |(index, page)| {
            let title = match page {
                Page::Simulator => "Observatory",
                Page::Study => "Precision & PTX",
                Page::Geometry => "Elastic matrix",
                Page::Ambiguity => "Falsification",
                Page::Recovery => "Durable runs",
                Page::Lab => "Ar₂ engine",
                Page::Methods => "Colophon",
                Page::Periodic => "Periodic Modes",
            };
            press(format!("Open {title}"), move || desk.go(page))
                .min_w(px(0.0))
                .w_full()
                .min_h(px(30.0))
                .border_t_1()
                .border_t_color(LINE)
                .justify_between()
                .hover(|s| s.bg(WASH))
                .child(strong(page.spatial_lens().roman(), 12.2, MUTED).w(px(24.0)))
                .child(
                    strong(title, 13.2, TEAL)
                        .flex_1()
                        .min_w(px(0.0))
                        .whitespace_normal(),
                )
                .child(
                    strong(format!("{modifier} + {}", index + 1), 12.0, INK)
                        .font_family("monospace"),
                )
        }))
        .child(line())
        .children(
            [
                ("Step through data", "←    →".to_owned()),
                ("Open file", format!("{modifier} + O")),
                ("Save study or run", format!("{modifier} + S")),
                ("Pause and close drawers", "Esc".to_owned()),
            ]
            .into_iter()
            .map(|(name, key)| {
                row()
                    .min_w(px(0.0))
                    .w_full()
                    .gap(px(8.0))
                    .child(
                        body(name, 13.0, MUTED)
                            .flex_1()
                            .min_w(px(0.0))
                            .whitespace_normal(),
                    )
                    .child(strong(key, 12.0, INK).font_family("monospace"))
            }),
        )
}

pub fn page(desk: Desk, narrow: bool) -> View {
    let narrow = narrow && window().width.0 < 900.0;
    let methods = view()
        .gap(px(12.0))
        .min_w(px(0.0))
        .child(arithmetic())
        .child(gaussian_control())
        .child(
            surface()
                .p(px(14.0))
                .gap(px(12.0))
                .child(paragraph(
                    "SECTION 01 · NUMERICAL PRECISION",
                    "Where the error enters",
                    "On all 1,238 halide pairs, subtraction of the two rounded inputs was exact. Rounding each large total before subtracting had already discarded information. The largest discrepancy fell from 6.45938 to 0.0017824 meV when only the gap was rounded.",
                ))
                .child(paragraph(
                    "SECTION 02 · LOCAL CSV IMPORT",
                    "Bring your own pairs",
                    "Open a UTF-8 CSV with the header base_ev,frame_ev or label,base_ev,frame_ev. Use eV per cell. The first energy is subtracted from the second. Labels may have up to 28 characters. Compare up to 2,048 pairs and 256 KiB at a time. An imported chart uses row numbers so it can show negative and zero gaps.",
                ))
                .child(paragraph(
                    "SECTION 03 · INTEGER SIGNIFICAND REPLAY",
                    "Verify all pairs",
                    "A second calculation uses integers to reconstruct each gap from the stored 64-bit inputs. It checks rounding, the result fingerprint and the counts at your current settings. Both calculations share the parsed inputs. A matching result cannot detect a wrong unit or an inaccurate simulation.",
                ))
                .child(paragraph(
                    "SECTION 04 · PLOT READING & OFFSET INVARIANCE",
                    "How to read the plot and offset",
                    "Each point in the halide study pairs frames with identical element counts. The vertical axis shows the stored difference minus the original 64-bit gap. Diamonds have absolute error strictly greater than the tolerance. Adding an equal offset to each total leaves exact arithmetic unchanged while exposing coarser 32-bit spacing. Reset returns to 1.5 meV and zero offset.",
                ))
                .child(paragraph(
                    "SECTION 05 · COHORT CONSTRUCTION & SCOPE",
                    "How the pairs were chosen and scope of evidence",
                    "Lupine grouped 2,279 frames by composition and used the lowest total energy in each group as its reference. All 1,238 non-reference pairs in 45 groups are included. The original T4 and L4 runs agreed bit for bit on the subtractions. This checks arithmetic on recorded energies. DFT accuracy and migration barriers need separate evidence.",
                ))
                .child(paragraph(
                    "SECTION 06 · PIPELINE RECOVERY",
                    "Durable run recovery (pipeline check)",
                    "Open a saved halide run offline in Durable runs. Lupine checks the input digest, the two 619-row shards, any mid-flight hold and replacement authorization, refused late submissions, and all 19,808 packed <dff bytes against integer significands. Download A.bin and B.bin for local replay. This arithmetic pipeline check stays outside the MLIP release gate.",
                )),
        )
        .child(
            surface()
                .p(px(14.0))
                .gap(px(12.0))
                .child(paragraph(
                    "SECTION 07 · ELASTIC ERROR GEOMETRY",
                    "How to compare stiffness errors",
                    "The elastic matrix compares measurements on a model and a chosen reference. Match the property, units, crystal and functional before comparing errors. A hatched entry flags a reference that remains unsettled. The earlier 165-cell benchmark is a separate cohort. A later test did not reproduce the functional clustering result.",
                ))
                .child(paragraph(
                    "SECTION 08 · TAXONOMY T4 FINITE-STRAIN CURVATURE",
                    "Second-difference rounding amplification and scope limits",
                    "Second-difference finite-strain curvatures (E(+δ) − 2E(0) + E(−δ)) / (V₀ δ²) amplify single-precision total-energy rounding by up to 4ε / (V₀ δ²), exceeding 48 GPa on shifted cubic supercells at δ = 0.1% (machine-checked in BornConeFiniteStrain.lean). Eleven of the 165 empirical predictions violate cubic Born mechanical stability (K > 0, C′ > 0, C₄₄ > 0) and are refused fail-closed in error-geometry-audit@v1 with zero gated residual leakage.",
                ))
                .child(paragraph(
                    "SECTION 09 · SYMPLECTIC DYNAMICS & TENSORLEAN",
                    "Independent dynamics check, PyTorch, and TensorLean",
                    "Two argon particles start at rest 1.2 σ apart. Velocity Verlet advances the NVE simulation for 400 steps of 0.005 τ. The maximum sampled energy drift stayed below 0.0001 ε in the archived comparison with LAMMPS. PyTorch computes the dimer forces and replays the built-in halide study on CPU while checking recorded TensorLean subtraction kernel evidence by SHA-256 hash.",
                )),
        );

    let side = view()
        .gap(px(12.0))
        .min_w(px(0.0))
        .child(shortcuts(desk))
        .child(sources(desk))
        .child(
            surface()
                .p(px(14.0))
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

        .child(
            body(
                concat!(
                    "Lupine ",
                    env!("CARGO_PKG_VERSION"),
                    "   ·   Native Shell 0.9.0"
                ),
                12.5,
                MUTED,
            )
            .font_family("monospace"),
        );

    view()
        .gap(px(12.0))
        .min_w(px(0.0))
        .child(folio("IV · 03", "Methods and sources"))
        .child(
            view()
                .gap(px(12.0))
                .min_w(px(0.0))
                .when(!narrow, |v| v.flex_row().items_start())
                .child(methods.when(!narrow, |v| v.flex_1().min_w(px(0.0))))
                .child(side.when(!narrow, |v| {
                    let side_fraction = 0.31;
                    v.w(move || px((window().width.0 * side_fraction).clamp(312.0, 393.0)))
                })),
        )
}
