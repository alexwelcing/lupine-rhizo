#![forbid(unsafe_code)]
//! Dual-engine 3D Atomistic & Invariant Stage for `Lupine Desktop v0.9.0`.
//!
//! - On WebAssembly (`wasm32`) when `!mol.webgl_fallback.get()`: mounts the
//!   registered `<lupi-stage>` WebGL2/Three.js native custom element using the
//!   canonical `"scene"` (`preset_lptraj` | `inline_lptraj_b64` | `metal_unit_cell`
//!   | `dimer` | `redacted_invariant`) and `"state"` JSON contract, handling
//!   `"selectAtom"` and `"fallbackNeeded"` events.
//! - On native Desktop (`not(wasm32)`) or when `mol.webgl_fallback.get()` is
//!   `true`: mounts a pure-Rust interactive 3D `CanvasView` with Shoemake
//!   quaternion arcball drag-orbit, wheel zoom, analytical frontmost sphere
//!   hit-testing, `CanvasGradient::radial` CPK shading (`<= 420` atoms;
//!   `batch_size = 8` Direct2D-safe disc batches above `420` atoms during drag),
//!   `GhostDiff` / `SplitLockstep` / `ActiveOnly` comparisons, `T4` force-error
//!   arrows, `CALM γ` corona rings & lock border, PKA / $\mathrm{Li}^+$
//!   worldline trails, pulsing `RUST` $r_{\min}$ close-contact chords,
//!   `Li6PS5Cl` 3D barrier-elevation arch (`FP64` vs `10⁵`-atom `FP32` plank vs
//!   `CHGNet` `−4.64 meV` sunken trough), and Tier C `<RedactedInvariantStage />`.

use super::*;
use crate::{
    desk::{Desk, Series},
    geometry::CurvaturePrecision,
    molecule::{
        CALM_GAMMA_LOCK_THRESHOLD, CLOSE_CONTACT_CHORD_THRESHOLD_A, CameraPreset, DualArmSnapshot,
        LptrajArchive, LupiSceneSource, MetalShearScene, ProjectedPoint, RedactedInvariantSnapshot,
        ResolvedSimulatorTrajectory, SelectedAtomHud, StageCompareMode, StageProjector,
        UNIT_CELL_EDGES, arcball_drag_quat, auto_stage_compare_mode, dist3, element_info,
        encode_base64, encode_lupi_live_deep_link, quat_rotate_vec3, resolve_simulator_trajectory,
        unit_cell_vertices,
    },
    simulator::SimulatorComparison,
};
use lupine_engines::Sample;
use nsh_core::{
    canvas::{
        CanvasGradient, CanvasTextAlign as TextAlign, CanvasTextBaseline as TextBaseline, LineCap,
    },
    file_dialog::FileFilter,
    picker::{FilePickRequest, PickedStatus},
};
use serde_json::{Value, json};
use std::{
    f32::consts::{PI, TAU},
    sync::Arc,
};

#[derive(Clone, Copy)]
pub struct MoleculeUiState {
    pub mode_override: Signal<Option<StageCompareMode>>,
    pub camera_quat: Signal<[f32; 4]>,
    pub camera_zoom: Signal<f32>,
    pub camera_preset: Signal<CameraPreset>,
    pub camera_nonce: Signal<u64>,
    pub selected_atom: Signal<Option<SelectedAtomHud>>,
    pub show_unit_cell: Signal<bool>,
    pub show_t4_vectors: Signal<bool>,
    pub show_calm_halos: Signal<bool>,
    pub show_trails: Signal<bool>,
    pub supercell_100k_scale: Signal<bool>,
    pub shear_delta: Signal<f64>,
    pub ptx_spotlight: Signal<Option<String>>,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub webgl_fallback: Signal<bool>,
    pub on_site_lptraj: Signal<Option<OnSiteLptrajSlot>>,
    pub on_site_status: Signal<Option<String>>,
    pub on_site_ws_target: Signal<String>,
    pub download_request: Signal<Option<(u64, String, String, String)>>,
}

pub type OnSiteLptrajSlot = Arc<(String, Vec<u8>, LptrajArchive)>;

impl Default for MoleculeUiState {
    fn default() -> Self {
        Self::new()
    }
}

impl MoleculeUiState {
    pub fn new() -> Self {
        Self {
            mode_override: signal(None),
            camera_quat: signal(CameraPreset::Iso.quaternion()),
            camera_zoom: signal(1.0),
            camera_preset: signal(CameraPreset::Iso),
            camera_nonce: signal(0),
            selected_atom: signal(None),
            show_unit_cell: signal(true),
            show_t4_vectors: signal(true),
            show_calm_halos: signal(true),
            show_trails: signal(true),
            supercell_100k_scale: signal(false),
            shear_delta: signal(0.0004),
            ptx_spotlight: signal(None),
            webgl_fallback: signal(false),
            on_site_lptraj: signal(None),
            on_site_status: signal(None),
            on_site_ws_target: signal(String::new()),
            download_request: signal(None),
        }
    }

    pub fn apply_camera_preset(self, preset: CameraPreset) {
        self.camera_preset.set(preset);
        self.camera_quat.set(preset.quaternion());
        self.camera_nonce.update(|n| *n = n.wrapping_add(1));
    }

    pub fn fit_camera(self) {
        self.camera_zoom.set(1.0);
        self.camera_quat
            .set(self.camera_preset.get_untracked().quaternion());
        self.camera_nonce.update(|n| *n = n.wrapping_add(1));
    }
}

/// Resolves the active compare mode (`mode_override` when set, else automatic
/// `SplitLockstep` for `"md_nve"` / `max_disp >= 1.5 Å` and `GhostDiff` for
/// `"relaxation"`, `"neb_barrier"`, and `"elastic_strain"`).
pub fn effective_compare_mode(
    override_mode: Option<StageCompareMode>,
    comp: &SimulatorComparison,
    max_disp_a: f32,
) -> StageCompareMode {
    override_mode.unwrap_or_else(|| auto_stage_compare_mode(&comp.doc.problem_profile, max_disp_a))
}

