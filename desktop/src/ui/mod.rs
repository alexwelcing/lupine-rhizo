//! Native Shell views. Shared controls give keyboard focus, selected state and
//! accessible names to the same elements that handle pointer input.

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

const PAPER: Rgba = rgb(0xf5f7f4);
const INK: Rgba = rgb(0x112f32);
const MUTED: Rgba = rgb(0x536969);
const LINE: Rgba = rgb(0xdbe3df);
const BORDER: Rgba = rgb(0xc5d3ce);
const PANEL: Rgba = rgb(0xffffff);
const TEAL: Rgba = rgb(0x096a5e);
const WASH: Rgba = rgb(0xe1f3ec);
const RUST: Rgba = rgb(0xa94714);
const PEACH: Rgba = rgb(0xffecdb);
const NIGHT: Rgba = rgb(0x0b3035);
const ON_NIGHT: Rgba = rgb(0xf1faf5);
const FAINT: Rgba = rgb(0xb1cac7);
const AQUA: Rgba = rgb(0x79e6c2);
const LIME: Rgba = rgb(0xddf6a7);
const APRICOT: Rgba = rgb(0xffb16f);
const FOCUS: Rgba = rgb(0x4289cb);

fn body(s: impl IntoReactive<SharedString>, size: f32, color: Rgba) -> Text {
    text(s)
        .text_size(px(size))
        .line_height(px((size * 1.36).ceil()))
        .text_color(color)
}

fn strong(s: impl IntoReactive<SharedString>, size: f32, color: Rgba) -> Text {
    body(s, size, color).font_weight(FontWeight::SEMIBOLD)
}

fn caption(s: impl IntoReactive<SharedString>, color: Rgba) -> Text {
    strong(s, 12.0, color).letter_spacing(px(1.15))
}

fn line() -> View {
    view().h(px(1.0)).bg(LINE).flex_none()
}

fn row() -> View {
    view().flex_row().items_center()
}

fn surface() -> View {
    view()
        .bg(PANEL)
        .rounded(px(17.0))
        .border_1()
        .border_color(LINE)
}

fn brand() -> Svg {
    svg(ImageSrc::svg_markup(include_str!(
        "../../assets/lupine.svg"
    )))
    .size(px(37.0))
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
    ))).size(px(size)).text_color(tint).pointer_events(PointerEvents::None)
}

fn press(label: impl IntoReactive<SharedString>, action: impl Fn() + 'static) -> View {
    row()
        .role(AccessibilityRole::Button)
        .label(label)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .justify_center()
        .gap(px(8.0))
        .on_press(action)
        .active(|s| s.opacity(0.76))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_color(FOCUS)
                .outline_offset(px(2.0))
        })
        .disabled_style(|s| s.opacity(0.48).cursor(Cursor::Default))
}

fn action(label: &'static str, primary: bool, icon: Option<Glyph>, f: impl Fn() + 'static) -> View {
    let fg = if primary { PANEL } else { INK };
    let bg = if primary { TEAL } else { PANEL };
    let border = if primary { TEAL } else { BORDER };
    press(label, f)
        .bg(bg)
        .rounded(px(9.0))
        .border_1()
        .border_color(border)
        .min_h(px(40.0))
        .px(px(15.0))
        .py(px(8.0))
        .hover(move |s| s.bg(if primary { rgb(0x05584d) } else { WASH }))
        .child(icon.map(|i| glyph(i, fg, 17.0)))
        .child(strong(label, 14.0, fg))
}

fn symbol(label: &'static str, icon: Glyph, f: impl Fn() + 'static) -> View {
    press(label, f)
        .rounded(px(8.0))
        .size(px(34.0))
        .hover(|s| s.bg(WASH))
        .child(glyph(icon, INK, 18.0))
}

