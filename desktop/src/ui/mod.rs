//! Native Shell views — `GOHOME` 4-Zone Spatial Atrium & Bluebonnet Edition (`Lupine v1.2.0`).
//! Shared controls give keyboard focus, selected state, and accessible names to the same
//! elements that handle pointer input, governed by continuous `1px` structural mullions,
//! above-the-fold 4D specimen visibility, and zero-overflow Taffy flex invariants.

mod ambiguity;
mod charts;
mod geometry;
mod lab;
mod methods;
pub mod molecule;
mod periodic;
mod precision;
mod recovery;
mod simulator;

use crate::desk::{Desk, Page, SpatialLens};
use nsh_core::{element::ImageSrc, prelude::*};

// ─── Canonical GOHOME Archival Print & Bluebonnet Material Tokens ────────────
const PAPER: Rgba = rgb(0xf3f0e8);
const PANEL: Rgba = rgb(0xfaf8f3);
const PAPER_WASH: Rgba = rgb(0xe8e3d6);
const INK: Rgba = rgb(0x12171e);
const MUTED: Rgba = rgb(0x525b66);
const LINE: Rgba = rgb(0xcfc9bc);
const BORDER: Rgba = rgb(0xb5aea0);
const TEAL: Rgba = rgb(0x1d3b72);
const COBALT_HOVER: Rgba = rgb(0x142a54);
const WASH: Rgba = rgb(0xe6ecf5);
const SAGE: Rgba = rgb(0x3b5e42);
const SAGE_WASH: Rgba = rgb(0xe4ece4);
const RUST: Rgba = rgb(0xb63a22);
const PEACH: Rgba = rgb(0xf6e7e3);
const NIGHT: Rgba = rgb(0x0b131b);
const NIGHT_RAISED: Rgba = rgb(0x121d28);
const NIGHT_KEY: Rgba = rgb(0x172432);
const NIGHT_KEY_HOVER: Rgba = rgb(0x213245);
const NIGHT_MULLION: Rgba = rgb(0x263648);
const ON_NIGHT: Rgba = rgb(0xf2f4f7);
const FAINT: Rgba = rgb(0x97a4b5);
const AQUA: Rgba = rgb(0x6bc4e8);
const LIME: Rgba = rgb(0xe6c875);
const APRICOT: Rgba = rgb(0xe58a54);
const FOCUS: Rgba = rgb(0x2e56a6);

fn body(s: impl IntoReactive<SharedString>, size: f32, color: Rgba) -> Text {
    text(s)
        .text_size(px(size))
        .line_height(px((size * 1.38).ceil()))
        .text_color(color)
}

fn strong(s: impl IntoReactive<SharedString>, size: f32, color: Rgba) -> Text {
    body(s, size, color).font_weight(FontWeight::SEMIBOLD)
}

fn caption(s: impl IntoReactive<SharedString>, color: Rgba) -> Text {
    strong(s, 11.2, color).letter_spacing(px(1.1))
}

fn line() -> View {
    view().h(px(1.0)).bg(LINE).flex_none()
}

fn row() -> View {
    view().flex_row().items_center()
}

/// Crisp `0px`-radius architectural vellum drafting bay framed by a `1px` load-bearing mullion.
fn surface() -> View {
    view()
        .bg(PANEL)
        .rounded(px(0.0))
        .border_1()
        .border_color(BORDER)
        .min_w(px(0.0))
}

/// Razor-sharp `0px`-radius Obsidian specimen aperture (`#0B131B`) framed by a `1px` rule.
fn obsidian_surface() -> View {
    view()
        .bg(NIGHT)
        .rounded(px(0.0))
        .border_1()
        .border_color(NIGHT_MULLION)
        .min_w(px(0.0))
}

/// Rectilinear `0px` architectural verification / refusal stamp (zero `999px` pill bubbles).
fn arch_stamp(label: impl Into<String>, verified: bool) -> View {
    let (bg, border, fg) = if verified {
        (SAGE_WASH, SAGE, SAGE)
    } else {
        (PEACH, RUST, RUST)
    };
    row()
        .bg(bg)
        .rounded(px(0.0))
        .border_1()
        .border_color(border)
        .px(px(8.0))
        .py(px(3.0))
        .gap(px(5.5))
        .min_w(px(0.0))
        .child(verified.then(|| glyph(Glyph::Check, fg, 12.5)))
        .child(strong(label.into(), 11.0, fg).letter_spacing(px(0.75)))
}

/// Rectilinear `0px` dark-aperture stamp for Obsidian specimen plates.
fn night_stamp(label: impl Into<String>, accent: Rgba) -> View {
    row()
        .bg(NIGHT_RAISED)
        .rounded(px(0.0))
        .border_1()
        .border_color(accent.alpha(0.55))
        .px(px(8.0))
        .py(px(2.5))
        .gap(px(5.0))
        .min_w(px(0.0))
        .child(caption(label.into(), accent))
}

