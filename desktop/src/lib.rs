//! Lupine's native desktop surface.

pub mod ambiguity;
pub mod byo;
pub mod cli;
pub mod cloud;
mod desk;
pub mod durable;
mod exact;
pub mod geometry;
pub mod molecule;
mod periodic;
mod record;
pub mod response;
pub mod simulator;
mod study;
mod ui;
mod validation;

use nsh_core::{desktop::WindowAttributes, element::desktop, prelude::*};

#[native_module("lupine/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

#[cfg(target_arch = "wasm32")]
fn wasm_native_registry() -> Registry {
    let mut r = Registry::ui_set("lupine/native");
    native(&mut r);
    r
}

#[cfg(target_arch = "wasm32")]
nsh_platform_web::rust_app!(
    vec![nsh_base::registry(), wasm_native_registry()],
    nsh_core::element::Root::of::<App>().app_id("dev.lupine.Lupine")
);

#[component]
pub fn App() -> impl IntoElement {
    let mut attrs = WindowAttributes::default();
    attrs.min_size = Some(Some(size(px(490.0), px(460.0))));
    desktop::set_quit_mode(nsh_core::desktop::QuitMode::LastWindowClosed);
    desktop::window()
        .id("main")
        .title("Lupine".to_owned())
        .default_size(size(px(1180.0), px(790.0)))
        .attributes(attrs)
        .restore_bounds(true)
        .content(|| match desk::Desk::new() {
            Ok(desk) => ui::root(desk),
            Err(error) => view()
                .flex_1()
                .p_8()
                .gap_4()
                .child(text("Lupine could not verify the study").text_size(px(24.0)))
                .child(text(error).role(AccessibilityRole::Alert)),
        })
}