// ---------------------------------------------------------------------------
// Canonical <lupi-stage> WebComponent JSON Contract Builders
// ---------------------------------------------------------------------------

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn build_simulator_scene_json(
    comp: &SimulatorComparison,
    resolved: &ResolvedSimulatorTrajectory,
) -> Value {
    match resolved {
        ResolvedSimulatorTrajectory::BundledPreset {
            preset, raw_bytes, ..
        } => {
            let b64 = encode_base64(raw_bytes);
            json!({
                "kind": "preset_lptraj",
                "preset_id": preset.id(),
                "url": format!("./trajectories/{}.lptraj", preset.id()),
                "b64": b64,
                "inline_lptraj_b64": encode_base64(raw_bytes),
                "problem_profile": comp.doc.problem_profile,
                "system_formula": comp.doc.system_formula,
                "atom_count": comp.doc.atom_count,
                "initial_sha256": comp.doc.initial_structure_commitment_sha256,
                "default_mode": auto_stage_compare_mode(&comp.doc.problem_profile, 0.0).id(),
            })
        }
        ResolvedSimulatorTrajectory::OnSiteLptraj {
            label, raw_bytes, ..
        } => {
            let b64 = encode_base64(raw_bytes);
            json!({
                "kind": "inline_lptraj_b64",
                "label": label,
                "b64": b64,
                "inline_lptraj_b64": encode_base64(raw_bytes),
                "problem_profile": comp.doc.problem_profile,
                "system_formula": comp.doc.system_formula,
                "atom_count": comp.doc.atom_count,
                "initial_sha256": comp.doc.initial_structure_commitment_sha256,
                "default_mode": auto_stage_compare_mode(&comp.doc.problem_profile, 0.0).id(),
            })
        }
        ResolvedSimulatorTrajectory::RedactedInvariant(proxy) => json!({
            "kind": "redacted_invariant",
            "comparison_id": proxy.comparison_id,
            "system_formula": proxy.system_formula,
            "atom_count": proxy.atom_count,
            "problem_profile": proxy.problem_profile,
            "initial_sha256": comp.doc.initial_structure_commitment_sha256,
            "passive_r_min_a": proxy.passive_r_min_a,
            "active_r_min_a": proxy.active_r_min_a,
            "zbl_overlap_floor_a": proxy.zbl_overlap_floor_a,
            "passive_born_gpa": proxy.passive_born_min_eigen_gpa,
            "active_born_gpa": proxy.active_born_min_eigen_gpa,
            "born_min_eigen_gpa": proxy.active_born_min_eigen_gpa,
            "passive_t4_mev": proxy.passive_t4_erasure_mev,
            "active_t4_mev": proxy.active_t4_erasure_mev,
            "t4_erasure_mev": proxy.passive_t4_erasure_mev,
            "calm_gamma": proxy.calm_gamma,
            "calm_locked": proxy.calm_locked,
        }),
    }
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn build_metal_scene_json(scene: &MetalShearScene) -> Value {
    json!({
        "kind": "metal_unit_cell",
        "symbol": scene.element,
        "element": scene.element,
        "atomic_number": scene.primary_z,
        "structure": scene.structure,
        "is_afm_b2": scene.is_afm_b2,
        "afm_b2": scene.is_afm_b2,
        "a0_angstrom": scene.a0_angstrom,
        "shear_delta": scene.shear_delta,
        "visual_d": scene.visual_d,
        "precision": scene.precision_id(),
        "cell0": scene.cell0,
        "cell": scene.sheared_cell,
        "atomic_numbers": scene.atomic_numbers,
        "spins": scene.spins,
        "undeformed_positions": scene.undeformed_pos,
        "positions": scene.sheared_pos,
        "cprime_fp64_gpa": scene.cprime_fp64_gpa,
        "cprime_fp32_gpa": scene.cprime_fp32_gpa,
        "cprime_dft_r2scan_gpa": scene.dft_r2scan_cprime_gpa.unwrap_or(scene.ref_cprime_gpa),
        "dft_r2scan_cprime_gpa": scene.dft_r2scan_cprime_gpa,
        "born_stable_fp64": scene.cprime_fp64_gpa > 0.0,
        "born_stable_fp32": scene.cprime_fp32_gpa > 0.0,
        "calm_gamma": scene.calm_gamma,
        "calm_locked": scene.calm_locked,
    })
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn build_dimer_scene_json(sample: Sample, initial_total: f64) -> Value {
    json!({
        "kind": "dimer",
        "atomic_number": 18,
        "sigma_angstrom": 3.405,
        "step": sample.step,
        "time_tau": sample.time,
        "separation_sigma": sample.separation,
        "separations_sigma": [sample.separation],
        "potential_eps": sample.potential,
        "energies_epsilon": [sample.potential],
        "kinetic_eps": sample.kinetic,
        "total_eps": sample.total,
        "energy_drift_micro_eps": (sample.total - initial_total) * 1.0e6,
    })
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
#[allow(clippy::too_many_arguments)]
pub fn build_stage_state_json(
    step: usize,
    max_step: usize,
    playing: bool,
    mode: StageCompareMode,
    mol: MoleculeUiState,
) -> Value {
    json!({
        "step": step,
        "max_step": max_step,
        "max_steps": max_step,
        "playing": playing,
        "mode": mode.id(),
        "compare_mode": mode.id(),
        "camera_preset": mol.camera_preset.get().id(),
        "camera_quat": mol.camera_quat.get(),
        "camera_zoom": mol.camera_zoom.get(),
        "camera_nonce": mol.camera_nonce.get(),
        "selected_atom": mol.selected_atom.get().map(|s| s.atom_index),
        "show_unit_cell": mol.show_unit_cell.get(),
        "show_t4_vectors": mol.show_t4_vectors.get(),
        "show_calm_halos": mol.show_calm_halos.get(),
        "show_trails": mol.show_trails.get(),
        "supercell_100k_scale": mol.supercell_100k_scale.get(),
        "shear_delta": mol.shear_delta.get(),
        "shear_magnify": 25.0,
        "ptx_spotlight": mol.ptx_spotlight.get(),
        "on_site_ws_target": mol.on_site_ws_target.get(),
        "download_request": mol.download_request.get().map(|(nonce, filename, mime, b64)| json!({
            "nonce": nonce,
            "filename": filename,
            "mime": mime,
            "b64": b64,
        })),
    })
}

#[cfg(target_arch = "wasm32")]
fn handle_lupi_native_event(
    ev: &NativeEvent,
    mol: MoleculeUiState,
    resolve_hud: impl Fn(usize) -> Option<SelectedAtomHud>,
) {
    match ev.name.as_ref() {
        "fallbackNeeded" | "fallback_needed" => {
            mol.webgl_fallback.set(true);
        }
        "onSiteWsStatus" => {
            let status = ev
                .data
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("info");
            let host = ev
                .data
                .get("host")
                .and_then(Value::as_str)
                .unwrap_or("127.0.0.1");
            let atoms = ev.data.get("atoms").and_then(Value::as_u64);
            let frames = ev.data.get("frames").and_then(Value::as_u64);
            let msg = match (status, atoms, frames) {
                ("streaming", Some(na), Some(nf)) => format!(
                    "Live 127.0.0.1 LPT1 stream active ({host} · {na} atoms · {nf} frames · 0 cloud bytes)."
                ),
                ("connected", _, _) => {
                    format!(
                        "Connected to on-site loopback WebSocket {host} — awaiting LPT1 frames…"
                    )
                }
                ("error", _, _) => {
                    let detail = ev
                        .data
                        .get("detail")
                        .or_else(|| ev.data.get("error"))
                        .and_then(Value::as_str)
                        .unwrap_or("connection refused or invalid token");
                    format!("Loopback WebSocket ({host}): {detail}")
                }
                _ => format!("Loopback WebSocket ({host}): {status}"),
            };
            mol.on_site_status.set(Some(msg));
        }
        "selectAtom" | "select_atom" => {
            let idx_opt = ev
                .data
                .get("atom_index")
                .or_else(|| ev.data.get("index"))
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            match idx_opt {
                Some(idx) => {
                    if let Some(hud) = resolve_hud(idx) {
                        mol.selected_atom.set(Some(hud));
                    } else {
                        let z = ev
                            .data
                            .get("atomic_number")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(14) as u8;
                        mol.selected_atom.set(Some(SelectedAtomHud {
                            atom_index: idx,
                            atomic_number: z,
                            symbol: element_info(z).symbol.to_owned(),
                            passive_pos: [0.0, 0.0, 0.0],
                            active_pos: [0.0, 0.0, 0.0],
                            disp_a: ev
                                .data
                                .get("disp_a")
                                .and_then(|v| v.as_f64())
                                .unwrap_or(0.0) as f32,
                            t4_df_ev_a: [0.0, 0.0, 0.0],
                            t4_df_norm_ev_a: ev
                                .data
                                .get("t4_df_norm_ev_a")
                                .or_else(|| ev.data.get("t4_df_ev_a"))
                                .and_then(|v| v.as_f64())
                                .unwrap_or(0.0) as f32,
                            calm_gamma: ev
                                .data
                                .get("calm_gamma")
                                .and_then(|v| v.as_f64())
                                .unwrap_or(0.0) as f32,
                        }));
                    }
                }
                None => mol.selected_atom.set(None),
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Compact Stage Pill Controls & Helpers
// ---------------------------------------------------------------------------

fn fmt_minus(s: String) -> String {
    s.replace('-', "−")
}

fn pill(
    label: &'static str,
    selected: impl Fn() -> bool + Copy + 'static,
    on_click: impl Fn() + 'static,
) -> View {
    press(label, on_click)
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..Default::default()
        })
        .bg(move || if selected() { LIME } else { rgb(0x163d41) })
        .hover(move |s| {
            s.bg(move || {
                if selected() {
                    rgb(0xebffc8)
                } else {
                    rgb(0x215156)
                }
            })
        })
        .min_h(px(28.0))
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .child(strong(label, 12.0, INK).text_color(move || if selected() { INK } else { ON_NIGHT }))
}

fn alert_pill(
    label: &'static str,
    selected: impl Fn() -> bool + Copy + 'static,
    on_click: impl Fn() + 'static,
) -> View {
    press(label, on_click)
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..Default::default()
        })
        .bg(move || if selected() { APRICOT } else { rgb(0x2a3538) })
        .hover(move |s| {
            s.bg(move || {
                if selected() {
                    rgb(0xffc693)
                } else {
                    rgb(0x3a494d)
                }
            })
        })
        .min_h(px(28.0))
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .child(strong(label, 12.0, INK).text_color(move || if selected() { INK } else { APRICOT }))
}

fn cam_pill(label: &'static str, mol: MoleculeUiState, preset: Option<CameraPreset>) -> View {
    let active = move || match preset {
        Some(p) => mol.camera_preset.get() == p,
        None => (mol.camera_zoom.get() - 1.0).abs() < 0.02,
    };
    press(format!("Camera view {label}"), move || match preset {
        Some(p) => mol.apply_camera_preset(p),
        None => mol.fit_camera(),
    })
    .bg(move || if active() { AQUA } else { rgb(0x14383c) })
    .hover(move |s| {
        s.bg(move || {
            if active() {
                rgb(0x9df0d5)
            } else {
                rgb(0x1f4c51)
            }
        })
    })
    .min_h(px(26.0))
    .px(px(8.0))
    .py(px(3.0))
    .rounded(px(5.0))
    .child(strong(label, 11.5, INK).text_color(move || if active() { INK } else { FAINT }))
}

fn atom_info_hud(mol: MoleculeUiState) -> AnyElement {
    dynamic(move || {
        let hud = mol.selected_atom.get()?;
        let info = element_info(hud.atomic_number);
        let gamma_col = if f64::from(hud.calm_gamma) >= CALM_GAMMA_LOCK_THRESHOLD {
            RUST
        } else if hud.calm_gamma >= 1.5 {
            APRICOT
        } else {
            AQUA
        };
        let summary = fmt_minus(format!(
            "pos ({:.2}, {:.2}, {:.2}) Å  ·  |Δr| {:.3} Å  ·  |ΔF_T4| {:.2} meV/Å  ·  CALM γ {:.2}",
            hud.active_pos[0],
            hud.active_pos[1],
            hud.active_pos[2],
            hud.disp_a,
            hud.t4_df_norm_ev_a * 1000.0,
            hud.calm_gamma
        ));
        Some(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(8.0))
                .bg(rgb(0x103b40))
                .border_1()
                .border_color(gamma_col)
                .rounded(px(8.0))
                .px(px(11.0))
                .py(px(6.0))
                .child(
                    row()
                        .gap(px(8.0))
                        .flex_wrap()
                        .child(view().size(px(11.0)).rounded_full().bg(info.cpk_color))
                        .child(strong(
                            format!("{} #{} ({})", hud.symbol, hud.atom_index + 1, info.name),
                            12.5,
                            LIME,
                        ))
                        .child(body(summary, 12.0, ON_NIGHT).tabular_nums()),
                )
                .child(
                    press("Clear selected atom", move || mol.selected_atom.set(None))
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .hover(|s| s.bg(rgb(0x1d4e53)))
                        .child(strong("Dismiss ×", 11.5, FAINT)),
                ),
        )
    })
}

fn prompt_attach_on_site_lptraj(desk: Desk, mol: MoleculeUiState) {
    let req = FilePickRequest::new(false, 1)
        .max_size(16 * 1024 * 1024)
        .filter(FileFilter::new("Lupine LPT1 trajectory", ["lptraj"]));
    let picked = pick_files(req);
    desk.owner_task(async move {
        let mut files = picked.await;
        let Some(file) = files.pop() else {
            return;
        };
        if file.status == PickedStatus::TooLarge {
            let msg = format!("'{}' exceeds the 16 MiB local stage limit.", file.name);
            mol.on_site_status.set(Some(msg.clone()));
            desk.error(msg);
            return;
        }
        let raw_bytes = file.data.to_vec();
        let res = desk.simulator_comparison.with_untracked(|comp| {
            let archive = LptrajArchive::from_bytes(&raw_bytes)?;
            archive.verify_against_comparison(comp)?;
            Ok::<_, String>(archive)
        });
        match res {
            Ok(archive) => {
                let n = archive.header.n_atoms;
                let sha = archive.header.initial_sha256_prefix_hex();
                let name = file.name.clone();
                mol.on_site_lptraj
                    .set(Some(Arc::new((name.clone(), raw_bytes, archive))));
                let note = format!(
                    "Verified local on-site '{name}' ({n} atoms, initial SHA-256 {sha}…; coordinates remain in local memory)."
                );
                mol.on_site_status.set(Some(note.clone()));
                desk.info(note);
            }
            Err(err) => {
                mol.on_site_status.set(Some(err.clone()));
                desk.error(err);
            }
        }
    });
}

fn copy_lupi_live_action(desk: Desk, mol: MoleculeUiState) {
    let result = desk.simulator_comparison.with_untracked(|comp| {
        let step = desk.selected_sim_step.get_untracked();
        let on_site = mol.on_site_lptraj.get_untracked();
        let resolved = resolve_simulator_trajectory(comp, step, on_site.as_deref());
        let max_disp = match &resolved {
            ResolvedSimulatorTrajectory::BundledPreset { archive, .. }
            | ResolvedSimulatorTrajectory::OnSiteLptraj { archive, .. } => {
                archive.max_arm_displacement_a
            }
            ResolvedSimulatorTrajectory::RedactedInvariant(_) => 0.0,
        };
        let mode = effective_compare_mode(mol.mode_override.get_untracked(), comp, max_disp);
        let quat = mol.camera_quat.get_untracked();
        let zoom = mol.camera_zoom.get_untracked();
        let show_cell = mol.show_unit_cell.get_untracked();

        match &resolved {
            ResolvedSimulatorTrajectory::BundledPreset {
                preset, archive, ..
            } => encode_lupi_live_deep_link(
                &LupiSceneSource::BundledPreset {
                    preset: *preset,
                    archive,
                    step,
                    mode,
                },
                quat,
                zoom,
                show_cell,
                false,
            ),
            ResolvedSimulatorTrajectory::OnSiteLptraj { label, archive, .. } => {
                encode_lupi_live_deep_link(
                    &LupiSceneSource::OnSiteLptraj {
                        label,
                        archive,
                        step,
                        mode,
                        allow_inline_xyz: false,
                    },
                    quat,
                    zoom,
                    show_cell,
                    false,
                )
            }
            ResolvedSimulatorTrajectory::RedactedInvariant(_) => encode_lupi_live_deep_link(
                &LupiSceneSource::RedactedTierC { comp, step },
                quat,
                zoom,
                show_cell,
                false,
            ),
        }
    });

    match result {
        Ok(link) => {
            let url = link.url;
            let redacted = link.redacted_tier_c;
            let clip = set_clipboard_text(url);
            desk.owner_task(async move {
                let _ = clip.await;
                if redacted {
                    desk.info(
                        "Copied zero-coordinate Tier C invariant lupi.live scene link to clipboard (inline XYZ refused to protect on-site coordinates).",
                    );
                } else {
                    desk.info(
                        "Copied canonical lupi.live 3D scene deep link (camera + frame + mode) to clipboard.",
                    );
                }
            });
        }
        Err(err) => desk.error(err),
    }
}

// ---------------------------------------------------------------------------
// Pure-Rust 3D Canvas Primitives (Depth-Sorted CPK, Wireframe, Arrows, Halos)
// ---------------------------------------------------------------------------

fn shade_color(base: Rgba, light: f32, fog: f32) -> Rgba {
    let lit = |c: f32| {
        if light >= 1.0 {
            c + (1.0 - c) * (light - 1.0).clamp(0.0, 1.0)
        } else {
            c * light.clamp(0.0, 1.0)
        }
    };
    let night = NIGHT;
    let f = fog.clamp(0.0, 0.72);
    Rgba {
        r: lit(base.r) * (1.0 - f) + night.r * f,
        g: lit(base.g) * (1.0 - f) + night.g * f,
        b: lit(base.b) * (1.0 - f) + night.b * f,
        a: base.a,
    }
}

fn draw_stage_backdrop(mut p: Painter, left: f32, top: f32, w: f32, h: f32) -> Painter {
    if w <= 2.0 || h <= 2.0 {
        return p;
    }
    let cx = left + w * 0.5;
    let cy = top + h * 0.48;
    let rad = w.max(h) * 0.68;
    let bg_grad = CanvasGradient::radial(
        point(px(cx), px(cy)),
        px(6.0),
        point(px(cx), px(cy)),
        px(rad.max(12.0)),
    )
    .add_color_stop(percentage(0.0), rgb(0x113e44))
    .add_color_stop(percentage(0.62), NIGHT)
    .add_color_stop(percentage(1.0), rgb(0x072327));
    p = p.fill_style(bg_grad).fill_rect(left, top, w, h);
    p
}

fn draw_axis_gizmo(mut p: Painter, ox: f32, oy: f32, camera_quat: [f32; 4]) -> Painter {
    let axes: [([f32; 3], &str, Rgba); 3] = [
        ([1.0, 0.0, 0.0], "x", APRICOT),
        ([0.0, 1.0, 0.0], "y", LIME),
        ([0.0, 0.0, 1.0], "z", AQUA),
    ];
    let mut dirs: Vec<(f32, f32, f32, &str, Rgba)> = axes
        .into_iter()
        .map(|(v, lbl, col)| {
            let r = quat_rotate_vec3(camera_quat, v);
            (r[0], r[1], r[2], lbl, col)
        })
        .collect();
    dirs.sort_by(|a, b| a.2.total_cmp(&b.2));

    p = p
        .fill_color(rgba(0x072226aa))
        .begin_path()
        .arc(ox, oy, 20.0, 0.0, TAU)
        .fill();
    for (dx, dy, _, lbl, col) in dirs {
        let ex = ox + dx * 14.5;
        let ey = oy - dy * 14.5;
        p = p
            .stroke_color(col)
            .line_width(1.6)
            .begin_path()
            .move_to(ox, oy)
            .line_to(ex, ey)
            .stroke()
            .font("600 9.5px system-ui")
            .fill_color(col)
            .text_align(TextAlign::Center)
            .text_baseline(TextBaseline::Middle)
            .fill_text(lbl, ox + dx * 19.5, oy - dy * 19.5);
    }
    p
}

fn draw_calm_lock_border(
    mut p: Painter,
    left: f32,
    top: f32,
    w: f32,
    h: f32,
    gamma: f64,
) -> Painter {
    let inset = 2.5_f32;
    p = p
        .stroke_color(RUST)
        .line_width(2.4)
        .begin_path()
        .move_to(left + inset, top + inset)
        .line_to(left + w - inset, top + inset)
        .line_to(left + w - inset, top + h - inset)
        .line_to(left + inset, top + h - inset)
        .close_path()
        .stroke();

    // Crystalline corner facets signalling 0-write refusal lock
    let c = 13.0_f32;
    for &(cx, cy, sx, sy) in &[
        (left + inset, top + inset, 1.0_f32, 1.0_f32),
        (left + w - inset, top + inset, -1.0, 1.0),
        (left + w - inset, top + h - inset, -1.0, -1.0),
        (left + inset, top + h - inset, 1.0, -1.0),
    ] {
        p = p
            .stroke_color(APRICOT)
            .line_width(1.8)
            .begin_path()
            .move_to(cx + sx * c, cy)
            .line_to(cx, cy + sy * c)
            .stroke();
    }

    let badge = fmt_minus(format!(
        "CALM HALT LOCK · γ = {gamma:.2} ≥ 2.50 · 0-WRITE REFUSAL"
    ));
    let bw = (w - 24.0).min(340.0);
    let bx = left + (w - bw) * 0.5;
    let by = top + 9.0;
    p.fill_color(rgba(0x491808e6))
        .fill_rect(bx, by, bw, 21.0)
        .stroke_color(APRICOT)
        .line_width(1.1)
        .begin_path()
        .move_to(bx, by)
        .line_to(bx + bw, by)
        .line_to(bx + bw, by + 21.0)
        .line_to(bx, by + 21.0)
        .close_path()
        .stroke()
        .font("600 10.5px system-ui")
        .fill_color(PEACH)
        .text_align(TextAlign::Center)
        .text_baseline(TextBaseline::Middle)
        .fill_text(&badge, bx + bw * 0.5, by + 10.5)
}

fn draw_unit_cell_wireframe(
    mut p: Painter,
    proj: StageProjector,
    cell: &[f32; 9],
    color: Rgba,
    dashed: bool,
) -> Painter {
    let verts = unit_cell_vertices(cell).map(|v| proj.project(v));
    let mut edges: Vec<(f32, ProjectedPoint, ProjectedPoint)> = UNIT_CELL_EDGES
        .iter()
        .map(|&(a, b)| {
            let pa = verts[a];
            let pb = verts[b];
            (0.5 * (pa.depth + pb.depth), pa, pb)
        })
        .collect();
    edges.sort_by(|a, b| a.0.total_cmp(&b.0));

    if dashed {
        p = p.save().line_dash(&[px(4.0), px(4.0)]);
    }
    for (mid_z, pa, pb) in edges {
        let front = ((mid_z / proj.scene_radius_a) * 0.5 + 0.5).clamp(0.0, 1.0);
        let alpha = 0.22 + 0.50 * front;
        p = p
            .stroke_color(color.alpha(alpha))
            .line_width(1.0 + 0.45 * front)
            .begin_path()
            .move_to(pa.x, pa.y)
            .line_to(pb.x, pb.y)
            .stroke();
    }
    if dashed {
        p = p.restore();
    }
    p
}

fn draw_arrow_2d(p: Painter, from: (f32, f32), to: (f32, f32), color: Rgba, width: f32) -> Painter {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 2.2 {
        return p;
    }
    let ux = dx / len;
    let uy = dy / len;
    let head = (len * 0.34).clamp(3.8, 8.2);
    let wing = head * 0.56;
    let bx = to.0 - ux * head;
    let by = to.1 - uy * head;
    let lx = bx - uy * wing;
    let ly = by + ux * wing;
    let rx = bx + uy * wing;
    let ry = by - ux * wing;

    p.stroke_color(color)
        .line_width(width)
        .line_cap(LineCap::Round)
        .begin_path()
        .move_to(from.0, from.1)
        .line_to(to.0, to.1)
        .stroke()
        .fill_color(color)
        .begin_path()
        .move_to(to.0, to.1)
        .line_to(lx, ly)
        .line_to(rx, ry)
        .close_path()
        .fill()
}

#[allow(clippy::too_many_arguments)]
fn draw_atom_cloud(
    mut p: Painter,
    proj: StageProjector,
    atomic_numbers: &[u8],
    positions: &[[f32; 3]],
    bonds: &[(usize, usize)],
    ghost_positions: Option<&[[f32; 3]]>,
    t4_vectors: Option<&[[f32; 3]]>,
    calm_gammas: Option<&[f32]>,
    spins: Option<&[i8]>,
    trail_active: Option<&[[f32; 3]]>,
    trail_passive: Option<&[[f32; 3]]>,
    close_chord: Option<(usize, usize, f32)>,
    selected_idx: Option<usize>,
    dragging: bool,
) -> Painter {
    let n = atomic_numbers.len().min(positions.len());
    if n == 0 {
        return p;
    }

    let projected: Vec<ProjectedPoint> =
        positions[..n].iter().map(|&pt| proj.project(pt)).collect();

    // 1. Worldline trails (drawn behind foreground spheres for clean depth integration)
    if let Some(p_trail) = trail_passive
        && p_trail.len() >= 2
    {
        p = p.save().line_dash(&[px(3.5), px(3.5)]).begin_path();
        let p0 = proj.project(p_trail[0]);
        p = p.move_to(p0.x, p0.y);
        for &pt in &p_trail[1..] {
            let pr = proj.project(pt);
            p = p.line_to(pr.x, pr.y);
        }
        p = p
            .stroke_color(APRICOT.alpha(0.78))
            .line_width(1.6)
            .stroke()
            .restore();
    }
    if let Some(a_trail) = trail_active
        && a_trail.len() >= 2
    {
        let p0 = proj.project(a_trail[0]);
        p = p.begin_path().move_to(p0.x, p0.y);
        for &pt in &a_trail[1..] {
            let pr = proj.project(pt);
            p = p.line_to(pr.x, pr.y);
        }
        p = p.stroke_color(LIME.alpha(0.90)).line_width(2.2).stroke();
        for (ti, &pt) in a_trail.iter().enumerate() {
            if ti % 2 == 0 || ti + 1 == a_trail.len() {
                let pr = proj.project(pt);
                p = p
                    .fill_color(AQUA)
                    .begin_path()
                    .arc(pr.x, pr.y, 2.2, 0.0, TAU)
                    .fill();
            }
        }
    }

    // 2. GhostDiff translucent APRICOT passive spheres & displacement filaments
    if let Some(ghosts) = ghost_positions {
        for i in 0..n.min(ghosts.len()) {
            let d = dist3(ghosts[i], positions[i]);
            if d < 0.012 {
                continue;
            }
            let gp = proj.project(ghosts[i]);
            let ap = projected[i];
            let gr =
                (element_info(atomic_numbers[i]).display_radius_a * gp.px_per_a).clamp(2.4, 26.0);
            p = p
                .stroke_color(APRICOT.alpha(0.66))
                .line_width(1.3)
                .begin_path()
                .move_to(gp.x, gp.y)
                .line_to(ap.x, ap.y)
                .stroke()
                .fill_color(APRICOT.alpha(0.26))
                .begin_path()
                .arc(gp.x, gp.y, gr, 0.0, TAU)
                .fill()
                .stroke_color(APRICOT.alpha(0.74))
                .line_width(1.0)
                .begin_path()
                .arc(gp.x, gp.y, gr, 0.0, TAU)
                .stroke();
        }
    }

    // 3. Back-to-front depth-sorted covalent bonds (<= 1,600)
    if !bonds.is_empty() {
        let mut sorted_bonds: Vec<(f32, usize, usize)> = bonds
            .iter()
            .filter(|&&(i, j)| i < n && j < n)
            .map(|&(i, j)| (0.5 * (projected[i].depth + projected[j].depth), i, j))
            .collect();
        sorted_bonds.sort_by(|a, b| a.0.total_cmp(&b.0));

        for (mid_z, i, j) in sorted_bonds {
            let pa = projected[i];
            let pb = projected[j];
            let fog = (0.34 - 0.34 * (mid_z / proj.scene_radius_a)).clamp(0.0, 0.56);
            let mx = 0.5 * (pa.x + pb.x);
            let my = 0.5 * (pa.y + pb.y);
            let w_bond = (0.14 * 0.5 * (pa.px_per_a + pb.px_per_a)).clamp(1.1, 4.2);
            let ca = shade_color(element_info(atomic_numbers[i]).cpk_color, 0.82, fog).alpha(0.76);
            let cb = shade_color(element_info(atomic_numbers[j]).cpk_color, 0.82, fog).alpha(0.76);

            p = p
                .stroke_color(ca)
                .line_width(w_bond)
                .begin_path()
                .move_to(pa.x, pa.y)
                .line_to(mx, my)
                .stroke()
                .stroke_color(cb)
                .line_width(w_bond)
                .begin_path()
                .move_to(mx, my)
                .line_to(pb.x, pb.y)
                .stroke();
        }
    }

    // 4. Back-to-front depth-sorted CPK spheres
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| projected[a].depth.total_cmp(&projected[b].depth));

    let use_fast_discs = n > 420 && (dragging || cfg!(target_os = "windows"));
    if use_fast_discs {
        // Direct2D-safe batch_size = 8 disc rendering for large supercells during drag
        let batch_size = 8_usize;
        for chunk in order.chunks(batch_size) {
            for &idx in chunk {
                let pr = projected[idx];
                let info = element_info(atomic_numbers[idx]);
                let fog = (0.36 - 0.36 * (pr.depth / proj.scene_radius_a)).clamp(0.0, 0.62);
                let col = shade_color(info.cpk_color, 0.96, fog);
                let r = (info.display_radius_a * pr.px_per_a).clamp(2.2, 28.0);
                p = p
                    .fill_color(col)
                    .begin_path()
                    .arc(pr.x, pr.y, r, 0.0, TAU)
                    .fill();
            }
        }
    } else if n <= 420 {
        for &idx in &order {
            let pr = projected[idx];
            let info = element_info(atomic_numbers[idx]);
            let fog = (0.34 - 0.34 * (pr.depth / proj.scene_radius_a)).clamp(0.0, 0.60);
            let r = (info.display_radius_a * pr.px_per_a).clamp(2.8, 32.0);

            if let Some(gammas) = calm_gammas
                && let Some(&g) = gammas.get(idx)
                && g >= 0.32
            {
                let halo_col = if f64::from(g) >= CALM_GAMMA_LOCK_THRESHOLD {
                    RUST
                } else if g >= 1.5 {
                    APRICOT
                } else {
                    AQUA
                };
                let halo_r = r + (2.4 + g.min(3.5) * 1.35);
                p = p
                    .stroke_color(halo_col.alpha(0.62))
                    .line_width(1.35)
                    .begin_path()
                    .arc(pr.x, pr.y, halo_r, 0.0, TAU)
                    .stroke();
            }

            let spec = shade_color(info.cpk_color, 1.55, fog * 0.45);
            let mid = shade_color(info.cpk_color, 1.0, fog);
            let rim = shade_color(info.cpk_color, 0.42, (fog + 0.16).min(0.72));
            let hx = pr.x - r * 0.33;
            let hy = pr.y - r * 0.35;
            let grad = CanvasGradient::radial(
                point(px(hx), px(hy)),
                px((r * 0.08).max(0.4)),
                point(px(pr.x), px(pr.y)),
                px(r.max(1.0)),
            )
            .add_color_stop(percentage(0.0), spec)
            .add_color_stop(percentage(0.52), mid)
            .add_color_stop(percentage(1.0), rim);

            p = p
                .fill_style(grad)
                .begin_path()
                .arc(pr.x, pr.y, r, 0.0, TAU)
                .fill();

            // AFM-B2 spin sublattice indicator on Cr (+1 AQUA up, -1 APRICOT down)
            if let Some(sp) = spins
                && let Some(&s) = sp.get(idx)
                && s != 0
            {
                let dy = if s > 0 { -(r + 5.5) } else { r + 5.5 };
                let col = if s > 0 { AQUA } else { APRICOT };
                p = draw_arrow_2d(p, (pr.x, pr.y - dy * 0.35), (pr.x, pr.y + dy), col, 1.5);
            }
        }
    } else {
        // Static > 420 atoms when not dragging: batched flat shaded spheres + specular dot
        for chunk in order.chunks(8) {
            for &idx in chunk {
                let pr = projected[idx];
                let info = element_info(atomic_numbers[idx]);
                let fog = (0.34 - 0.34 * (pr.depth / proj.scene_radius_a)).clamp(0.0, 0.60);
                let mid = shade_color(info.cpk_color, 0.96, fog);
                let spec = shade_color(info.cpk_color, 1.48, fog * 0.5);
                let r = (info.display_radius_a * pr.px_per_a).clamp(2.4, 24.0);
                p = p
                    .fill_color(mid)
                    .begin_path()
                    .arc(pr.x, pr.y, r, 0.0, TAU)
                    .fill()
                    .fill_color(spec)
                    .begin_path()
                    .arc(
                        pr.x - r * 0.28,
                        pr.y - r * 0.30,
                        (r * 0.32).max(0.8),
                        0.0,
                        TAU,
                    )
                    .fill();
            }
        }
    }

    // 5. 3D T4 Force-Error Vectors
    if let Some(dfs) = t4_vectors {
        let mut peak_norm = 0.0_f32;
        for df in dfs.iter().take(n) {
            peak_norm = peak_norm.max((df[0] * df[0] + df[1] * df[1] + df[2] * df[2]).sqrt());
        }
        if peak_norm > 1e-6 {
            let scale_a = (1.65 / peak_norm).clamp(0.25, 85.0);
            let stride = (n / 180).max(1);
            for idx in (0..n.min(dfs.len())).step_by(stride) {
                let df = dfs[idx];
                let mag = (df[0] * df[0] + df[1] * df[1] + df[2] * df[2]).sqrt();
                if mag < peak_norm * 0.14 {
                    continue;
                }
                let p0 = projected[idx];
                let tip3 = [
                    positions[idx][0] + df[0] * scale_a,
                    positions[idx][1] + df[1] * scale_a,
                    positions[idx][2] + df[2] * scale_a,
                ];
                let p1 = proj.project(tip3);
                let col = if mag >= peak_norm * 0.68 {
                    RUST
                } else {
                    APRICOT
                };
                p = draw_arrow_2d(p, (p0.x, p0.y), (p1.x, p1.y), col, 1.65);
            }
        }
    }

    // 6. Pulsing RUST r_min close-contact chord (< 1.85 A)
    if let Some((ia, ib, r_min)) = close_chord
        && r_min < CLOSE_CONTACT_CHORD_THRESHOLD_A
        && ia < n
        && ib < n
    {
        let pa = projected[ia];
        let pb = projected[ib];
        p = p
            .stroke_color(APRICOT.alpha(0.55))
            .line_width(4.8)
            .begin_path()
            .move_to(pa.x, pa.y)
            .line_to(pb.x, pb.y)
            .stroke()
            .stroke_color(RUST)
            .line_width(2.2)
            .begin_path()
            .move_to(pa.x, pa.y)
            .line_to(pb.x, pb.y)
            .stroke();
        for pt in [pa, pb] {
            p = p
                .stroke_color(APRICOT)
                .line_width(1.6)
                .begin_path()
                .arc(pt.x, pt.y, 9.0, 0.0, TAU)
                .stroke();
        }
        let mx = 0.5 * (pa.x + pb.x);
        let my = 0.5 * (pa.y + pb.y) - 12.0;
        let tag = format!("r_min {r_min:.2} Å");
        p = p
            .fill_color(rgba(0x421608e8))
            .fill_rect(mx - 36.0, my - 9.0, 72.0, 18.0)
            .font("600 10.5px system-ui")
            .fill_color(APRICOT)
            .text_align(TextAlign::Center)
            .text_baseline(TextBaseline::Middle)
            .fill_text(&tag, mx, my);
    }

    // 7. Selected Atom Selection Reticle
    if let Some(sel) = selected_idx
        && sel < n
    {
        let pr = projected[sel];
        let r = (element_info(atomic_numbers[sel]).display_radius_a * pr.px_per_a).clamp(4.0, 32.0)
            + 4.5;
        p = p
            .stroke_color(LIME)
            .line_width(2.1)
            .begin_path()
            .arc(pr.x, pr.y, r, 0.0, TAU)
            .stroke()
            .stroke_color(NIGHT)
            .line_width(1.0)
            .begin_path()
            .arc(pr.x, pr.y, r + 2.0, 0.0, TAU)
            .stroke();
    }

    p
}

/// Renders the `Li6PS5Cl` (`neb_barrier`) 3D barrier-elevation arch inset
/// comparing the `FP64` `AQUA` saddle arch (`+101.6 meV` / `62.5 meV`), the
/// `100k`-atom `FP32` flat `0.0 meV` erased plank (`11.2×` hop rate), and
/// `CHGNet` `−4.64 meV` sunken saddle trough.
#[allow(clippy::too_many_arguments)]
fn draw_neb_barrier_arch_overlay(
    mut p: Painter,
    left: f32,
    top: f32,
    w: f32,
    h: f32,
    step: usize,
    max_step: usize,
    scale_100k: bool,
) -> Painter {
    if w < 220.0 || h < 140.0 {
        return p;
    }
    let box_w = (w * 0.44).clamp(210.0, 320.0);
    let box_h = 84.0_f32;
    let bx = left + w - box_w - 12.0;
    let by = top + h - box_h - 10.0;

    p = p
        .fill_color(rgba(0x072327e6))
        .fill_rect(bx, by, box_w, box_h)
        .stroke_color(if scale_100k { APRICOT } else { rgb(0x2d6266) })
        .line_width(1.2)
        .begin_path()
        .move_to(bx, by)
        .line_to(bx + box_w, by)
        .line_to(bx + box_w, by + box_h)
        .line_to(bx, by + box_h)
        .close_path()
        .stroke();

    let x0 = bx + 14.0;
    let x1 = bx + box_w - 14.0;
    let y_zero = by + 58.0;
    let arch_amp = 32.0_f32;
    let trough_amp = 7.0_f32;

    // 10^5-atom FP32 flat 0.0 meV plank
    p = p
        .stroke_color(if scale_100k {
            APRICOT
        } else {
            APRICOT.alpha(0.55)
        })
        .line_width(if scale_100k { 2.4 } else { 1.3 })
        .begin_path()
        .move_to(x0, y_zero)
        .line_to(x1, y_zero)
        .stroke();

    // CHGNet -4.64 meV sunken trough
    p = p.begin_path().move_to(x0, y_zero);
    for k in 1..=24 {
        let t = k as f32 / 24.0;
        let s = (PI * t).sin();
        let x = x0 + (x1 - x0) * t;
        let y = y_zero + trough_amp * s * s;
        p = p.line_to(x, y);
    }
    p = p.stroke_color(RUST).line_width(1.6).stroke();

    // FP64 subtract-first AQUA barrier arch
    p = p.begin_path().move_to(x0, y_zero);
    for k in 1..=24 {
        let t = k as f32 / 24.0;
        let s = (PI * t).sin();
        let x = x0 + (x1 - x0) * t;
        let y = y_zero - arch_amp * s * s;
        p = p.line_to(x, y);
    }
    p = p.stroke_color(AQUA).line_width(2.2).stroke();

    // Reaction coordinate marker along xi = step / max_step
    let xi = (step as f32 / (max_step.max(1) as f32)).clamp(0.0, 1.0);
    let mx = x0 + (x1 - x0) * xi;
    let s = (PI * xi).sin();
    let my = if scale_100k {
        y_zero
    } else {
        y_zero - arch_amp * s * s
    };
    p = p
        .fill_color(if scale_100k { APRICOT } else { LIME })
        .begin_path()
        .arc(mx, my, 3.8, 0.0, TAU)
        .fill();

    let hdr = if scale_100k {
        "10⁵-ATOM FP32: 62.5 → 0.0 meV PLANK (11.2× HOP)"
    } else {
        "Li⁺ NEB BARRIER ARCH (ξ REACTION COORD)"
    };
    p.font("600 9.8px system-ui")
        .fill_color(if scale_100k { APRICOT } else { AQUA })
        .text_align(TextAlign::Left)
        .text_baseline(TextBaseline::Middle)
        .fill_text(hdr, bx + 10.0, by + 11.5)
        .font("500 9.5px system-ui")
        .fill_color(ON_NIGHT)
        .fill_text(
            "FP64 +62.5 meV · FP32@10⁵ 0.0 · CHGNet −4.64 meV",
            bx + 10.0,
            by + 74.0,
        )
}

/// Tier C `<RedactedInvariantStage />` rendering exact zero-coordinate physical
/// invariants when raw atomic positions remain on the partner compute host:
/// concentric breathing `passive.r_min_a` / `active.r_min_a` 3D radial shells
/// around the ZBL overlap floor, Born stability ellipsoid / unstable hyperbola,
/// equatorial `CALM γ` gauge, and `"REDACTED ON-SITE GEOMETRY · EXACT INVARIANT PROXY"` badge.
fn draw_redacted_invariant_stage(
    mut p: Painter,
    w: f32,
    h: f32,
    proxy: &RedactedInvariantSnapshot,
    camera_quat: [f32; 4],
    camera_zoom: f32,
) -> Painter {
    p = draw_stage_backdrop(p, 0.0, 0.0, w, h);
    if w < 80.0 || h < 80.0 {
        return p;
    }

    let proj = StageProjector::new(
        0.0,
        0.0,
        w,
        h,
        [0.0, 0.0, 0.0],
        3.45,
        camera_quat,
        camera_zoom,
    );
    let center2 = proj.project([0.0, 0.0, 0.0]);

    // Badge at top-left
    p = p
        .fill_color(rgba(0x133e43e6))
        .fill_rect(12.0, 10.0, (w - 24.0).min(388.0), 22.0)
        .stroke_color(AQUA.alpha(0.75))
        .line_width(1.1)
        .begin_path()
        .move_to(12.0, 10.0)
        .line_to(12.0 + (w - 24.0).min(388.0), 10.0)
        .line_to(12.0 + (w - 24.0).min(388.0), 32.0)
        .line_to(12.0, 32.0)
        .close_path()
        .stroke()
        .font("600 10.5px system-ui")
        .fill_color(LIME)
        .text_align(TextAlign::Left)
        .text_baseline(TextBaseline::Middle)
        .fill_text(
            "REDACTED ON-SITE GEOMETRY · EXACT INVARIANT PROXY (0 RAW COORDS)",
            20.0,
            21.0,
        );

    // Helper to draw a 3D latitude/longitude wireframe shell of radius `r_a`
    let draw_wire_sphere =
        |mut p: Painter, r_a: f32, col: Rgba, width: f32, dashed: bool| -> Painter {
            let r = r_a.clamp(0.45, 3.25);
            if dashed {
                p = p.save().line_dash(&[px(4.0), px(3.5)]);
            }
            for ring in 0..3 {
                p = p.begin_path();
                for seg in 0..=40 {
                    let th = (seg as f32 / 40.0) * TAU;
                    let (s, c) = th.sin_cos();
                    let pt = match ring {
                        0 => [r * c, r * s, 0.0],
                        1 => [r * c, 0.0, r * s],
                        _ => [0.0, r * c, r * s],
                    };
                    let pr = proj.project(pt);
                    if seg == 0 {
                        p = p.move_to(pr.x, pr.y);
                    } else {
                        p = p.line_to(pr.x, pr.y);
                    }
                }
                p = p.stroke_color(col).line_width(width).stroke();
            }
            if dashed {
                p = p.restore();
            }
            p
        };

    // 1. Inner ZBL nuclear-overlap refusal floor core (0.95 A)
    let zbl_r_px = (proxy.zbl_overlap_floor_a as f32 * center2.px_per_a).clamp(8.0, 64.0);
    let zbl_grad = CanvasGradient::radial(
        point(
            px(center2.x - zbl_r_px * 0.25),
            px(center2.y - zbl_r_px * 0.25),
        ),
        px(2.0),
        point(px(center2.x), px(center2.y)),
        px(zbl_r_px),
    )
    .add_color_stop(percentage(0.0), RUST.alpha(0.70))
    .add_color_stop(percentage(1.0), RUST.alpha(0.16));
    p = p
        .fill_style(zbl_grad)
        .begin_path()
        .arc(center2.x, center2.y, zbl_r_px, 0.0, TAU)
        .fill();
    p = draw_wire_sphere(
        p,
        proxy.zbl_overlap_floor_a as f32,
        RUST.alpha(0.75),
        1.1,
        false,
    );

    // 2. Concentric breathing passive.r_min_a (APRICOT) & active.r_min_a (AQUA) radial shells
    let p_rmin = (proxy.passive_r_min_a as f32).clamp(0.55, 3.10);
    let a_rmin = (proxy.active_r_min_a as f32).clamp(0.55, 3.10);
    let p_col = if p_rmin < CLOSE_CONTACT_CHORD_THRESHOLD_A {
        RUST
    } else {
        APRICOT
    };
    p = draw_wire_sphere(p, p_rmin, p_col.alpha(0.84), 1.5, true);
    p = draw_wire_sphere(p, a_rmin, AQUA.alpha(0.92), 1.9, false);

    // 3. Born mechanical stability ellipse (λ_min > 0) OR soft-mode saddle hyperbola (λ_min <= 0)
    if proxy.passive_born_min_eigen_gpa <= 0.0 {
        for sign in [-1.0_f32, 1.0_f32] {
            p = p.begin_path();
            for k in -16..=16 {
                let u = (k as f32 / 16.0) * 1.15;
                let x = sign * 1.15 * (1.0 + u * u).sqrt();
                let y = 0.85 * u;
                let pr = proj.project([x, y, 0.35 * u]);
                if k == -16 {
                    p = p.move_to(pr.x, pr.y);
                } else {
                    p = p.line_to(pr.x, pr.y);
                }
            }
            p = p.stroke_color(RUST).line_width(1.9).stroke();
        }
    }
    if proxy.active_born_min_eigen_gpa > 0.0 {
        let aspect = (1.0 + (proxy.active_born_min_eigen_gpa.min(120.0) / 240.0)) as f32;
        p = p.begin_path();
        for seg in 0..=44 {
            let th = (seg as f32 / 44.0) * TAU;
            let (s, c) = th.sin_cos();
            let pr = proj.project([2.25 * c, (2.25 / aspect) * s, 0.55 * s]);
            if seg == 0 {
                p = p.move_to(pr.x, pr.y);
            } else {
                p = p.line_to(pr.x, pr.y);
            }
        }
        p = p.stroke_color(LIME.alpha(0.75)).line_width(1.5).stroke();
    }

    // 4. Equatorial CALM gamma gauge ring (0.0 .. 3.5, refusal tick at 2.5)
    let gauge_r = 2.88_f32;
    let arc_start = -0.78 * PI;
    let arc_span = 1.56 * PI;
    p = p.begin_path();
    for seg in 0..=40 {
        let a = arc_start + arc_span * (seg as f32 / 40.0);
        let (s, c) = a.sin_cos();
        let pr = proj.project([gauge_r * c, -1.05, gauge_r * s]);
        if seg == 0 {
            p = p.move_to(pr.x, pr.y);
        } else {
            p = p.line_to(pr.x, pr.y);
        }
    }
    p = p.stroke_color(rgb(0x2b5c60)).line_width(3.0).stroke();

    let gamma_frac = ((proxy.calm_gamma / 3.5) as f32).clamp(0.02, 1.0);
    let gamma_col = if proxy.calm_locked {
        RUST
    } else if proxy.calm_gamma >= 1.5 {
        APRICOT
    } else {
        AQUA
    };
    let active_segs = ((gamma_frac * 40.0).ceil() as usize).max(1);
    p = p.begin_path();
    for seg in 0..=active_segs {
        let t = (seg as f32 / 40.0).min(gamma_frac);
        let a = arc_start + arc_span * t;
        let (s, c) = a.sin_cos();
        let pr = proj.project([gauge_r * c, -1.05, gauge_r * s]);
        if seg == 0 {
            p = p.move_to(pr.x, pr.y);
        } else {
            p = p.line_to(pr.x, pr.y);
        }
    }
    p = p.stroke_color(gamma_col).line_width(3.6).stroke();

    // Invariant numeric telemetry readout strip at bottom
    let telem = fmt_minus(format!(
        "SHA-256 {}…  ·  r_min {:.2}→{:.2} Å  ·  Born λ_min {:.1}→{:.1} GPa  ·  CALM γ {:.2}",
        &proxy.initial_sha256_prefix24[..proxy.initial_sha256_prefix24.len().min(12)],
        proxy.passive_r_min_a,
        proxy.active_r_min_a,
        proxy.passive_born_min_eigen_gpa,
        proxy.active_born_min_eigen_gpa,
        proxy.calm_gamma
    ));
    p = p
        .font("600 11.5px system-ui")
        .fill_color(ON_NIGHT)
        .text_align(TextAlign::Center)
        .text_baseline(TextBaseline::Middle)
        .fill_text(&telem, w * 0.5, h - 14.0);

    if proxy.calm_locked {
        p = draw_calm_lock_border(p, 0.0, 0.0, w, h, proxy.calm_gamma);
    }
    draw_axis_gizmo(p, 26.0, h - 26.0, proj.camera_quat)
}

// ---------------------------------------------------------------------------
// 1. Simulator Plugin 360px 3D Stage
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn draw_simulator_snapshot_canvas(
    w: f32,
    h: f32,
    comp: &SimulatorComparison,
    snap: &DualArmSnapshot,
    mode: StageCompareMode,
    mol: MoleculeUiState,
    dragging: bool,
) -> Painter {
    let mut p = draw_stage_backdrop(Painter::new(), 0.0, 0.0, w, h);
    if w < 60.0 || h < 60.0 {
        return p;
    }

    let quat = mol.camera_quat.get();
    let zoom = mol.camera_zoom.get();
    let show_cell = mol.show_unit_cell.get();
    let show_t4 = mol.show_t4_vectors.get();
    let show_calm = mol.show_calm_halos.get();
    let show_trails = mol.show_trails.get();
    let scale_100k = mol.supercell_100k_scale.get();
    let sel_idx = mol.selected_atom.get().map(|s| s.atom_index);

    let active_calm = comp.active_frame_at_or_before(snap.step).ood_score;
    let peak_gamma = f64::from(snap.peak_calm_gamma).max(active_calm);

    match mode {
        StageCompareMode::SplitLockstep => {
            let half_w = (w * 0.5).max(1.0);
            let left_bounds = bounds(point(px(0.0), px(0.0)), size(px(half_w), px(h)));
            let right_bounds = bounds(point(px(half_w), px(0.0)), size(px(half_w), px(h)));

            let proj_left = StageProjector::from_positions_and_cell(
                0.0,
                0.0,
                half_w,
                h,
                &snap.active_pos,
                show_cell.then_some(&snap.cell),
                quat,
                zoom,
            );
            let proj_right = StageProjector {
                left: half_w,
                ..proj_left
            };

            // Left Pane: BASELINE (PASSIVE)
            p = p.save().begin_path().rect(left_bounds).clip();
            if show_cell {
                p = draw_unit_cell_wireframe(p, proj_left, &snap.passive_cell, APRICOT, false);
            }
            p = draw_atom_cloud(
                p,
                proj_left,
                &snap.atomic_numbers,
                &snap.passive_pos,
                &snap.passive_bonds,
                None,
                show_t4.then_some(&snap.passive_t4_df),
                show_calm.then_some(&snap.calm_gamma),
                None,
                show_trails.then_some(&snap.passive_trail),
                None,
                snap.passive_closest_pair,
                sel_idx,
                dragging,
            );
            p = p
                .fill_color(rgba(0x09272be0))
                .fill_rect(10.0, 9.0, 178.0, 20.0)
                .font("600 10.5px system-ui")
                .fill_color(APRICOT)
                .text_align(TextAlign::Left)
                .text_baseline(TextBaseline::Middle)
                .fill_text("BASELINE (PASSIVE)", 17.0, 19.0)
                .restore();

            // Right Pane: WITH LUPINE (ACTIVE)
            p = p.save().begin_path().rect(right_bounds).clip();
            if show_cell {
                p = draw_unit_cell_wireframe(p, proj_right, &snap.cell, AQUA, false);
            }
            p = draw_atom_cloud(
                p,
                proj_right,
                &snap.atomic_numbers,
                &snap.active_pos,
                &snap.bonds,
                None,
                show_t4.then_some(&snap.active_t4_df),
                show_calm.then_some(&snap.calm_gamma),
                None,
                show_trails.then_some(&snap.active_trail),
                None,
                snap.active_closest_pair,
                sel_idx,
                dragging,
            );
            p = p
                .fill_color(rgba(0x09272be0))
                .fill_rect(half_w + 10.0, 9.0, 192.0, 20.0)
                .font("600 10.5px system-ui")
                .fill_color(LIME)
                .text_align(TextAlign::Left)
                .text_baseline(TextBaseline::Middle)
                .fill_text("WITH LUPINE (ACTIVE)", half_w + 17.0, 19.0)
                .restore();

            // Center lockstep divider
            p = p
                .stroke_color(rgb(0x3a6f73))
                .line_width(1.5)
                .begin_path()
                .move_to(half_w, 0.0)
                .line_to(half_w, h)
                .stroke();
        }
        StageCompareMode::GhostDiff | StageCompareMode::ActiveOnly => {
            let proj = StageProjector::from_positions_and_cell(
                0.0,
                0.0,
                w,
                h,
                &snap.active_pos,
                show_cell.then_some(&snap.cell),
                quat,
                zoom,
            );
            if show_cell {
                if mode == StageCompareMode::GhostDiff && snap.passive_cell != snap.cell {
                    p = draw_unit_cell_wireframe(p, proj, &snap.passive_cell, APRICOT, true);
                }
                p = draw_unit_cell_wireframe(p, proj, &snap.cell, AQUA, false);
            }
            let chord = snap.closest_pair.map(|(a, b, rp, ra)| (a, b, rp.min(ra)));
            p = draw_atom_cloud(
                p,
                proj,
                &snap.atomic_numbers,
                &snap.active_pos,
                &snap.bonds,
                (mode == StageCompareMode::GhostDiff).then_some(&snap.passive_pos),
                show_t4.then_some(&snap.t4_df),
                show_calm.then_some(&snap.calm_gamma),
                None,
                show_trails.then_some(&snap.active_trail),
                (show_trails && mode == StageCompareMode::GhostDiff).then_some(&snap.passive_trail),
                chord,
                sel_idx,
                dragging,
            );
        }
    }

    if comp.doc.problem_profile == "neb_barrier" {
        p = draw_neb_barrier_arch_overlay(
            p,
            0.0,
            0.0,
            w,
            h,
            snap.step,
            comp.max_steps(),
            scale_100k,
        );
    }

    if show_calm && peak_gamma >= CALM_GAMMA_LOCK_THRESHOLD {
        p = draw_calm_lock_border(p, 0.0, 0.0, w, h, peak_gamma);
    }

    draw_axis_gizmo(p, 26.0, h - 26.0, quat)
}

fn simulator_canvas_viewport(desk: Desk, mol: MoleculeUiState) -> CanvasView {
    let size_sig = signal((0.0_f32, 0.0_f32));
    let drag_sig = signal(None::<((f32, f32), [f32; 4], bool)>);

    canvas(move || {
        let (w, h) = size_sig.get();
        let step = desk.selected_sim_step.get();
        let on_site = mol.on_site_lptraj.get();
        let dragging = drag_sig.with(|d| d.is_some_and(|x| x.2));
        desk.simulator_comparison.with(|comp| {
            let resolved = resolve_simulator_trajectory(comp, step, on_site.as_deref());
            match &resolved {
                ResolvedSimulatorTrajectory::BundledPreset { archive, .. }
                | ResolvedSimulatorTrajectory::OnSiteLptraj { archive, .. } => {
                    let mode = effective_compare_mode(
                        mol.mode_override.get(),
                        comp,
                        archive.max_arm_displacement_a,
                    );
                    let snap = archive.interpolate_step(step);
                    draw_simulator_snapshot_canvas(w, h, comp, &snap, mode, mol, dragging)
                }
                ResolvedSimulatorTrajectory::RedactedInvariant(proxy) => {
                    draw_redacted_invariant_stage(
                        Painter::new(),
                        w,
                        h,
                        proxy,
                        mol.camera_quat.get(),
                        mol.camera_zoom.get(),
                    )
                }
            }
        })
    })
    .size_full()
    .on_layout(move |b: &Bounds<Points>| size_sig.set((b.size.width.0, b.size.height.0)))
    .cursor(move || {
        if drag_sig.get().is_some() {
            Cursor::Grabbing
        } else {
            Cursor::Grab
        }
    })
    .role(AccessibilityRole::Adjustable)
    .label(move || {
        desk.simulator_comparison.with(|c| {
            format!(
                "3D molecular comparison stage for {} ({} atoms) at step {} of {}. Drag to orbit, wheel to zoom, click an atom to inspect T4 and CALM residuals.",
                c.doc.problem_title,
                c.doc.atom_count,
                desk.selected_sim_step.get(),
                c.max_steps()
            )
        })
    })
    .focus_visible(|s| s.outline(px(2.0)).outline_color(LIME))
    .on_press_down(move |e: &PressEvent| {
        drag_sig.set(Some((
            (e.position.x.0, e.position.y.0),
            mol.camera_quat.get_untracked(),
            false,
        )));
    })
    .on_mouse_move(move |e: &MouseEvent| {
        let Some((start, base_q, moved)) = drag_sig.get_untracked() else {
            return;
        };
        if e.pressed_button.is_none() && e.pressure <= 0.0 {
            drag_sig.set(None);
            return;
        }
        let cur = (e.position.x.0, e.position.y.0);
        let dist = (cur.0 - start.0).hypot(cur.1 - start.1);
        if moved || dist > 3.5 {
            let (w, h) = size_sig.get_untracked();
            mol.camera_quat
                .set(arcball_drag_quat(start, cur, w, h, base_q));
            drag_sig.set(Some((start, base_q, true)));
        }
    })
    .on_press_up(move |e: &PressEvent| {
        let was_drag = drag_sig.get_untracked().is_some_and(|d| d.2);
        drag_sig.set(None);
        if was_drag {
            return;
        }
        let (w, h) = size_sig.get_untracked();
        let step = desk.selected_sim_step.get_untracked();
        let on_site = mol.on_site_lptraj.get_untracked();
        let show_cell = mol.show_unit_cell.get_untracked();
        let quat = mol.camera_quat.get_untracked();
        let zoom = mol.camera_zoom.get_untracked();
        let mode_ov = mol.mode_override.get_untracked();

        let hit = desk.simulator_comparison.with_untracked(|comp| {
            let resolved = resolve_simulator_trajectory(comp, step, on_site.as_deref());
            let (ResolvedSimulatorTrajectory::BundledPreset { archive, .. }
            | ResolvedSimulatorTrajectory::OnSiteLptraj { archive, .. }) = resolved
            else {
                return None;
            };
            let mode = effective_compare_mode(mode_ov, comp, archive.max_arm_displacement_a);
            let snap = archive.interpolate_step(step);
            let idx = if mode == StageCompareMode::SplitLockstep {
                let half_w = (w * 0.5).max(1.0);
                let base_proj = StageProjector::from_positions_and_cell(
                    0.0,
                    0.0,
                    half_w,
                    h,
                    &snap.active_pos,
                    show_cell.then_some(&snap.cell),
                    quat,
                    zoom,
                );
                if e.position.x.0 < half_w {
                    base_proj.pick_atom(
                        &snap.atomic_numbers,
                        &snap.passive_pos,
                        e.position.x.0,
                        e.position.y.0,
                    )
                } else {
                    StageProjector {
                        left: half_w,
                        ..base_proj
                    }
                    .pick_atom(
                        &snap.atomic_numbers,
                        &snap.active_pos,
                        e.position.x.0,
                        e.position.y.0,
                    )
                }
            } else {
                StageProjector::from_positions_and_cell(
                    0.0,
                    0.0,
                    w,
                    h,
                    &snap.active_pos,
                    show_cell.then_some(&snap.cell),
                    quat,
                    zoom,
                )
                .pick_atom(
                    &snap.atomic_numbers,
                    &snap.active_pos,
                    e.position.x.0,
                    e.position.y.0,
                )
            }?;
            snap.atom_hud(idx)
        });
        mol.selected_atom.set(hit);
    })
    .on_press(move |e: &PressEvent| {
        if e.clicks == 0 {
            desk.step_sim_frame(1);
        }
    })
    .on_wheel(move |e: &WheelEvent| {
        let dy = e.delta.points(px(16.0)).y.0;
        let factor = (1.0 - dy * 0.0022).clamp(0.82, 1.22);
        mol.camera_zoom
            .update(|z| *z = (*z * factor).clamp(0.38, 3.80));
    })
}

fn simulator_viewport_host(desk: Desk, mol: MoleculeUiState) -> AnyElement {
    #[cfg(target_arch = "wasm32")]
    {
        dynamic(move || {
            if mol.webgl_fallback.get() {
                return Some(simulator_canvas_viewport(desk, mol).into_element());
            }
            Some(
                nsh_core::element::native("lupi-stage")
                    .size_full()
                    .prop("scene", move || {
                        let step = desk.selected_sim_step.get();
                        let on_site = mol.on_site_lptraj.get();
                        desk.simulator_comparison.with(|comp| {
                            let resolved =
                                resolve_simulator_trajectory(comp, step, on_site.as_deref());
                            build_simulator_scene_json(comp, &resolved)
                        })
                    })
                    .prop("state", move || {
                        let step = desk.selected_sim_step.get();
                        let on_site = mol.on_site_lptraj.get();
                        desk.simulator_comparison.with(|comp| {
                            let resolved =
                                resolve_simulator_trajectory(comp, step, on_site.as_deref());
                            let max_disp = match &resolved {
                                ResolvedSimulatorTrajectory::BundledPreset { archive, .. }
                                | ResolvedSimulatorTrajectory::OnSiteLptraj { archive, .. } => {
                                    archive.max_arm_displacement_a
                                }
                                ResolvedSimulatorTrajectory::RedactedInvariant(_) => 0.0,
                            };
                            let mode =
                                effective_compare_mode(mol.mode_override.get(), comp, max_disp);
                            build_stage_state_json(
                                step,
                                comp.max_steps(),
                                desk.playing.get(),
                                mode,
                                mol,
                            )
                        })
                    })
                    .on_native_event(move |ev: &NativeEvent| {
                        handle_lupi_native_event(ev, mol, |idx| {
                            let step = desk.selected_sim_step.get_untracked();
                            let on_site = mol.on_site_lptraj.get_untracked();
                            desk.simulator_comparison.with_untracked(|comp| {
                                let resolved =
                                    resolve_simulator_trajectory(comp, step, on_site.as_deref());
                                match resolved {
                                    ResolvedSimulatorTrajectory::BundledPreset {
                                        archive, ..
                                    }
                                    | ResolvedSimulatorTrajectory::OnSiteLptraj {
                                        archive, ..
                                    } => archive.interpolate_step(step).atom_hud(idx),
                                    ResolvedSimulatorTrajectory::RedactedInvariant(_) => None,
                                }
                            })
                        });
                    })
                    .into_element(),
            )
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        simulator_canvas_viewport(desk, mol).into_element()
    }
}

/// `360 px`-tall 3D Simulator Theater (`Ghost Diff` · `Split Lockstep` · `Active Only`)
/// ready to drop straight into `Simulator Plugin`.
pub fn simulator_stage(desk: Desk, mol: MoleculeUiState, narrow: bool) -> View {
    view()
        .bg(NIGHT)
        .rounded(px(17.0))
        .p(px(if narrow { 13.0 } else { 17.0 }))
        .gap(px(10.0))
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(8.0))
                .child(dynamic(move || {
                    let step = desk.selected_sim_step.get();
                    let on_site = mol.on_site_lptraj.get();
                    let spotlight = mol.ptx_spotlight.get();
                    let (badge_txt, badge_col, detail_txt) =
                        desk.simulator_comparison.with(|comp| {
                            let resolved =
                                resolve_simulator_trajectory(comp, step, on_site.as_deref());
                            match resolved {
                                ResolvedSimulatorTrajectory::BundledPreset {
                                    preset,
                                    archive,
                                    ..
                                } => (
                                    format!(
                                        "3D LPT1 STAGE · {} · SHA-256 {}…",
                                        preset.chip_label().to_uppercase(),
                                        &archive.header.initial_sha256_prefix_hex()[..12]
                                    ),
                                    AQUA,
                                    format!(
                                        "{} atoms · Step {} / {}",
                                        archive.header.n_atoms,
                                        step,
                                        comp.max_steps()
                                    ),
                                ),
                                ResolvedSimulatorTrajectory::OnSiteLptraj {
                                    label,
                                    archive,
                                    ..
                                } => (
                                    format!(
                                        "ON-SITE LPT1 VERIFIED · {} · SHA-256 {}…",
                                        label,
                                        &archive.header.initial_sha256_prefix_hex()[..12]
                                    ),
                                    LIME,
                                    format!(
                                        "{} atoms · Step {} / {} · local RAM only",
                                        archive.header.n_atoms,
                                        step,
                                        comp.max_steps()
                                    ),
                                ),
                                ResolvedSimulatorTrajectory::RedactedInvariant(proxy) => (
                                    "REDACTED ON-SITE GEOMETRY · EXACT INVARIANT PROXY".to_owned(),
                                    APRICOT,
                                    format!(
                                        "{} ({} atoms) · Step {} / {} · 0 raw coordinates",
                                        proxy.system_formula,
                                        proxy.atom_count,
                                        step,
                                        comp.max_steps()
                                    ),
                                ),
                            }
                        });
                    Some(
                        row()
                            .gap(px(10.0))
                            .flex_wrap()
                            .child(caption(badge_txt, badge_col))
                            .child(body(detail_txt, 12.5, FAINT).tabular_nums())
                            .child(spotlight.map(|k| {
                                view()
                                    .bg(rgb(0x18474c))
                                    .rounded(px(5.0))
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .child(strong(format!("PTX {k}"), 11.0, LIME))
                            })),
                    )
                }))
                .child(
                    row()
                        .gap(px(7.0))
                        .flex_wrap()
                        .child(
                            press("Attach local on-site .lptraj archive", move || {
                                prompt_attach_on_site_lptraj(desk, mol)
                            })
                            .bg(rgb(0x163d41))
                            .hover(|s| s.bg(rgb(0x215156)))
                            .min_h(px(28.0))
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .child(strong(
                                "Attach .lptraj",
                                12.0,
                                ON_NIGHT,
                            )),
                        )
                        .child(
                            press("Copy lupi.live scene", move || {
                                copy_lupi_live_action(desk, mol)
                            })
                            .bg(TEAL)
                            .hover(|s| s.bg(rgb(0x0b7f71)))
                            .min_h(px(28.0))
                            .px(px(11.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .child(glyph(Glyph::UpRight, ON_NIGHT, 13.5))
                            .child(strong(
                                "Copy lupi.live scene",
                                12.0,
                                ON_NIGHT,
                            )),
                        ),
                ),
        )
        .child(
            view()
                .h(px(360.0))
                .w_full()
                .rounded(px(12.0))
                .overflow_hidden()
                .border_1()
                .border_color(rgb(0x204c51))
                .child(simulator_viewport_host(desk, mol)),
        )
        .child(atom_info_hud(mol))
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(8.0))
                .child(
                    row()
                        .gap(px(5.0))
                        .flex_wrap()
                        .children(StageCompareMode::ALL.map(move |m| {
                            pill(
                                m.label(),
                                move || {
                                    let step = desk.selected_sim_step.get();
                                    let on_site = mol.on_site_lptraj.get();
                                    desk.simulator_comparison.with(|comp| {
                                        let resolved = resolve_simulator_trajectory(
                                            comp,
                                            step,
                                            on_site.as_deref(),
                                        );
                                        let max_d = match &resolved {
                                            ResolvedSimulatorTrajectory::BundledPreset {
                                                archive,
                                                ..
                                            }
                                            | ResolvedSimulatorTrajectory::OnSiteLptraj {
                                                archive,
                                                ..
                                            } => archive.max_arm_displacement_a,
                                            ResolvedSimulatorTrajectory::RedactedInvariant(_) => {
                                                0.0
                                            }
                                        };
                                        effective_compare_mode(mol.mode_override.get(), comp, max_d)
                                            == m
                                    })
                                },
                                move || {
                                    if mol.mode_override.get_untracked() == Some(m) {
                                        mol.mode_override.set(None);
                                    } else {
                                        mol.mode_override.set(Some(m));
                                    }
                                },
                            )
                        })),
                )
                .child(
                    row()
                        .gap(px(4.0))
                        .flex_wrap()
                        .children(
                            CameraPreset::ALL.map(move |cp| cam_pill(cp.label(), mol, Some(cp))),
                        )
                        .child(cam_pill("FIT", mol, None)),
                )
                .child(
                    row()
                        .gap(px(5.0))
                        .flex_wrap()
                        .child(pill(
                            "Unit Cell",
                            move || mol.show_unit_cell.get(),
                            move || mol.show_unit_cell.update(|v| *v = !*v),
                        ))
                        .child(pill(
                            "T4 Vectors",
                            move || mol.show_t4_vectors.get(),
                            move || mol.show_t4_vectors.update(|v| *v = !*v),
                        ))
                        .child(pill(
                            "CALM γ",
                            move || mol.show_calm_halos.get(),
                            move || mol.show_calm_halos.update(|v| *v = !*v),
                        ))
                        .child(pill(
                            "Trails",
                            move || mol.show_trails.get(),
                            move || mol.show_trails.update(|v| *v = !*v),
                        ))
                        .child(dynamic(move || {
                            let is_neb = desk
                                .simulator_comparison
                                .with(|c| c.doc.problem_profile == "neb_barrier");
                            is_neb.then(|| {
                                alert_pill(
                                    "10⁵-Atom FP32 Scale",
                                    move || mol.supercell_100k_scale.get(),
                                    move || mol.supercell_100k_scale.update(|v| *v = !*v),
                                )
                            })
                        })),
                ),
        )
}

// ---------------------------------------------------------------------------
// 2. Error Geometry 250px Unit-Cell C' Shear & CALM Shield Stage
// ---------------------------------------------------------------------------

fn shear_visual_magnify(delta: f64) -> f64 {
    let a = delta.abs();
    if a <= 0.0005 {
        260.0
    } else if a <= 0.002 {
        165.0
    } else {
        3.1
    }
}

fn build_active_metal_scene(desk: Desk, mol: MoleculeUiState) -> Option<MetalShearScene> {
    let delta = mol.shear_delta.get();
    let mag = shear_visual_magnify(delta);
    desk.geometry_study.with(|study| {
        if study.elements.is_empty() {
            return None;
        }
        let idx = desk
            .selected_element
            .get()
            .min(study.elements.len().saturating_sub(1));
        Some(MetalShearScene::from_geometry_element(
            &study.elements[idx],
            study.settings.precision,
            delta,
            mag,
        ))
    })
}

fn draw_metal_shear_canvas(
    w: f32,
    h: f32,
    scene: &MetalShearScene,
    mol: MoleculeUiState,
    dragging: bool,
) -> Painter {
    let mut p = draw_stage_backdrop(Painter::new(), 0.0, 0.0, w, h);
    if w < 60.0 || h < 60.0 {
        return p;
    }
    let proj = StageProjector::from_positions_and_cell(
        0.0,
        0.0,
        w,
        h,
        &scene.sheared_pos,
        Some(&scene.sheared_cell),
        mol.camera_quat.get(),
        mol.camera_zoom.get(),
    );

    // Reference undeformed cubic cell (dashed faint) + orthorhombic C' sheared cell
    p = draw_unit_cell_wireframe(p, proj, &scene.cell0, FAINT, true);
    let cell_col = if scene.calm_locked || scene.active_cprime_gpa <= 0.0 {
        RUST
    } else if scene.precision == CurvaturePrecision::Fp32RoundFirst
        && scene.max_t4_cprime_error_gpa >= 8.0
    {
        APRICOT
    } else {
        AQUA
    };
    p = draw_unit_cell_wireframe(p, proj, &scene.sheared_cell, cell_col, false);

    let gammas = vec![scene.calm_gamma as f32; scene.atomic_numbers.len()];
    p = draw_atom_cloud(
        p,
        proj,
        &scene.atomic_numbers,
        &scene.sheared_pos,
        &scene.bonds,
        Some(&scene.undeformed_pos),
        None,
        Some(&gammas),
        scene.is_afm_b2.then_some(&scene.spins),
        None,
        None,
        None,
        None,
        dragging,
    );

    // Orthorhombic shear direction arrows (+x elongation, -y compression)
    let lx = scene.sheared_cell[0];
    let ly = scene.sheared_cell[4];
    let lz = scene.sheared_cell[8];
    let px0 = proj.project([lx, 0.5 * ly, 0.5 * lz]);
    let px1 = proj.project([lx + 0.95, 0.5 * ly, 0.5 * lz]);
    p = draw_arrow_2d(p, (px0.x, px0.y), (px1.x, px1.y), AQUA, 1.8);

    let py0 = proj.project([0.5 * lx, ly + 0.95, 0.5 * lz]);
    let py1 = proj.project([0.5 * lx, ly, 0.5 * lz]);
    p = draw_arrow_2d(p, (py0.x, py0.y), (py1.x, py1.y), APRICOT, 1.8);

    let dft_str = match scene.dft_r2scan_cprime_gpa {
        Some(v) => format!("DFT-r²SCAN {v:.1} GPa"),
        None => format!("Ref C′ {:.1} GPa", scene.ref_cprime_gpa),
    };
    let footer = fmt_minus(format!(
        "FP64 C′ {:.1} GPa  ·  FP32 C′ {:.1} GPa (max T4 Δ {:.1} GPa)  ·  {dft_str}  ·  CALM γ {:.2}",
        scene.cprime_fp64_gpa,
        scene.cprime_fp32_gpa,
        scene.max_t4_cprime_error_gpa,
        scene.calm_gamma
    ));
    p = p
        .font("600 11.2px system-ui")
        .fill_color(ON_NIGHT)
        .text_align(TextAlign::Center)
        .text_baseline(TextBaseline::Middle)
        .fill_text(&footer, w * 0.5, h - 12.5);

    if scene.calm_locked {
        p = draw_calm_lock_border(p, 0.0, 0.0, w, h, scene.calm_gamma);
    }
    draw_axis_gizmo(p, 24.0, h - 26.0, proj.camera_quat)
}

fn geometry_canvas_viewport(desk: Desk, mol: MoleculeUiState) -> CanvasView {
    let size_sig = signal((0.0_f32, 0.0_f32));
    let drag_sig = signal(None::<((f32, f32), [f32; 4], bool)>);

    canvas(move || {
        let (w, h) = size_sig.get();
        let dragging = drag_sig.with(|d| d.is_some_and(|x| x.2));
        match build_active_metal_scene(desk, mol) {
            Some(scene) => draw_metal_shear_canvas(w, h, &scene, mol, dragging),
            None => draw_stage_backdrop(Painter::new(), 0.0, 0.0, w, h),
        }
    })
    .size_full()
    .on_layout(move |b: &Bounds<Points>| size_sig.set((b.size.width.0, b.size.height.0)))
    .cursor(move || {
        if drag_sig.get().is_some() {
            Cursor::Grabbing
        } else {
            Cursor::Grab
        }
    })
    .role(AccessibilityRole::Adjustable)
    .label(move || {
        build_active_metal_scene(desk, mol)
            .map(|s| {
                format!(
                    "3D 2x2x2 {} ({}) orthorhombic C-prime shear unit cell at delta {:.4}, FP64 C-prime {:.1} GPa, FP32 round-first C-prime {:.1} GPa, CALM gamma {:.2}.",
                    s.element,
                    s.structure.to_uppercase(),
                    s.shear_delta,
                    s.cprime_fp64_gpa,
                    s.cprime_fp32_gpa,
                    s.calm_gamma
                )
            })
            .unwrap_or_else(|| "3D unit-cell C-prime shear stage".into())
    })
    .focus_visible(|s| s.outline(px(2.0)).outline_color(LIME))
    .on_press_down(move |e: &PressEvent| {
        drag_sig.set(Some((
            (e.position.x.0, e.position.y.0),
            mol.camera_quat.get_untracked(),
            false,
        )));
    })
    .on_mouse_move(move |e: &MouseEvent| {
        let Some((start, base_q, moved)) = drag_sig.get_untracked() else {
            return;
        };
        if e.pressed_button.is_none() && e.pressure <= 0.0 {
            drag_sig.set(None);
            return;
        }
        let cur = (e.position.x.0, e.position.y.0);
        if moved || (cur.0 - start.0).hypot(cur.1 - start.1) > 3.5 {
            let (w, h) = size_sig.get_untracked();
            mol.camera_quat
                .set(arcball_drag_quat(start, cur, w, h, base_q));
            drag_sig.set(Some((start, base_q, true)));
        }
    })
    .on_press_up(move |_: &PressEvent| {
        drag_sig.set(None);
    })
    .on_press(move |e: &PressEvent| {
        if e.clicks == 0 {
            desk.step_element(1);
        }
    })
    .on_wheel(move |e: &WheelEvent| {
        let dy = e.delta.points(px(16.0)).y.0;
        let factor = (1.0 - dy * 0.0022).clamp(0.82, 1.22);
        mol.camera_zoom
            .update(|z| *z = (*z * factor).clamp(0.45, 3.40));
    })
}

fn geometry_viewport_host(desk: Desk, mol: MoleculeUiState) -> AnyElement {
    #[cfg(target_arch = "wasm32")]
    {
        dynamic(move || {
            if mol.webgl_fallback.get() {
                return Some(geometry_canvas_viewport(desk, mol).into_element());
            }
            Some(
                nsh_core::element::native("lupi-stage")
                    .size_full()
                    .prop("scene", move || {
                        build_active_metal_scene(desk, mol)
                            .map(|s| build_metal_scene_json(&s))
                            .unwrap_or_else(|| json!({ "kind": "metal_unit_cell" }))
                    })
                    .prop("state", move || {
                        build_stage_state_json(0, 1, false, StageCompareMode::GhostDiff, mol)
                    })
                    .on_native_event(move |ev: &NativeEvent| {
                        handle_lupi_native_event(ev, mol, |_| None);
                    })
                    .into_element(),
            )
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        geometry_canvas_viewport(desk, mol).into_element()
    }
}

/// `250 px`-tall interactive **Unit-Cell $C'$ Shear & `CALM` Shield Stage**
/// for `Error Geometry`.
pub fn geometry_shear_stage(desk: Desk, mol: MoleculeUiState) -> View {
    const SHEAR_PRESETS: [(&str, f64, bool); 4] = [
        ("δ = 2×10⁻⁴", 0.0002, false),
        ("δ = 4×10⁻⁴", 0.0004, false),
        ("δ = 1×10⁻³", 0.0010, false),
        ("CALM Halt γ ≥ 2.5", 0.0800, true),
    ];

    view()
        .bg(NIGHT)
        .rounded(px(17.0))
        .overflow_hidden()
        .p(px(16.0))
        .gap(px(10.0))
        .child(
            row()
                .justify_between()
                .items_start()
                .flex_wrap()
                .gap(px(8.0))
                .child(dynamic(move || {
                    let scene = build_active_metal_scene(desk, mol)?;
                    let afm = if scene.is_afm_b2 { " · AFM-B2" } else { "" };
                    let badge = format!(
                        "3D C′ SHEAR & CALM SHIELD · 2×2×2 {} {}{afm}",
                        scene.element,
                        scene.structure.to_uppercase()
                    );
                    let col = if scene.calm_locked { RUST } else { AQUA };
                    let sub = fmt_minus(format!(
                        "diag(1+d, 1−d, 1/(1−d²)) · a₀ = {:.3} Å · {} atoms",
                        scene.a0_angstrom,
                        scene.atomic_numbers.len()
                    ));
                    Some(
                        view()
                            .flex_1()
                            .min_w(px(180.0))
                            .gap(px(2.0))
                            .child(caption(badge, col))
                            .child(body(sub, 12.0, FAINT).tabular_nums()),
                    )
                }))
                .child(
                    row()
                        .gap(px(4.0))
                        .child(cam_pill("ISO", mol, Some(CameraPreset::Iso)))
                        .child(cam_pill("XY", mol, Some(CameraPreset::Xy)))
                        .child(cam_pill("FIT", mol, None)),
                ),
        )
        .child(
            view()
                .h(px(250.0))
                .w_full()
                .rounded(px(12.0))
                .overflow_hidden()
                .border_1()
                .border_color(rgb(0x204c51))
                .child(geometry_viewport_host(desk, mol)),
        )
        .child(
            view()
                .gap(px(6.0))
                .child(
                    row()
                        .gap(px(6.0))
                        .flex_wrap()
                        .children(SHEAR_PRESETS.map(move |(lbl, delta_v, is_halt)| {
                            let sel = move || (mol.shear_delta.get() - delta_v).abs() < 1e-6;
                            if is_halt {
                                alert_pill(lbl, sel, move || mol.shear_delta.set(delta_v))
                            } else {
                                pill(lbl, sel, move || mol.shear_delta.set(delta_v))
                            }
                        })),
                )
                .child(body(
                    "Drag to orbit · wheel to zoom · compares FP64 vs FP32 C′ curvature & DFT-r²SCAN anchor",
                    11.8,
                    FAINT,
                )),
        )
}

// ---------------------------------------------------------------------------
// 3. Dynamics Lab 250px 3D Lennard-Jones Ar2 Dimer Stage
// ---------------------------------------------------------------------------

fn draw_lab_dimer_canvas(
    w: f32,
    h: f32,
    samples: &[Sample],
    step_idx: usize,
    energy_mode: bool,
    mol: MoleculeUiState,
) -> Painter {
    let mut p = draw_stage_backdrop(Painter::new(), 0.0, 0.0, w, h);
    if w < 60.0 || h < 60.0 || samples.is_empty() {
        return p;
    }
    let idx = step_idx.min(samples.len() - 1);
    let cur = samples[idx];
    let sep = cur.separation as f32;
    let half = 0.5 * sep;

    let proj = StageProjector::new(
        0.0,
        0.0,
        w,
        h,
        [0.0, 0.0, 0.0],
        1.45,
        mol.camera_quat.get(),
        mol.camera_zoom.get(),
    );

    // 3D equatorial reference grid & sigma tick ruler
    for g in -3..=3 {
        let gf = g as f32 * 0.5;
        let a0 = proj.project([gf, 0.0, -1.5]);
        let a1 = proj.project([gf, 0.0, 1.5]);
        let b0 = proj.project([-1.5, 0.0, gf]);
        let b1 = proj.project([1.5, 0.0, gf]);
        let alpha = if g == 0 { 0.34 } else { 0.16 };
        p = p
            .stroke_color(AQUA.alpha(alpha))
            .line_width(1.0)
            .begin_path()
            .move_to(a0.x, a0.y)
            .line_to(a1.x, a1.y)
            .move_to(b0.x, b0.y)
            .line_to(b1.x, b1.y)
            .stroke();
    }

    // Trailing oscillation ghost rings from recent samples
    for back in [6_usize, 3] {
        if let Some(prev) = idx.checked_sub(back).and_then(|j| samples.get(j)) {
            let ph = 0.5 * (prev.separation as f32);
            for gx in [-ph, ph] {
                let gp = proj.project([gx, 0.0, 0.0]);
                let gr = (0.5 * gp.px_per_a).clamp(8.0, 72.0);
                p = p
                    .stroke_color(AQUA.alpha(0.18))
                    .line_width(1.0)
                    .begin_path()
                    .arc(gp.x, gp.y, gr, 0.0, TAU)
                    .stroke();
            }
        }
    }

    let r_eq = 2.0_f32.powf(1.0 / 6.0); // 1.122462 sigma LJ force zero
    let repulsive = sep < r_eq;
    let spring_col = if repulsive { APRICOT } else { AQUA };

    let left3 = [-half, 0.0, 0.0];
    let right3 = [half, 0.0, 0.0];
    let pl = proj.project(left3);
    let pr = proj.project(right3);

    // Interatomic spring / separation chord
    p = p
        .stroke_color(spring_col.alpha(0.85))
        .line_width(2.4)
        .begin_path()
        .move_to(pl.x, pl.y)
        .line_to(pr.x, pr.y)
        .stroke();

    // Depth-ordered Argon spheres (1.0 sigma steric shell + radial CPK core)
    let mut atoms = [(-half, pl, -1.0_f32), (half, pr, 1.0_f32)];
    atoms.sort_by(|a, b| a.1.depth.total_cmp(&b.1.depth));
    let ar_info = element_info(18);

    // Reduced LJ force F(r) = 24 * (2 / r^13 - 1 / r^7)
    let inv_r = 1.0 / sep.max(0.75);
    let inv_r6 = inv_r.powi(6);
    let lj_force = 24.0 * inv_r * inv_r6 * (2.0 * inv_r6 - 1.0);
    let f_vec_len = (lj_force.abs() * 0.035).clamp(0.06, 0.58);

    for (ax, pa, side_sign) in atoms {
        let sigma_r = (0.5 * pa.px_per_a).clamp(10.0, 88.0);
        let core_r = sigma_r * 0.54;

        // 1.0 sigma steric Van der Waals shell
        p = p
            .fill_color(AQUA.alpha(0.08))
            .begin_path()
            .arc(pa.x, pa.y, sigma_r, 0.0, TAU)
            .fill()
            .stroke_color(AQUA.alpha(0.56))
            .line_width(1.35)
            .begin_path()
            .arc(pa.x, pa.y, sigma_r, 0.0, TAU)
            .stroke();

        let spec = shade_color(ar_info.cpk_color, 1.55, 0.04);
        let mid = shade_color(ar_info.cpk_color, 1.0, 0.08);
        let rim = shade_color(ar_info.cpk_color, 0.42, 0.24);
        let grad = CanvasGradient::radial(
            point(px(pa.x - core_r * 0.32), px(pa.y - core_r * 0.34)),
            px((core_r * 0.10).max(0.6)),
            point(px(pa.x), px(pa.y)),
            px(core_r.max(1.5)),
        )
        .add_color_stop(percentage(0.0), spec)
        .add_color_stop(percentage(0.55), mid)
        .add_color_stop(percentage(1.0), rim);
        p = p
            .fill_style(grad)
            .begin_path()
            .arc(pa.x, pa.y, core_r, 0.0, TAU)
            .fill();

        // Radial force arrow (+side_sign when lj_force > 0 repulsive, -side_sign when attractive)
        if lj_force.abs() > 0.05 {
            let dir = if lj_force >= 0.0 {
                side_sign
            } else {
                -side_sign
            };
            let tip = proj.project([ax + dir * f_vec_len, 0.0, 0.0]);
            p = draw_arrow_2d(p, (pa.x, pa.y), (tip.x, tip.y), LIME, 1.9);
        }
    }

    let drift_ueps = (cur.total - samples[0].total) * 1.0e6;
    let telem = fmt_minus(if energy_mode {
        format!(
            "r = {:.5} σ  ·  ΔE = {:+.2} × 10⁻⁶ ε  ·  F_LJ = {:+.3} ε/σ",
            cur.separation, drift_ueps, lj_force
        )
    } else {
        format!(
            "r = {:.5} σ ({})  ·  U = {:.4} ε  ·  K = {:.4} ε",
            cur.separation,
            if repulsive {
                "repulsive r < 2¹ᐟ⁶σ"
            } else {
                "attractive well r > 2¹ᐟ⁶σ"
            },
            cur.potential,
            cur.kinetic
        )
    });
    p = p
        .font("600 11.5px system-ui")
        .fill_color(ON_NIGHT)
        .text_align(TextAlign::Center)
        .text_baseline(TextBaseline::Middle)
        .fill_text(&telem, w * 0.5, h - 13.0);

    draw_axis_gizmo(p, 24.0, h - 26.0, proj.camera_quat)
}

fn lab_canvas_viewport(desk: Desk, mol: MoleculeUiState) -> CanvasView {
    let size_sig = signal((0.0_f32, 0.0_f32));
    let drag_sig = signal(None::<((f32, f32), [f32; 4], bool)>);

    canvas(move || {
        let (w, h) = size_sig.get();
        let step = desk.step.get();
        let energy_mode = desk.series.get() == Series::Energy;
        desk.with_samples(|samples| draw_lab_dimer_canvas(w, h, samples, step, energy_mode, mol))
    })
    .size_full()
    .on_layout(move |b: &Bounds<Points>| size_sig.set((b.size.width.0, b.size.height.0)))
    .cursor(move || {
        if drag_sig.get().is_some() {
            Cursor::Grabbing
        } else {
            Cursor::Grab
        }
    })
    .role(AccessibilityRole::Adjustable)
    .label(move || {
        desk.with_samples(|samples| {
            let s = samples.get(desk.step.get()).copied().unwrap_or(Sample {
                step: 0,
                time: 0.0,
                separation: 1.2,
                potential: 0.0,
                kinetic: 0.0,
                total: 0.0,
            });
            format!(
                "3D Lennard-Jones Ar2 dimer stage, step {} of 400, separation {:.5} sigma. Drag to orbit, wheel to zoom.",
                s.step, s.separation
            )
        })
    })
    .focus_visible(|s| s.outline(px(2.0)).outline_color(LIME))
    .on_press_down(move |e: &PressEvent| {
        drag_sig.set(Some((
            (e.position.x.0, e.position.y.0),
            mol.camera_quat.get_untracked(),
            false,
        )));
    })
    .on_mouse_move(move |e: &MouseEvent| {
        let Some((start, base_q, moved)) = drag_sig.get_untracked() else {
            return;
        };
        if e.pressed_button.is_none() && e.pressure <= 0.0 {
            drag_sig.set(None);
            return;
        }
        let cur = (e.position.x.0, e.position.y.0);
        if moved || (cur.0 - start.0).hypot(cur.1 - start.1) > 3.5 {
            let (w, h) = size_sig.get_untracked();
            mol.camera_quat
                .set(arcball_drag_quat(start, cur, w, h, base_q));
            drag_sig.set(Some((start, base_q, true)));
        }
    })
    .on_press_up(move |_: &PressEvent| {
        drag_sig.set(None);
    })
    .on_press(move |e: &PressEvent| {
        if e.clicks == 0 {
            desk.move_sample(1);
        }
    })
    .on_wheel(move |e: &WheelEvent| {
        let dy = e.delta.points(px(16.0)).y.0;
        let factor = (1.0 - dy * 0.0022).clamp(0.82, 1.22);
        mol.camera_zoom
            .update(|z| *z = (*z * factor).clamp(0.50, 3.20));
    })
}

fn lab_viewport_host(desk: Desk, mol: MoleculeUiState) -> AnyElement {
    #[cfg(target_arch = "wasm32")]
    {
        dynamic(move || {
            if mol.webgl_fallback.get() {
                return Some(lab_canvas_viewport(desk, mol).into_element());
            }
            Some(
                nsh_core::element::native("lupi-stage")
                    .size_full()
                    .prop("scene", move || {
                        let step = desk.step.get();
                        desk.with_samples(|samples| {
                            let init_tot = samples.first().map_or(0.0, |s| s.total);
                            let cur = samples
                                .get(step.min(samples.len().saturating_sub(1)))
                                .copied()
                                .unwrap_or(Sample {
                                    step: 0,
                                    time: 0.0,
                                    separation: 1.2,
                                    potential: 0.0,
                                    kinetic: 0.0,
                                    total: 0.0,
                                });
                            build_dimer_scene_json(cur, init_tot)
                        })
                    })
                    .prop("state", move || {
                        let step = desk.step.get();
                        let max_s = desk.with_samples(|s| s.len().saturating_sub(1));
                        build_stage_state_json(
                            step,
                            max_s,
                            desk.playing.get(),
                            StageCompareMode::ActiveOnly,
                            mol,
                        )
                    })
                    .on_native_event(move |ev: &NativeEvent| {
                        handle_lupi_native_event(ev, mol, |_| None);
                    })
                    .into_element(),
            )
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        lab_canvas_viewport(desk, mol).into_element()
    }
}

/// `250 px`-tall 3D interactive Lennard-Jones $\mathrm{Ar}_2$ dimer stage for
/// `Dynamics Lab`.
pub fn lab_dimer_stage(desk: Desk, mol: MoleculeUiState) -> View {
    view()
        .gap(px(8.0))
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(8.0))
                .child(caption(
                    "3D LENNARD-JONES Ar₂ DIMER · SYMPLECTIC NVE OSCILLATOR (1.0 σ SHELLS)",
                    AQUA,
                ))
                .child(
                    row()
                        .gap(px(4.0))
                        .child(cam_pill("ISO", mol, Some(CameraPreset::Iso)))
                        .child(cam_pill("XY", mol, Some(CameraPreset::Xy)))
                        .child(cam_pill("FIT", mol, None)),
                ),
        )
        .child(
            view()
                .h(px(250.0))
                .w_full()
                .rounded(px(12.0))
                .overflow_hidden()
                .border_1()
                .border_color(rgb(0x204c51))
                .child(lab_viewport_host(desk, mol)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geometry::{GeometrySettings, GeometryStudy},
        simulator::{LiteraturePreset, assert_no_raw_coordinates},
    };

    #[test]
    fn auto_compare_mode_selects_split_lockstep_for_nve_and_ghost_diff_for_relax_neb_elastic() {
        let cantor =
            SimulatorComparison::bundled_preset(LiteraturePreset::TorchSimCantorHeaRelax).unwrap();
        let argy =
            SimulatorComparison::bundled_preset(LiteraturePreset::TorchSimArgyroditeNeb).unwrap();
        let van =
            SimulatorComparison::bundled_preset(LiteraturePreset::TorchSimVanadiumBorn).unwrap();
        let cu = SimulatorComparison::bundled_preset(LiteraturePreset::LammpsCuCascade).unwrap();

        assert_eq!(
            effective_compare_mode(None, &cantor, 0.25),
            StageCompareMode::GhostDiff
        );
        assert_eq!(
            effective_compare_mode(None, &argy, 0.80),
            StageCompareMode::GhostDiff
        );
        assert_eq!(
            effective_compare_mode(None, &van, 0.05),
            StageCompareMode::GhostDiff
        );
        assert_eq!(
            effective_compare_mode(None, &cu, 0.40),
            StageCompareMode::SplitLockstep
        );
        assert_eq!(
            effective_compare_mode(None, &cantor, 1.75),
            StageCompareMode::SplitLockstep
        );
        assert_eq!(
            effective_compare_mode(Some(StageCompareMode::ActiveOnly), &cu, 4.0),
            StageCompareMode::ActiveOnly
        );
    }

    #[test]
    fn lupi_stage_json_scene_contracts_cover_all_five_scene_kinds() {
        let cantor =
            SimulatorComparison::bundled_preset(LiteraturePreset::TorchSimCantorHeaRelax).unwrap();
        let proxy = RedactedInvariantSnapshot::from_comparison(&cantor, 12);
        let redacted_json = build_simulator_scene_json(
            &cantor,
            &ResolvedSimulatorTrajectory::RedactedInvariant(proxy),
        );
        assert_eq!(redacted_json["kind"], "redacted_invariant");
        assert_no_raw_coordinates(&redacted_json, "$")
            .expect("Tier C redacted scene JSON must contain zero raw coordinates");

        let study = GeometryStudy::evaluate(GeometrySettings::default()).unwrap();
        let v_row = &study.elements[study.index_of_element("V").unwrap()];
        let metal = MetalShearScene::from_geometry_element(
            v_row,
            CurvaturePrecision::Fp64SubtractFirst,
            0.0004,
            150.0,
        );
        let metal_json = build_metal_scene_json(&metal);
        assert_eq!(metal_json["kind"], "metal_unit_cell");
        assert_eq!(metal_json["element"], "V");

        let dimer_json = build_dimer_scene_json(
            Sample {
                step: 20,
                time: 0.1,
                separation: 1.14,
                potential: -0.98,
                kinetic: 0.08,
                total: -0.90,
            },
            -0.90,
        );
        assert_eq!(dimer_json["kind"], "dimer");
        assert_eq!(dimer_json["atomic_number"], 18);
    }
}
