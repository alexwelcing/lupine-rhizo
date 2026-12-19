//! Native Shell views — `GOHOME` Architectural Monograph & Bluebonnet Edition (`Lupine v1.0.0`).
//! Shared controls give keyboard focus, selected state, and accessible names to the same
//! elements that handle pointer input, governed by continuous `1px` structural mullions
//! and zero-overflow Taffy flex invariants.

mod ambiguity;
mod charts;
mod geometry;
mod lab;
mod methods;
pub mod molecule;
mod precision;
mod recovery;
mod simulator;

use crate::desk::{Desk, Page};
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

fn brand() -> Svg {
    svg(ImageSrc::svg_markup(include_str!(
        "../../assets/lupine.svg"
    )))
    .size(px(36.0))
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

fn tabs(desk: Desk, compact: bool) -> View {
    let base = row()
        .role(AccessibilityRole::Tablist)
        .label("Workspace")
        .gap(px(if compact { 6.0 } else { 12.0 }))
        .children(Page::ALL.map(move |page| {
            let active = move || desk.page.get() == page;
            press(page.name(), move || desk.go(page))
                .role(AccessibilityRole::Tab)
                .accessibility_state(move || AccessibilityState {
                    selected: active(),
                    ..Default::default()
                })
                .h(px(if compact { 38.0 } else { 62.0 }))
                .px(px(6.0))
                .hover(|s| s.bg(PAPER))
                .border_b(px(2.5))
                .border_b_color(move || if active() { TEAL } else { PANEL })
                .child(
                    strong(page.name(), if compact { 13.2 } else { 14.0 }, INK)
                        .text_color(move || if active() { TEAL } else { MUTED }),
                )
        }));
    if compact {
        base.flex_wrap()
            .min_w(px(0.0))
            .border_t_1()
            .border_t_color(LINE)
    } else {
        base
    }
}

fn header(desk: Desk, compact: bool) -> View {
    let disabled = move || {
        desk.file_busy.get() || (desk.page.get() == Page::Lab && desk.slot().result.get().is_none())
    };
    let name = move || match desk.page.get() {
        Page::Simulator => "Save comparison",
        Page::Ambiguity => "Save receipt",
        Page::Lab | Page::Recovery => "Save run",
        Page::Study | Page::Geometry | Page::Methods => "Save study",
    };
    view()
        .bg(PANEL)
        .flex_none()
        .border_b_1()
        .border_color(BORDER)
        .px(px(if compact { 18.0 } else { 32.0 }))
        .child(
            row()
                .h(px(if compact { 56.0 } else { 62.0 }))
                .gap(px(if compact { 10.0 } else { 20.0 }))
                .child(
                    row()
                        .gap(px(10.0))
                        .child(brand())
                        .child(
                            view()
                                .gap(px(0.0))
                                .child(strong("Lupine", 21.0, INK).letter_spacing(px(-0.65)))
                                .child(caption("SPECIMEN DESK · v1.0", MUTED)),
                        ),
                )
                .child((!compact).then(|| tabs(desk, false)))
                .child(view().flex_1().min_w(px(0.0)))
                .child(
                    row()
                        .gap(px(8.0))
                        .child(
                            action(
                                if compact {
                                    "Open…"
                                } else {
                                    "Open trajectory / run…"
                                },
                                false,
                                Some(Glyph::Open),
                                move || desk.open_study(),
                            )
                            .label(
                                "Open an atomistic trajectory (.extxyz, .lammpstrj, OUTCAR, .lptraj), LAMMPS deck, study, or durable run",
                            )
                            .disabled(move || desk.file_busy.get()),
                        )
                        .child(
                            press(name, move || desk.save())
                                .disabled(disabled)
                                .bg(INK)
                                .rounded(px(1.5))
                                .border_1()
                                .border_color(INK)
                                .min_h(px(36.0))
                                .px(px(13.0))
                                .hover(|s| s.bg(TEAL).border_color(TEAL))
                                .child(glyph(Glyph::Save, PANEL, 15.5))
                                .child(strong(name, 13.2, PANEL)),
                        ),
                ),
        )
        .child(compact.then(|| tabs(desk, true)))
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
                .gap(px(12.0))
                .bg(bg)
                .border_b_1()
                .border_b_color(border)
                .px(px(24.0))
                .py(px(6.0))
                .child(
                    body(notice, 13.5, fg)
                        .flex_1()
                        .min_w(px(0.0))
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
            strong(name, 30.0, INK)
                .line_height(px(37.0))
                .letter_spacing(px(-0.8))
                .role(AccessibilityRole::Header),
        )
        .child(body(note, 15.0, MUTED))
}

pub fn root(desk: Desk) -> View {
    let compact = computed(|| window().width.0 < 1500.0);
    let narrow = computed(|| window().width.0 < 1180.0);
    view()
        .flex_1()
        .bg(PAPER)
        .on_file_drop(move |ev: &FileDropEvent| desk.handle_native_file_drop(ev))
        .child(dynamic(move || header(desk, compact.get())))
        .child(banner(desk))
        .child(dynamic(move || {
            let narrow = narrow.get();
            let page = desk.page.get();
            let content = match page {
                Page::Simulator => simulator::page(desk, narrow),
                Page::Study => precision::page(desk, narrow),
                Page::Geometry => geometry::page(desk, narrow),
                Page::Ambiguity => ambiguity::page(desk, narrow),
                Page::Recovery => recovery::page(desk, narrow),
                Page::Lab => lab::page(desk, narrow),
                Page::Methods => methods::page(desk, narrow),
            };
            scroll()
                .key(format!("{page:?}"))
                .flex_1()
                .min_h(px(0.0))
                .child(
                    view()
                        .items_center()
                        .px(px(if narrow { 18.0 } else { 32.0 }))
                        .pt(px(22.0))
                        .pb(px(32.0))
                        .child(content.w_full().max_w(px(1440.0)).min_w(px(0.0))),
                )
        }))
}