/// Formats a 64-character hex digest into two clean 32-character lines so it never exceeds `~230px`.
fn fmt_sha64_lines(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() == 64 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        format!("{}\n{}", &trimmed[..32], &trimmed[32..])
    } else {
        s.to_owned()
    }
}

/// Overflow-proof 2-line stacked architectural datum cell (`SMALL-CAPS KICKER` above `TABULAR VALUE`).
fn datum_cell(label: &'static str, value: String, mono: bool) -> View {
    let formatted = if mono { fmt_sha64_lines(&value) } else { value };
    let val_el = strong(formatted, 12.8, INK)
        .tabular_nums()
        .whitespace_normal()
        .min_w(px(0.0));
    let val_el = if mono {
        val_el.font_family("monospace")
    } else {
        val_el
    };
    view()
        .w_full()
        .min_w(px(0.0))
        .py(px(6.0))
        .gap(px(2.0))
        .border_b_1()
        .border_b_color(LINE)
        .child(caption(label, MUTED).min_w(px(0.0)))
        .child(val_el)
}

fn brand_sized(sz: f32) -> Svg {
    svg(ImageSrc::svg_markup(include_str!(
        "../../assets/lupine.svg"
    )))
    .size(px(sz))
}

#[allow(dead_code)]
fn brand() -> Svg {
    brand_sized(32.0)
}

#[derive(Clone, Copy)]
enum Glyph {
    Open,
    Save,
    Back,
    Forward,
    Next,
    UpRight,
    Close,
    Reset,
    Play,
    Pause,
    Check,
    Down,
    Up,
}

fn glyph(kind: Glyph, tint: Rgba, size: f32) -> Svg {
    let d = match kind {
        Glyph::Open => "M3 17V5a1 1 0 0 1 1-1h5l3 3h8a1 1 0 0 1 1 1v1M3 19h16l3-8H6l-3 8Z",
        Glyph::Save => "M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5",
        Glyph::Back => "m15 6-6 6 6 6",
        Glyph::Forward => "m9 6 6 6-6 6",
        Glyph::Next => "M4 12h16m-7-7 7 7-7 7",
        Glyph::UpRight => "M5 19 18 6M7 6h11v11",
        Glyph::Close => "m6 6 12 12M6 18 18 6",
        Glyph::Reset => "M4 10a8 8 0 1 1 2 8M4 4v6h6",
        Glyph::Play => "M7 4v16l13-8Z",
        Glyph::Pause => "M8 5v14M16 5v14",
        Glyph::Check => "m4 13 5 5L20 6",
        Glyph::Down => "M5 12h14",
        Glyph::Up => "M5 12h14m-7-7v14",
    };
    svg(ImageSrc::svg_markup(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="{d}"/></svg>"#
    )))
    .size(px(size))
    .text_color(tint)
    .pointer_events(PointerEvents::None)
}

fn press(label: impl IntoReactive<SharedString>, action: impl Fn() + 'static) -> View {
    row()
        .role(AccessibilityRole::Button)
        .label(label)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .justify_center()
        .gap(px(7.0))
        .on_press(action)
        .active(|s| s.opacity(0.78))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_color(FOCUS)
                .outline_offset(px(2.0))
        })
        .disabled_style(|s| s.opacity(0.46).cursor(Cursor::Default))
}

fn action(label: &'static str, primary: bool, icon: Option<Glyph>, f: impl Fn() + 'static) -> View {
    let fg = if primary { PANEL } else { INK };
    let bg = if primary { TEAL } else { PANEL };
    let border = if primary { TEAL } else { BORDER };
    press(label, f)
        .bg(bg)
        .rounded(px(1.5))
        .border_1()
        .border_color(border)
        .min_h(px(36.0))
        .px(px(13.0))
        .py(px(6.5))
        .hover(move |s| s.bg(if primary { COBALT_HOVER } else { WASH }))
        .child(icon.map(|i| glyph(i, fg, 15.5)))
        .child(strong(label, 13.2, fg))
}

fn symbol(label: &'static str, icon: Glyph, f: impl Fn() + 'static) -> View {
    press(label, f)
        .rounded(px(1.5))
        .size(px(32.0))
        .hover(|s| s.bg(WASH))
        .child(glyph(icon, INK, 16.5))
}

fn link(label: &'static str, f: impl Fn() + 'static) -> View {
    press(label, f)
        .min_h(px(32.0))
        .rounded(px(1.5))
        .hover(|s| s.bg(WASH))
        .px(px(6.0))
        .child(strong(label, 13.5, TEAL))
        .child(glyph(Glyph::Next, TEAL, 15.0))
}

fn external(desk: Desk, label: &'static str, url: &'static str) -> View {
    press(label, move || {
        desk.owner_task(async move {
            if !open_url(url).await {
                desk.error(format!("Open this address in your browser: {url}"));
            }
        });
    })
    .role(AccessibilityRole::Link)
    .min_h(px(32.0))
    .rounded(px(1.5))
    .hover(|s| s.bg(WASH))
    .px(px(6.0))
    .child(strong(label, 13.5, TEAL))
    .child(glyph(Glyph::UpRight, TEAL, 15.0))
}