fn link(label: &'static str, f: impl Fn() + 'static) -> View {
    press(label, f)
        .min_h(px(34.0))
        .rounded(px(6.0))
        .hover(|s| s.bg(WASH))
        .px(px(4.0))
        .child(strong(label, 14.0, TEAL))
        .child(glyph(Glyph::Next, TEAL, 16.0))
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
    .min_h(px(34.0))
    .rounded(px(6.0))
    .hover(|s| s.bg(WASH))
    .px(px(4.0))
    .child(strong(label, 14.0, TEAL))
    .child(glyph(Glyph::UpRight, TEAL, 16.0))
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
            (false, true) => rgb(0x1c4548),
            (false, false) => rgb(0xe9efec),
        })
        .hover(move |s| {
            s.bg(move || match (selected(), dark) {
                (true, true) => rgb(0xebffc8),
                (true, false) => rgb(0x08584f),
                (false, true) => rgb(0x26585b),
                (false, false) => rgb(0xd6e7e0),
            })
        })
        .min_h(px(36.0))
        .px(px(13.0))
        .py(px(7.0))
        .rounded(px(7.0))
        .child(
            strong(label, 14.0, INK).text_color(move || match (selected(), dark) {
                (true, true) | (false, false) => INK,
                _ => ON_NIGHT,
            }),
        )
}

fn tabs(desk: Desk, compact: bool) -> View {
    row()
        .role(AccessibilityRole::Tablist)
        .label("Workspace")
        .gap(px(if compact { 10.0 } else { 14.0 }))
        .children(Page::ALL.map(move |page| {
            let active = move || desk.page.get() == page;
            press(page.name(), move || desk.go(page))
                .role(AccessibilityRole::Tab)
                .accessibility_state(move || AccessibilityState {
                    selected: active(),
                    ..Default::default()
                })
                .h(px(if compact { 43.0 } else { 68.0 }))
                .px(px(4.0))
                .hover(|s| s.bg(PAPER))
                .border_b(px(3.0))
                .border_b_color(move || if active() { TEAL } else { PANEL })
                .child(
                    strong(page.name(), if compact { 14.0 } else { 15.0 }, INK)
                        .text_color(move || if active() { TEAL } else { MUTED }),
                )
        }))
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
        .border_color(LINE)
        .px(px(if compact { 17.0 } else { 34.0 }))
        .child(
            row()
                .h(px(if compact { 58.0 } else { 68.0 }))
                .gap(px(if compact { 8.0 } else { 24.0 }))
                .child(
                    row()
                        .gap(px(11.0))
                        .child(brand())
                        .child(strong("Lupine", 23.0, INK).letter_spacing(px(-0.75))),
                )
                .child((!compact).then(|| tabs(desk, false)))
                .child(view().flex_1())
                .child(
                    row()
                        .gap(px(10.0))
                        .child(
                            action(
                                if compact {
                                    "Open"
                                } else {
                                    "Open trajectory, deck or run"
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
                                .rounded(px(9.0))
                                .min_h(px(40.0))
                                .px(px(14.0))
                                .hover(|s| s.bg(TEAL))
                                .child(glyph(Glyph::Save, PANEL, 17.0))
                                .child(strong(name, 14.0, PANEL)),
                        ),
                ),
        )
        .child(compact.then(|| tabs(desk, true)))
}

fn banner(desk: Desk) -> AnyElement {
    dynamic(move || {
        desk.notice.get().map(|(error, notice)| {
            let (bg, fg) = if error { (PEACH, RUST) } else { (WASH, TEAL) };
            row()
                .flex_none()
                .gap(px(12.0))
                .bg(bg)
                .px(px(24.0))
                .py(px(5.0))
                .child(
                    body(notice, 14.0, fg)
                        .flex_1()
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
        .child(
            strong(name, 33.0, INK)
                .line_height(px(43.0))
                .letter_spacing(px(-0.95))
                .role(AccessibilityRole::Header),
        )
        .child(body(note, 16.0, MUTED))
}

pub fn root(desk: Desk) -> View {
    let compact = computed(|| window().width.0 < 1160.0);
    let narrow = computed(|| window().width.0 < 1000.0);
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
                        .px(px(if narrow { 18.0 } else { 34.0 }))
                        .pt(px(24.0))
                        .pb(px(32.0))
                        .child(content.w_full().max_w(px(1420.0))),
                )
        }))
}