fn switch(
    label: &'static str,
    selected: impl Fn() -> bool + Copy + 'static,
    action: impl Fn() + 'static,
    dark: bool,
) -> View {
    press(label, action)
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..Default::default()
        })
        .bg(move || match (selected(), dark) {
            (true, true) => LIME,
            (true, false) => TEAL,
            (false, true) => NIGHT_KEY,
            (false, false) => PAPER_WASH,
        })
        .border_1()
        .border_color(move || match (selected(), dark) {
            (true, true) => LIME,
            (true, false) => TEAL,
            (false, true) => NIGHT_MULLION,
            (false, false) => BORDER,
        })
        .hover(move |s| {
            s.bg(move || match (selected(), dark) {
                (true, true) => rgb(0xf0d68c),
                (true, false) => COBALT_HOVER,
                (false, true) => NIGHT_KEY_HOVER,
                (false, false) => WASH,
            })
        })
        .min_h(px(32.0))
        .px(px(11.0))
        .py(px(5.0))
        .rounded(px(1.5))
        .child(
            strong(label, 13.0, INK).text_color(move || match (selected(), dark) {
                (true, true) | (false, false) => INK,
                _ => ON_NIGHT,
            }),
        )
}

fn save_label_for_page(page: Page) -> &'static str {
    match page {
        Page::Simulator => "Save comparison",
        Page::Periodic => "Save mode study",
        Page::Ambiguity => "Save receipt",
        Page::Lab | Page::Recovery => "Save run",
        Page::Study | Page::Geometry | Page::Methods => "Save study",
    }
}

fn active_specimen_datum_text(desk: Desk) -> String {
    match desk.page.get() {
        Page::Periodic => {
            let s = desk.mode.get();
            let item = &desk.periodic.cases[s.row];
            format!("{} · {} atoms · {}³", item.id, item.atoms, s.grid)
        }
        Page::Simulator => {
            let comp = desk.simulator_comparison.get();
            let step = desk.selected_sim_step.get();
            let sha = &comp.doc.initial_structure_commitment_sha256;
            let sha_short = &sha[..sha.len().min(12)];
            if let Some(meta) = desk.active_byo_summary.get() {
                format!(
                    "BYOE · {} · {} atoms ({}) · SHA-256 {sha_short}…",
                    meta.filename, comp.doc.atom_count, comp.doc.system_formula
                )
            } else {
                format!(
                    "{} · {} atoms · Step {}/{} · SHA-256 {sha_short}…",
                    comp.doc.system_formula,
                    comp.doc.atom_count,
                    step,
                    comp.max_steps()
                )
            }
        }
        Page::Lab => desk.with_samples(|data| {
            let s = data.get(desk.step.get()).copied();
            match s {
                Some(cur) => format!(
                    "Ar₂ Symplectic NVE · Step {}/400 · r = {:.4} σ · H = {:.5} ε",
                    cur.step, cur.separation, cur.total
                )
                .replace('-', "−"),
                None => "Ar₂ Symplectic NVE · 2 atoms".to_owned(),
            }
        }),
        Page::Geometry => desk.geometry_study.with(|g| {
            let idx = desk
                .selected_element
                .get()
                .min(g.elements.len().saturating_sub(1));
            let el = g
                .elements
                .get(idx)
                .map(|r| format!("{} ({})", r.element, r.structure.to_uppercase()))
                .unwrap_or_else(|| "Elastic matrix".into());
            let atlas = crate::response::atlas();
            format!(
                "{el} · {} models measured on {} crystals · SHA-256 {}…",
                atlas.models.len(),
                atlas.materials.len(),
                &crate::response::sha256()[..12]
            )
        }),
        Page::Study => desk.analysis.with(|s| {
            format!(
                "{} energy pairs · {} → {} outside {:.1} meV · SHA-256 {}…",
                s.rows.len(),
                s.round_first.outside_tolerance,
                s.subtract_first.outside_tolerance,
                s.settings.tolerance_mev,
                &s.output_sha256[..s.output_sha256.len().min(12)]
            )
        }),
        Page::Ambiguity => desk.ambiguity_campaign.with(|c| {
            format!(
                "{} held-out cases · {}/{} promoted · 0.00 CCU/hr teardown · SHA-256 {}…",
                c.total_held_out_cases,
                c.promoted_domains_count,
                c.domains.len(),
                &c.file_sha256[..c.file_sha256.len().min(12)]
            )
        }),
        Page::Recovery => desk.durable_run.with(|r| {
            format!(
                "Durable run {} · {} parts verified · SHA-256 {}…",
                r.bundle.run.run_id,
                r.parts.len(),
                &r.file_sha256[..r.file_sha256.len().min(12)]
            )
        }),
        Page::Methods => format!(
            "Lupine {} · Native Shell 0.9.0 · Tisi et al. Materials Cloud CC BY 4.0",
            env!("CARGO_PKG_VERSION")
        ),
    }
}

fn sub_spine_link(desk: Desk, target: Page, code: &'static str, title: &'static str) -> View {
    let active = move || desk.page.get() == target;
    press(format!("{code} {title}"), move || desk.go(target))
        .role(AccessibilityRole::Tab)
        .accessibility_state(move || AccessibilityState {
            selected: active(),
            ..Default::default()
        })
        .w_full()
        .min_w(px(0.0))
        .justify_start()
        .pl(px(18.0))
        .pr(px(8.0))
        .py(px(4.5))
        .gap(px(6.0))
        .rounded(px(0.0))
        .bg(move || if active() { PANEL } else { PAPER })
        .border_l(px(2.0))
        .border_l_color(move || if active() { TEAL } else { LINE })
        .hover(|s| s.bg(WASH))
        .child(
            strong(code, 10.2, TEAL)
                .font_family("monospace")
                .text_color(move || if active() { TEAL } else { MUTED }),
        )
        .child(
            strong(title, 11.4, INK)
                .min_w(px(0.0))
                .text_color(move || if active() { INK } else { MUTED }),
        )
}

/// Zone 1 — Left Architectural Physical-Scale & Lens Spine (`176px` desktop / `52px` compact rail).
fn zone1_scale_spine(desk: Desk, compact_rail: bool) -> View {
    let save_disabled = move || {
        desk.file_busy.get() || (desk.page.get() == Page::Lab && desk.slot().result.get().is_none())
    };
    let save_name = move || save_label_for_page(desk.page.get());

    let seal = if compact_rail {
        view()
            .w_full()
            .items_center()
            .py(px(8.0))
            .gap(px(2.0))
            .border_b_1()
            .border_b_color(BORDER)
            .child(brand_sized(26.0))
            .child(
                strong("v1.2", 9.6, MUTED)
                    .font_family("monospace")
                    .tabular_nums(),
            )
    } else {
        row()
            .w_full()
            .min_w(px(0.0))
            .gap(px(9.0))
            .px(px(12.0))
            .py(px(10.0))
            .border_b_1()
            .border_b_color(BORDER)
            .child(brand_sized(29.0))
            .child(
                view()
                    .min_w(px(0.0))
                    .gap(px(0.5))
                    .child(strong("LUPINE", 15.5, INK).letter_spacing(px(0.6)))
                    .child(
                        strong("EDITION 1.2 · B18", 9.4, MUTED)
                            .font_family("monospace")
                            .letter_spacing(px(0.5)),
                    ),
            )
    };

    let mut lenses_col = view()
        .w_full()
        .min_w(px(0.0))
        .role(AccessibilityRole::Tablist)
        .label("Spatial Scale Lenses");

    for lens in SpatialLens::ALL {
        let is_active = move || desk.page.get().spatial_lens() == lens;
        if compact_rail {
            lenses_col = lenses_col.child(
                press(
                    format!(
                        "{} · {} ({})",
                        lens.roman(),
                        lens.title(),
                        lens.scale_ruler()
                    ),
                    move || desk.go_lens(lens),
                )
                .role(AccessibilityRole::Tab)
                .accessibility_state(move || AccessibilityState {
                    selected: is_active(),
                    ..Default::default()
                })
                .flex_col()
                .items_center()
                .justify_center()
                .w_full()
                .min_h(px(48.0))
                .py(px(5.0))
                .gap(px(1.5))
                .rounded(px(0.0))
                .bg(move || if is_active() { WASH } else { PANEL })
                .border_b_1()
                .border_b_color(LINE)
                .border_l(px(3.0))
                .border_l_color(move || if is_active() { RUST } else { PANEL })
                .hover(|s| s.bg(WASH))
                .child(
                    strong(lens.roman(), 12.2, INK)
                        .text_color(move || if is_active() { TEAL } else { INK }),
                )
                .child(
                    strong(lens.rail_code(), 9.0, MUTED)
                        .font_family("monospace")
                        .text_color(move || if is_active() { TEAL } else { MUTED }),
                ),
            );
        } else {
            lenses_col = lenses_col
                .child(
                    view()
                        .w_full()
                        .min_w(px(0.0))
                        .px(px(11.0))
                        .pt(px(7.0))
                        .pb(px(2.0))
                        .bg(PAPER)
                        .border_b_1()
                        .border_b_color(LINE)
                        .child(
                            strong(format!("┼ {}", lens.scale_ruler()), 9.3, MUTED)
                                .font_family("monospace")
                                .letter_spacing(px(0.4))
                                .min_w(px(0.0)),
                        ),
                )
                .child(
                    press(format!("{} · {}", lens.roman(), lens.title()), move || {
                        desk.go_lens(lens)
                    })
                    .role(AccessibilityRole::Tab)
                    .accessibility_state(move || AccessibilityState {
                        selected: is_active(),
                        ..Default::default()
                    })
                    .w_full()
                    .min_w(px(0.0))
                    .justify_start()
                    .px(px(10.0))
                    .py(px(8.0))
                    .gap(px(6.0))
                    .rounded(px(0.0))
                    .bg(move || if is_active() { WASH } else { PANEL })
                    .border_b_1()
                    .border_b_color(BORDER)
                    .border_l(px(3.0))
                    .border_l_color(move || if is_active() { RUST } else { PANEL })
                    .hover(|s| s.bg(WASH))
                    .child(
                        strong(format!("{} · {}", lens.roman(), lens.title()), 11.5, INK)
                            .letter_spacing(px(0.45))
                            .min_w(px(0.0))
                            .text_color(move || if is_active() { TEAL } else { INK }),
                    ),
                )
                .child(dynamic(move || {
                    if desk.page.get().spatial_lens() != lens {
                        return None;
                    }
                    match lens {
                        SpatialLens::Observatory => Some(
                            view()
                                .w_full()
                                .min_w(px(0.0))
                                .border_b_1()
                                .border_b_color(BORDER)
                                .child(sub_spine_link(desk, Page::Simulator, "01", "Live 4D Stage"))
                                .child(sub_spine_link(desk, Page::Lab, "02", "Ar₂ Engine")),
                        ),
                        SpatialLens::LedgerProofs => Some(
                            view()
                                .w_full()
                                .min_w(px(0.0))
                                .border_b_1()
                                .border_b_color(BORDER)
                                .child(sub_spine_link(desk, Page::Ambiguity, "01", "Falsification"))
                                .child(sub_spine_link(desk, Page::Recovery, "02", "Durable Runs"))
                                .child(sub_spine_link(desk, Page::Methods, "03", "Colophon")),
                        ),
                        SpatialLens::ElasticMatrix
                        | SpatialLens::PrecisionPtx
                        | SpatialLens::Periodic => None,
                    }
                }));
        }
    }

    let footer = if compact_rail {
        view()
            .w_full()
            .items_center()
            .p(px(6.0))
            .gap(px(6.0))
            .border_t_1()
            .border_t_color(BORDER)
            .child(
                press("Open trajectory or study", move || desk.open_study())
                    .disabled(move || desk.file_busy.get())
                    .size(px(36.0))
                    .rounded(px(0.0))
                    .border_1()
                    .border_color(BORDER)
                    .bg(PAPER)
                    .hover(|s| s.bg(WASH))
                    .child(glyph(Glyph::Open, INK, 15.5)),
            )
            .child(
                press(save_name, move || desk.save())
                    .disabled(save_disabled)
                    .size(px(36.0))
                    .rounded(px(0.0))
                    .border_1()
                    .border_color(INK)
                    .bg(INK)
                    .hover(|s| s.bg(TEAL).border_color(TEAL))
                    .child(glyph(Glyph::Save, PANEL, 15.5)),
            )
    } else {
        let ptx_label = crate::simulator::bundled_ptx_certificate_manifest().map_or_else(
            |_| "PTX UNAVAILABLE".to_string(),
            |manifest| {
                let verified = manifest
                    .kernels
                    .iter()
                    .filter(|k| k.verdict == "VERIFIED_PTX")
                    .count();
                format!("{verified}/{} PTX · LEAN 4", manifest.kernels.len())
            },
        );
        view()
            .w_full()
            .min_w(px(0.0))
            .p(px(10.0))
            .gap(px(6.0))
            .border_t_1()
            .border_t_color(BORDER)
            .child(
                view()
                    .w_full()
                    .min_w(px(0.0))
                    .bg(SAGE_WASH)
                    .border_1()
                    .border_color(SAGE)
                    .px(px(7.0))
                    .py(px(4.0))
                    .gap(px(1.0))
                    .child(
                        strong("0 CLOUD COORDS", 9.6, SAGE)
                            .font_family("monospace")
                            .letter_spacing(px(0.4)),
                    )
                    .child(
                        strong(ptx_label, 9.4, SAGE)
                            .font_family("monospace")
                            .letter_spacing(px(0.35)),
                    ),
            )
            .child(
                press("Open trajectory, CSV, or study", move || desk.open_study())
                    .disabled(move || desk.file_busy.get())
                    .w_full()
                    .min_w(px(0.0))
                    .min_h(px(32.0))
                    .px(px(8.0))
                    .rounded(px(0.0))
                    .border_1()
                    .border_color(BORDER)
                    .bg(PAPER)
                    .hover(|s| s.bg(WASH))
                    .child(glyph(Glyph::Open, INK, 14.0))
                    .child(strong("Open / Drop…", 12.0, INK)),
            )
            .child(
                press(save_name, move || desk.save())
                    .disabled(save_disabled)
                    .w_full()
                    .min_w(px(0.0))
                    .min_h(px(32.0))
                    .px(px(8.0))
                    .rounded(px(0.0))
                    .border_1()
                    .border_color(INK)
                    .bg(INK)
                    .hover(|s| s.bg(TEAL).border_color(TEAL))
                    .child(glyph(Glyph::Save, PANEL, 14.0))
                    .child(strong(save_name, 12.0, PANEL)),
            )
    };

    view()
        .w(px(if compact_rail { 52.0 } else { 176.0 }))
        .h_full()
        .flex_none()
        .bg(PANEL)
        .border_r_1()
        .border_color(BORDER)
        .justify_between()
        .overflow_hidden()
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .child(view().w_full().min_w(px(0.0)).child(seal).child(lenses_col)),
        )
        .child(footer)
}

/// Zone 2 — Top `38px` Precision Datum & Intake Bar.
fn zone2_top_datum_bar(desk: Desk, show_ws_stamp: bool) -> View {
    row()
        .w_full()
        .min_w(px(0.0))
        .min_h(px(38.0))
        .flex_none()
        .bg(PANEL)
        .border_b_1()
        .border_color(BORDER)
        .px(px(12.0))
        .py(px(4.0))
        .justify_between()
        .flex_wrap()
        .gap(px(8.0))
        .child(
            row()
                .flex_1()
                .min_w(px(180.0))
                .gap(px(7.0))
                .child(
                    strong(move || desk.page.get().spatial_lens().roman(), 10.8, PANEL)
                        .bg(TEAL)
                        .px(px(5.5))
                        .py(px(1.5)),
                )
                .child(
                    body(move || active_specimen_datum_text(desk), 11.8, INK)
                        .font_family("monospace")
                        .tabular_nums()
                        .flex_1()
                        .min_w(px(0.0))
                        .whitespace_normal(),
                ),
        )
        .child(
            row()
                .gap(px(6.0))
                .flex_wrap()
                .min_w(px(0.0))
                .child(
                    press("Toggle specimens & presets catalog", move || {
                        if desk.page.get_untracked() != Page::Simulator {
                            desk.go(Page::Simulator);
                            desk.simulator_presets_open.set(true);
                        } else {
                            desk.simulator_presets_open.update(|v| *v = !*v);
                        }
                        if desk.simulator_presets_open.get_untracked() {
                            desk.byo_drawer_open.set(false);
                        }
                    })
                    .accessibility_state(move || AccessibilityState {
                        expanded: Some(desk.simulator_presets_open.get()),
                        ..Default::default()
                    })
                    .min_h(px(28.0))
                    .px(px(9.5))
                    .py(px(3.0))
                    .rounded(px(0.0))
                    .border_1()
                    .border_color(move || {
                        if desk.simulator_presets_open.get() {
                            TEAL
                        } else {
                            BORDER
                        }
                    })
                    .bg(move || {
                        if desk.simulator_presets_open.get() {
                            TEAL
                        } else {
                            PAPER_WASH
                        }
                    })
                    .hover(move |s| {
                        s.bg(move || {
                            if desk.simulator_presets_open.get() {
                                COBALT_HOVER
                            } else {
                                WASH
                            }
                        })
                    })
                    .child(strong("Specimens ▾", 11.6, INK).text_color(move || {
                        if desk.simulator_presets_open.get() {
                            PANEL
                        } else {
                            INK
                        }
                    })),
                )
                .child(
                    press(
                        "Toggle BYOE drop & lupinectl / serve-ipi drawer",
                        move || {
                            if desk.page.get_untracked() != Page::Simulator {
                                desk.go(Page::Simulator);
                                desk.byo_drawer_open.set(true);
                            } else {
                                desk.byo_drawer_open.update(|v| *v = !*v);
                            }
                            if desk.byo_drawer_open.get_untracked() {
                                desk.simulator_presets_open.set(false);
                            }
                        },
                    )
                    .accessibility_state(move || AccessibilityState {
                        expanded: Some(desk.byo_drawer_open.get()),
                        ..Default::default()
                    })
                    .min_h(px(28.0))
                    .px(px(9.5))
                    .py(px(3.0))
                    .rounded(px(0.0))
                    .border_1()
                    .border_color(move || {
                        if desk.byo_drawer_open.get() {
                            TEAL
                        } else {
                            BORDER
                        }
                    })
                    .bg(move || {
                        if desk.byo_drawer_open.get() {
                            TEAL
                        } else {
                            PAPER_WASH
                        }
                    })
                    .hover(move |s| {
                        s.bg(move || {
                            if desk.byo_drawer_open.get() {
                                COBALT_HOVER
                            } else {
                                WASH
                            }
                        })
                    })
                    .child(strong("BYOE / serve-ipi ▾", 11.6, INK).text_color(move || {
                        if desk.byo_drawer_open.get() {
                            PANEL
                        } else {
                            INK
                        }
                    })),
                )
                .child(show_ws_stamp.then(|| {
                    dynamic(move || {
                        let ws_live =
                            desk.molecule_ui.on_site_status.get().is_some_and(|s| {
                                s.contains("127.0.0.1") || s.contains("WebSocket")
                            });
                        Some(if ws_live {
                            arch_stamp("● 127.0.0.1 WS LIVE", true)
                        } else {
                            row()
                                .bg(PAPER)
                                .border_1()
                                .border_color(LINE)
                                .px(px(7.5))
                                .py(px(3.0))
                                .child(
                                    strong("127.0.0.1 · 0 CLOUD BYTES", 10.4, MUTED)
                                        .font_family("monospace"),
                                )
                        })
                    })
                })),
        )
}

/// Top 3-part sub-lens index bar for `IV · LEDGER & PROOFS` (`01 FALSIFICATION | 02 DURABLE RUNS | 03 COLOPHON`).
fn ledger_sub_index_bar(desk: Desk) -> View {
    const ITEMS: [(&str, Page); 3] = [
        ("01 · FALSIFICATION (547 CASES)", Page::Ambiguity),
        ("02 · DURABLE GPU RUNS", Page::Recovery),
        ("03 · COLOPHON & SOURCES", Page::Methods),
    ];
    row()
        .w_full()
        .min_w(px(0.0))
        .flex_none()
        .flex_wrap()
        .bg(PANEL)
        .border_b_1()
        .border_color(BORDER)
        .px(px(14.0))
        .py(px(5.0))
        .gap(px(6.0))
        .child(caption("LEDGER INDEX:", MUTED))
        .children(ITEMS.map(move |(lbl, target)| {
            switch(
                lbl,
                move || desk.page.get() == target,
                move || desk.go(target),
                false,
            )
        }))
}

fn banner(desk: Desk) -> AnyElement {
    dynamic(move || {
        desk.notice.get().map(|(error, notice)| {
            let (bg, border, fg) = if error {
                (PEACH, RUST, RUST)
            } else {
                (WASH, TEAL, TEAL)
            };
            row()
                .flex_none()
                .w_full()
                .min_w(px(0.0))
                .gap(px(12.0))
                .bg(bg)
                .border_b_1()
                .border_b_color(border)
                .px(px(16.0))
                .py(px(5.0))
                .child(
                    body(notice, 12.8, fg)
                        .flex_1()
                        .min_w(px(0.0))
                        .whitespace_normal()
                        .role(AccessibilityRole::Alert),
                )
                .child(symbol("Dismiss message", Glyph::Close, move || {
                    desk.notice.set(None)
                }))
        })
    })
}

fn title(name: impl IntoReactive<SharedString>, note: impl IntoReactive<SharedString>) -> View {
    view()
        .gap(px(4.0))
        .min_w(px(0.0))
        .pb(px(13.0))
        .border_b_1()
        .border_b_color(BORDER)
        .child(
            strong(name, 26.0, INK)
                .line_height(px(32.0))
                .letter_spacing(px(-0.65))
                .role(AccessibilityRole::Header),
        )
        .child(body(note, 14.0, MUTED).min_w(px(0.0)))
}

pub fn root(desk: Desk) -> View {
    let viewport_locked = computed(|| window().width.0 >= 900.0 && window().height.0 >= 620.0);
    // A narrow stage wraps the camera and comparison tools onto separate
    // lines. Let the whole column scroll if the fixed stage and tools no
    // longer fit. Drawers must also stay reachable at every window height.
    let scroll_stage = computed(move || {
        window().height.0 < 880.0
            || window().width.0 < 1024.0
            || desk.optics_drawer_open.get()
            || desk.simulator_presets_open.get()
            || desk.byo_drawer_open.get()
            || desk.notice.get().is_some()
    });
    let compact_rail = computed(|| window().width.0 < 1150.0);
    let show_ws_stamp = computed(|| window().width.0 >= 1120.0);
    let right_col_wide = computed(|| window().width.0 >= 1260.0);
    let inner_narrow = computed(|| {
        let w = window().width.0;
        let spine = if w < 900.0 {
            0.0
        } else if w < 1150.0 {
            52.0
        } else {
            176.0
        };
        (w - spine) < 1140.0
    });

    // Saving a study must work even when the WebGL stage is unmounted.
    let root = view().flex_1().size_full().bg(PAPER).overflow_hidden();
    #[cfg(target_arch = "wasm32")]
    let root = root.child(
        nsh_core::element::native("lupine-download")
            .size(px(0.0))
            .prop("request", move || desk.download_request.get()),
    );
    root.on_file_drop(move |ev: &FileDropEvent| desk.handle_native_file_drop(ev))
        .child(dynamic(move || {
            let locked = viewport_locked.get();
            let rail = compact_rail.get();
            let ws_badge = show_ws_stamp.get();
            let narrow = inner_narrow.get();
            let wide_marg = right_col_wide.get();
            let page = desk.page.get();

            if !locked {
                // Responsive vertical scroll fallback below 900px mobile / ultra-short heights
                return view()
                    .flex_1()
                    .size_full()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .child(zone2_top_datum_bar(desk, false))
                    .child(
                        row()
                            .w_full()
                            .min_w(px(0.0))
                            .flex_none()
                            .flex_wrap()
                            .bg(PANEL)
                            .border_b_1()
                            .border_color(BORDER)
                            .px(px(10.0))
                            .py(px(4.0))
                            .gap(px(4.0))
                            .children(SpatialLens::ALL.map(move |lens| {
                                switch(
                                    lens.title(),
                                    move || desk.page.get().spatial_lens() == lens,
                                    move || desk.go_lens(lens),
                                    false,
                                )
                            })),
                    )
                    .child(banner(desk))
                    .child(simulator::specimens_slide_drawer(desk))
                    .child(simulator::byo_slide_drawer(desk, true))
                    .child(
                        (page.spatial_lens() == SpatialLens::LedgerProofs)
                            .then(|| ledger_sub_index_bar(desk)),
                    )
                    .child(
                        scroll()
                            .key(format!("mobile-{page:?}"))
                            .flex_1()
                            .min_h(px(0.0))
                            .w_full()
                            .child(
                                view()
                                    .w_full()
                                    .min_w(px(0.0))
                                    .p(px(12.0))
                                    .gap(px(12.0))
                                    .child(match page {
                                        Page::Simulator => view()
                                            .w_full()
                                            .min_w(px(0.0))
                                            .gap(px(12.0))
                                            .child(simulator::atrium_center_bay(desk, false))
                                            .child(simulator::atrium_right_marginalia(desk)),
                                        Page::Lab => view()
                                            .w_full()
                                            .min_w(px(0.0))
                                            .gap(px(12.0))
                                            .child(lab::atrium_center_bay(desk, false))
                                            .child(lab::atrium_right_marginalia(desk)),
                                        Page::Geometry => geometry::page(desk, true),
                                        Page::Study => precision::page(desk, true),
                                        Page::Ambiguity => ambiguity::page(desk, true),
                                        Page::Recovery => recovery::page(desk, true),
                                        Page::Methods => methods::page(desk, true),
                                        Page::Periodic => periodic::page(desk),
                                    }),
                            ),
                    );
            }

            let workspace = match page {
                Page::Simulator | Page::Lab => {
                    let center = if page == Page::Simulator && scroll_stage.get() {
                        view().flex_1().w_full().min_h(px(0.0)).child(
                            scroll()
                                .key("stage-tools")
                                .flex_1()
                                .min_h(px(0.0))
                                .w_full()
                                .child(simulator::atrium_center_bay(desk, false)),
                        )
                    } else if page == Page::Simulator {
                        simulator::atrium_center_bay(desk, true)
                    } else {
                        lab::atrium_center_bay(desk, true)
                    };
                    let marginalia = if page == Page::Simulator {
                        simulator::atrium_right_marginalia(desk)
                    } else {
                        lab::atrium_right_marginalia(desk)
                    };
                    let marg_w = if wide_marg { 356.0 } else { 312.0 };
                    row()
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full()
                        .min_w(px(0.0))
                        .items_stretch()
                        .overflow_hidden()
                        .child(
                            view()
                                .flex_1()
                                .h_full()
                                .min_h(px(0.0))
                                .min_w(px(0.0))
                                .p(px(7.0))
                                .bg(PAPER)
                                .overflow_hidden()
                                .child(center),
                        )
                        .child(
                            view()
                                .w(px(marg_w))
                                .h_full()
                                .min_h(px(0.0))
                                .flex_none()
                                .bg(PANEL)
                                .border_l_1()
                                .border_color(BORDER)
                                .overflow_hidden()
                                .child(
                                    scroll()
                                        .key(format!("marg-{page:?}"))
                                        .flex_1()
                                        .min_h(px(0.0))
                                        .w_full()
                                        .child(
                                            view()
                                                .w_full()
                                                .min_w(px(0.0))
                                                .p(px(11.0))
                                                .child(marginalia),
                                        ),
                                ),
                        )
                }
                Page::Geometry
                | Page::Study
                | Page::Ambiguity
                | Page::Recovery
                | Page::Methods
                | Page::Periodic => {
                    let content = match page {
                        Page::Geometry => geometry::page(desk, narrow),
                        Page::Study => precision::page(desk, narrow),
                        Page::Ambiguity => ambiguity::page(desk, narrow),
                        Page::Recovery => recovery::page(desk, narrow),
                        Page::Methods => methods::page(desk, narrow),
                        Page::Periodic => periodic::page(desk),
                        Page::Simulator | Page::Lab => unreachable!(),
                    };
                    view()
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .child(
                            (page.spatial_lens() == SpatialLens::LedgerProofs)
                                .then(|| ledger_sub_index_bar(desk)),
                        )
                        .child(
                            scroll()
                                .key(format!("atrium-{page:?}"))
                                .flex_1()
                                .min_h(px(0.0))
                                .w_full()
                                .child(
                                    view()
                                        .w_full()
                                        .min_w(px(0.0))
                                        .items_center()
                                        .px(px(if narrow { 16.0 } else { 24.0 }))
                                        .py(px(16.0))
                                        .child(content.w_full().max_w(px(1420.0)).min_w(px(0.0))),
                                ),
                        )
                }
            };

            row()
                .flex_1()
                .size_full()
                .min_w(px(0.0))
                .items_stretch()
                .overflow_hidden()
                .child(zone1_scale_spine(desk, rail))
                .child(
                    view()
                        .flex_1()
                        .h_full()
                        .min_h(px(0.0))
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .child(zone2_top_datum_bar(desk, ws_badge))
                        .child(banner(desk))
                        .child(simulator::specimens_slide_drawer(desk))
                        .child(simulator::byo_slide_drawer(desk, narrow))
                        .child(workspace),
                )
        }))
}
