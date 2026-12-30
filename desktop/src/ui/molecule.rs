#![forbid(unsafe_code)]
//! Dual-engine 4D Atomistic Observatory & Invariant Stage for `Lupine Desktop v1.0.0`.
//!
//! - On WebAssembly (`wasm32`) when `!mol.webgl_fallback.get()`: mounts the
//!   registered `<lupi-stage>` WebGL2 native custom element with zero-thrash
//!   trajectory-identity `"scene"` memoization and lightweight scalar `"state"`
//!   updates (`60–120 Hz` fractional Hermite `step: f64` + 10 Observatory props).
//! - On native Desktop (`not(wasm32)`) or when `mol.webgl_fallback.get()` is
//!   `true`: mounts a pure-Rust interactive 3D `CanvasView` (`Painter`) with
//!   full 4D Observatory parity (triclinic `pbc_mask` MIC bonds &
//!   `r_min` chords, `1×1×1` / `+Ghost` / `2×2×2` supercells, `[hkl]` plane
//!   culling + flat cross-section caps, 8 scientific colormaps + histogram
//!   colorbar, Wigner–Seitz `AQUA` vacancy cubes & CNA crystal phase, `X-Ray`
//!   bulk filtering, 2.5D `CALM γ` / `|ΔF_T4|` / mobile-ion percolation
//!   envelopes, 2/3/4-atom `Shift+Click` MIC metrology + $g(r)$ RDF inset, and
//!   MIC-unwrapped cubic Hermite fractional-step playback).

use super::*;
use crate::{
    desk::{Desk, Series},
    geometry::CurvaturePrecision,
    molecule::{
        BulkFilterMode, CALM_GAMMA_LOCK_THRESHOLD, CLOSE_CONTACT_CHORD_THRESHOLD_A,
        CRYSTAL_PHASES_ALL, CameraPreset, ClipHklMode, ClosestMicContact, ColormapMode, DefectRole,
        DualArmSnapshot, IsosurfaceMode, LptrajArchive, LupiSceneSource, MetalShearScene,
        PeriodicBond, ProjectedPoint, RedactedInvariantSnapshot, ResolvedSimulatorTrajectory,
        SelectedAtomHud, StageCompareMode, StageProjector, SupercellMode, UNIT_CELL_EDGES,
        VacancySite, analyze_wigner_seitz, arcball_drag_quat, auto_stage_compare_mode,
        build_periodic_cell, classify_crystal_phases, compute_histogram_16, compute_rdf_curve,
        crystal_phase_color, defect_role_color, dist3, dot3, element_info, encode_base64,
        encode_lupi_live_deep_link, expand_periodic_supercell, extract_observatory_isosurface_mesh,
        map_observatory_colormap, measure_angle_mic, measure_dihedral_mic, measure_pair_mic,
        quat_rotate_vec3, rdf_first_peak_g, resolve_simulator_trajectory,
        sample_ion_percolation_waypoints, unit_cell_vertices,
    },
    simulator::{LiteraturePreset, SimulatorComparison, SimulatorSourceKind},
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
    cell::RefCell,
    f32::consts::{PI, TAU},
    sync::Arc,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimulatorSceneCacheKey {
    pub comparison_id: String,
    pub initial_sha256: String,
    pub preset_id: Option<String>,
    pub byo_lptraj_sha256: Option<String>,
}

impl SimulatorSceneCacheKey {
    pub fn from_inputs(
        comp: &SimulatorComparison,
        on_site: Option<&(String, Vec<u8>, LptrajArchive)>,
    ) -> Self {
        let preset_id = match comp.source_kind {
            SimulatorSourceKind::BundledPreset(p) => Some(p.id().to_owned()),
            _ => comp.doc.preset_id.clone().or_else(|| {
                LiteraturePreset::from_id(&comp.doc.comparison_id).map(|p| p.id().to_owned())
            }),
        };
        let byo_lptraj_sha256 = on_site
            .filter(|(_, _, arch)| arch.verify_against_comparison(comp).is_ok())
            .map(|(label, bytes, arch)| {
                format!(
                    "{}:{}:{}",
                    label,
                    bytes.len(),
                    arch.header.initial_sha256_hex
                )
            });
        Self {
            comparison_id: comp.doc.comparison_id.clone(),
            initial_sha256: comp.doc.initial_structure_commitment_sha256.clone(),
            preset_id,
            byo_lptraj_sha256,
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct CachedSimulatorScene {
    pub key: SimulatorSceneCacheKey,
    pub value: Value,
    pub serialized_json: String,
    pub builds_count: u64,
}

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
    pub colormap_mode: Signal<ColormapMode>,
    pub supercell_mode: Signal<SupercellMode>,
    pub clip_hkl: Signal<ClipHklMode>,
    pub clip_offset: Signal<f64>,
    pub clip_slab: Signal<f64>,
    pub bulk_filter: Signal<BulkFilterMode>,
    pub isosurface_mode: Signal<IsosurfaceMode>,
    pub isosurface_level: Signal<f64>,
    pub show_rdf: Signal<bool>,
    pub measured_atoms: Signal<Vec<usize>>,
    pub shear_delta: Signal<f64>,
    pub ptx_spotlight: Signal<Option<String>>,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub webgl_fallback: Signal<bool>,
    pub on_site_lptraj: Signal<Option<OnSiteLptrajSlot>>,
    pub on_site_status: Signal<Option<String>>,
    pub on_site_ws_target: Signal<String>,
    pub download_request: Signal<Option<(u64, String, String, String)>>,
    scene_cache: Stored<RefCell<Option<CachedSimulatorScene>>>,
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
            colormap_mode: signal(ColormapMode::Species),
            supercell_mode: signal(SupercellMode::Unit1x1x1),
            clip_hkl: signal(ClipHklMode::Off),
            clip_offset: signal(0.0),
            clip_slab: signal(0.0),
            bulk_filter: signal(BulkFilterMode::All),
            isosurface_mode: signal(IsosurfaceMode::Off),
            isosurface_level: signal(1.2),
            show_rdf: signal(false),
            measured_atoms: signal(Vec::new()),
            shear_delta: signal(0.0004),
            ptx_spotlight: signal(None),
            webgl_fallback: signal(false),
            on_site_lptraj: signal(None),
            on_site_status: signal(None),
            on_site_ws_target: signal(String::new()),
            download_request: signal(None),
            scene_cache: stored(RefCell::new(None)),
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

    pub fn toggle_measured_atom(self, atom_idx: usize) {
        self.measured_atoms.update(|list| {
            if let Some(pos) = list.iter().position(|&x| x == atom_idx) {
                list.remove(pos);
            } else {
                if list.len() >= 4 {
                    list.remove(0);
                }
                list.push(atom_idx);
            }
        });
    }

    /// Memoizes `<lupi-stage>`'s `"scene"` JSON strictly by trajectory identity
    /// (`comparison_id`, `initial_sha256`, `preset_id`, `byo_lptraj_sha256`), so
    /// `"scene"` is constructed and Base64-encoded at most **once** per experiment load
    /// and never re-encoded during `60–120 Hz` fractional step playback.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub fn cached_simulator_scene_json(
        self,
        comp: &SimulatorComparison,
        on_site: Option<&(String, Vec<u8>, LptrajArchive)>,
    ) -> CachedSimulatorScene {
        self.scene_cache
            .with(|slot| memoize_simulator_scene_json(slot, comp, on_site))
    }
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn memoize_simulator_scene_json(
    slot: &RefCell<Option<CachedSimulatorScene>>,
    comp: &SimulatorComparison,
    on_site: Option<&(String, Vec<u8>, LptrajArchive)>,
) -> CachedSimulatorScene {
    let key = SimulatorSceneCacheKey::from_inputs(comp, on_site);
    let mut guard = slot.borrow_mut();
    if let Some(existing) = guard.as_ref()
        && existing.key == key
    {
        return existing.clone();
    }
    let prev_builds = guard.as_ref().map_or(0, |c| c.builds_count);
    let resolved = resolve_simulator_trajectory(comp, 0, on_site);
    let value = build_simulator_scene_json(comp, &resolved);
    let serialized_json = serde_json::to_string(&value).unwrap_or_default();
    let entry = CachedSimulatorScene {
        key,
        value,
        serialized_json,
        builds_count: prev_builds + 1,
    };
    *guard = Some(entry.clone());
    entry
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
        ResolvedSimulatorTrajectory::BundledPreset { preset, .. } => {
            json!({
                "kind": "preset_lptraj",
                "preset_id": preset.id(),
                "url": format!("./trajectories/{}.lptraj", preset.id()),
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

#[allow(dead_code)]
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
pub fn build_dimer_series_scene_json(samples: &[Sample]) -> Value {
    let seps: Vec<f64> = samples.iter().map(|s| s.separation).collect();
    let enes: Vec<f64> = samples.iter().map(|s| s.potential).collect();
    json!({
        "kind": "dimer",
        "atomic_number": 18,
        "sigma_angstrom": 3.405,
        "separations_sigma": seps,
        "energies_epsilon": enes,
    })
}

#[inline]
fn round4(v: f64) -> f64 {
    if v.is_finite() {
        (v * 10_000.0).round() / 10_000.0
    } else {
        0.0
    }
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
#[derive(Clone, Debug)]
pub struct StageStateInput {
    pub camera_preset: CameraPreset,
    pub camera_nonce: u64,
    pub selected_atom: Option<usize>,
    pub show_unit_cell: bool,
    pub show_t4_vectors: bool,
    pub show_calm_halos: bool,
    pub show_trails: bool,
    pub supercell_100k_scale: bool,
    pub ptx_spotlight: Option<String>,
    pub on_site_ws_target: String,
    pub colormap_mode: ColormapMode,
    pub supercell_mode: SupercellMode,
    pub clip_hkl: ClipHklMode,
    pub clip_offset: f64,
    pub clip_slab: f64,
    pub bulk_filter: BulkFilterMode,
    pub isosurface_mode: IsosurfaceMode,
    pub isosurface_level: f64,
    pub show_rdf: bool,
    pub measured_atoms: Vec<usize>,
    pub download_request: Option<(u64, String, String, String)>,
}

impl Default for StageStateInput {
    fn default() -> Self {
        Self {
            camera_preset: CameraPreset::Iso,
            camera_nonce: 0,
            selected_atom: None,
            show_unit_cell: true,
            show_t4_vectors: true,
            show_calm_halos: true,
            show_trails: true,
            supercell_100k_scale: false,
            ptx_spotlight: None,
            on_site_ws_target: String::new(),
            colormap_mode: ColormapMode::Species,
            supercell_mode: SupercellMode::Unit1x1x1,
            clip_hkl: ClipHklMode::Off,
            clip_offset: 0.0,
            clip_slab: 0.0,
            bulk_filter: BulkFilterMode::All,
            isosurface_mode: IsosurfaceMode::Off,
            isosurface_level: 1.2,
            show_rdf: false,
            measured_atoms: Vec::new(),
            download_request: None,
        }
    }
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn build_stage_state_json_from_input(
    step: f64,
    max_step: usize,
    mode: StageCompareMode,
    mut input: StageStateInput,
) -> Value {
    if input.measured_atoms.len() > 4 {
        input.measured_atoms.truncate(4);
    }
    let mut obj = serde_json::Map::with_capacity(24);
    obj.insert("step".into(), json!(round4(step)));
    obj.insert("max_steps".into(), json!(max_step));
    obj.insert("mode".into(), json!(mode.id()));
    obj.insert("camera_preset".into(), json!(input.camera_preset.id()));
    obj.insert("camera_nonce".into(), json!(input.camera_nonce));
    obj.insert("selected_atom".into(), json!(input.selected_atom));
    obj.insert("show_unit_cell".into(), json!(input.show_unit_cell));
    obj.insert("show_t4_vectors".into(), json!(input.show_t4_vectors));
    obj.insert("show_calm_halos".into(), json!(input.show_calm_halos));
    obj.insert("show_trails".into(), json!(input.show_trails));
    obj.insert(
        "supercell_100k_scale".into(),
        json!(input.supercell_100k_scale),
    );
    obj.insert("ptx_spotlight".into(), json!(input.ptx_spotlight));
    obj.insert("on_site_ws_target".into(), json!(input.on_site_ws_target));
    obj.insert("colormap_mode".into(), json!(input.colormap_mode.id()));
    obj.insert("supercell_mode".into(), json!(input.supercell_mode.id()));
    obj.insert("clip_hkl".into(), json!(input.clip_hkl.id()));
    obj.insert(
        "clip_offset".into(),
        json!(round4(input.clip_offset.clamp(-1.0, 1.0))),
    );
    obj.insert("clip_slab".into(), json!(round4(input.clip_slab.max(0.0))));
    obj.insert("bulk_filter".into(), json!(input.bulk_filter.id()));
    obj.insert("isosurface_mode".into(), json!(input.isosurface_mode.id()));
    obj.insert(
        "isosurface_level".into(),
        json!(round4(input.isosurface_level)),
    );
    obj.insert("show_rdf".into(), json!(input.show_rdf));
    obj.insert("measured_atoms".into(), json!(input.measured_atoms));

    if let Some((nonce, filename, mime, b64)) = input.download_request {
        obj.insert(
            "download_request".into(),
            json!({
                "nonce": nonce,
                "filename": filename,
                "mime": mime,
                "b64": b64,
            }),
        );
    }
    Value::Object(obj)
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn build_stage_state_json(
    step: f64,
    max_step: usize,
    mode: StageCompareMode,
    mol: MoleculeUiState,
) -> Value {
    build_stage_state_json_from_input(
        step,
        max_step,
        mode,
        StageStateInput {
            camera_preset: mol.camera_preset.get(),
            camera_nonce: mol.camera_nonce.get(),
            selected_atom: mol.selected_atom.get().map(|s| s.atom_index),
            show_unit_cell: mol.show_unit_cell.get(),
            show_t4_vectors: mol.show_t4_vectors.get(),
            show_calm_halos: mol.show_calm_halos.get(),
            show_trails: mol.show_trails.get(),
            supercell_100k_scale: mol.supercell_100k_scale.get(),
            ptx_spotlight: mol.ptx_spotlight.get(),
            on_site_ws_target: mol.on_site_ws_target.get(),
            colormap_mode: mol.colormap_mode.get(),
            supercell_mode: mol.supercell_mode.get(),
            clip_hkl: mol.clip_hkl.get(),
            clip_offset: mol.clip_offset.get(),
            clip_slab: mol.clip_slab.get(),
            bulk_filter: mol.bulk_filter.get(),
            isosurface_mode: mol.isosurface_mode.get(),
            isosurface_level: mol.isosurface_level.get(),
            show_rdf: mol.show_rdf.get(),
            measured_atoms: mol.measured_atoms.get(),
            download_request: mol.download_request.get(),
        },
    )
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
                    "Live 127.0.0.1 LPT2 stream active ({host} · {na} atoms · {nf} frames · 0 cloud bytes)."
                ),
                ("connected", _, _) => {
                    format!(
                        "Connected to on-site loopback WebSocket {host} — awaiting LPT2 / i-PI frames…"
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
        "measureAtoms" | "measure_atoms" => {
            if let Some(arr) = ev
                .data
                .get("measured_atoms")
                .or_else(|| ev.data.get("atoms"))
                .or_else(|| ev.data.get("indices"))
                .and_then(Value::as_array)
            {
                let parsed: Vec<usize> = arr
                    .iter()
                    .filter_map(Value::as_u64)
                    .take(4)
                    .map(|v| v as usize)
                    .collect();
                mol.measured_atoms.set(parsed);
            }
        }
        "observatoryState" | "observatory_state" => {
            if let Some(cm) = ev
                .data
                .get("colormap_mode")
                .and_then(Value::as_str)
                .and_then(ColormapMode::from_id)
            {
                mol.colormap_mode.set(cm);
            }
            if let Some(sc) = ev
                .data
                .get("supercell_mode")
                .and_then(Value::as_str)
                .and_then(SupercellMode::from_id)
            {
                mol.supercell_mode.set(sc);
            }
            if let Some(hk) = ev
                .data
                .get("clip_hkl")
                .and_then(Value::as_str)
                .and_then(ClipHklMode::from_id)
            {
                mol.clip_hkl.set(hk);
            }
            if let Some(off) = ev.data.get("clip_offset").and_then(Value::as_f64) {
                mol.clip_offset.set(off.clamp(-1.0, 1.0));
            }
            if let Some(bf) = ev
                .data
                .get("bulk_filter")
                .and_then(Value::as_str)
                .and_then(BulkFilterMode::from_id)
            {
                mol.bulk_filter.set(bf);
            }
            if let Some(iso) = ev
                .data
                .get("isosurface_mode")
                .and_then(Value::as_str)
                .and_then(IsosurfaceMode::from_id)
            {
                mol.isosurface_mode.set(iso);
            }
            if let Some(rdf) = ev.data.get("show_rdf").and_then(Value::as_bool) {
                mol.show_rdf.set(rdf);
            }
        }
        "selectAtom" | "select_atom" => {
            if let Some(arr) = ev.data.get("measured_atoms").and_then(Value::as_array) {
                let parsed: Vec<usize> = arr
                    .iter()
                    .filter_map(Value::as_u64)
                    .take(4)
                    .map(|v| v as usize)
                    .collect();
                mol.measured_atoms.set(parsed);
            }
            let shift_held = ev
                .data
                .get("shift")
                .or_else(|| ev.data.get("shiftKey"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let idx_opt = ev
                .data
                .get("atom_index")
                .or_else(|| ev.data.get("index"))
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            match idx_opt {
                Some(idx) => {
                    if shift_held && ev.data.get("measured_atoms").is_none() {
                        mol.toggle_measured_atom(idx);
                    }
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
        .bg(move || if selected() { LIME } else { NIGHT_KEY })
        .border_1()
        .border_color(move || if selected() { LIME } else { NIGHT_MULLION })
        .hover(move |s| {
            s.bg(move || {
                if selected() {
                    rgb(0xf0d68c)
                } else {
                    NIGHT_KEY_HOVER
                }
            })
        })
        .min_h(px(26.0))
        .px(px(9.0))
        .py(px(3.5))
        .rounded(px(1.0))
        .child(strong(label, 11.5, INK).text_color(move || if selected() { INK } else { ON_NIGHT }))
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
        .bg(move || if selected() { APRICOT } else { NIGHT_KEY })
        .border_1()
        .border_color(move || {
            if selected() {
                APRICOT
            } else {
                APRICOT.alpha(0.55)
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if selected() {
                    rgb(0xf0a06f)
                } else {
                    NIGHT_KEY_HOVER
                }
            })
        })
        .min_h(px(26.0))
        .px(px(9.0))
        .py(px(3.5))
        .rounded(px(1.0))
        .child(strong(label, 11.5, INK).text_color(move || if selected() { INK } else { APRICOT }))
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
    .bg(move || if active() { TEAL } else { NIGHT_KEY })
    .border_1()
    .border_color(move || if active() { AQUA } else { NIGHT_MULLION })
    .hover(move |s| {
        s.bg(move || {
            if active() {
                COBALT_HOVER
            } else {
                NIGHT_KEY_HOVER
            }
        })
    })
    .min_h(px(25.0))
    .px(px(7.5))
    .py(px(2.5))
    .rounded(px(1.0))
    .child(
        strong(label, 11.0, ON_NIGHT)
            .font_family("monospace")
            .text_color(move || if active() { ON_NIGHT } else { FAINT }),
    )
}

fn mini_pill(
    label: &'static str,
    selected: impl Fn() -> bool + Copy + 'static,
    on_click: impl Fn() + 'static,
) -> View {
    press(label, on_click)
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..Default::default()
        })
        .bg(move || if selected() { TEAL } else { NIGHT_KEY })
        .border_1()
        .border_color(move || if selected() { AQUA } else { NIGHT_MULLION })
        .hover(move |s| {
            s.bg(move || {
                if selected() {
                    COBALT_HOVER
                } else {
                    NIGHT_KEY_HOVER
                }
            })
        })
        .min_h(px(23.0))
        .px(px(7.0))
        .py(px(2.0))
        .rounded(px(1.0))
        .child(
            strong(label, 10.8, ON_NIGHT)
                .text_color(move || if selected() { ON_NIGHT } else { FAINT }),
        )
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
        let a_idx = hud.atom_index;
        let in_measure = mol.measured_atoms.with(|m| m.contains(&a_idx));
        Some(
            row()
                .w_full()
                .min_w(px(0.0))
                .justify_between()
                .flex_wrap()
                .gap(px(8.0))
                .bg(NIGHT_RAISED)
                .border_1()
                .border_color(gamma_col)
                .rounded(px(0.0))
                .px(px(11.0))
                .py(px(6.0))
                .child(
                    row()
                        .gap(px(8.0))
                        .flex_wrap()
                        .min_w(px(0.0))
                        .child(view().size(px(10.0)).rounded(px(0.0)).bg(info.cpk_color))
                        .child(strong(
                            format!("{} #{} ({})", hud.symbol, hud.atom_index + 1, info.name),
                            12.2,
                            LIME,
                        ))
                        .child(
                            body(summary, 11.8, ON_NIGHT)
                                .font_family("monospace")
                                .tabular_nums()
                                .min_w(px(0.0)),
                        ),
                )
                .child(
                    row()
                        .gap(px(6.0))
                        .child(
                            press("Toggle atom in 2/3/4-atom metrology tuple", move || {
                                mol.toggle_measured_atom(a_idx)
                            })
                            .bg(if in_measure { TEAL } else { NIGHT_KEY })
                            .border_1()
                            .border_color(if in_measure { AQUA } else { NIGHT_MULLION })
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(1.0))
                            .hover(|s| s.bg(NIGHT_KEY_HOVER))
                            .child(strong(
                                if in_measure {
                                    "Measured ✓"
                                } else {
                                    "+Measure"
                                },
                                11.0,
                                if in_measure { ON_NIGHT } else { AQUA },
                            )),
                        )
                        .child(
                            press("Clear selected atom", move || mol.selected_atom.set(None))
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(1.0))
                                .border_1()
                                .border_color(NIGHT_MULLION)
                                .bg(NIGHT_KEY)
                                .hover(|s| s.bg(NIGHT_KEY_HOVER))
                                .child(strong("Dismiss ×", 11.0, FAINT)),
                        ),
                ),
        )
    })
}

fn populate_sample_metrology_tuple(desk: Desk, mol: MoleculeUiState) {
    let step_f = desk.sim_step_f64.get_untracked();
    let on_site = mol.on_site_lptraj.get_untracked();
    let tuple = desk.simulator_comparison.with_untracked(|comp| {
        let resolved =
            resolve_simulator_trajectory(comp, step_f.round() as usize, on_site.as_deref());
        let (ResolvedSimulatorTrajectory::BundledPreset { archive, .. }
        | ResolvedSimulatorTrajectory::OnSiteLptraj { archive, .. }) = resolved
        else {
            return Vec::new();
        };
        let snap = archive.interpolate_step_f64(step_f);
        let n = snap.active_pos.len();
        if n < 2 {
            return Vec::new();
        }
        let pcell = build_periodic_cell(Some(&snap.cell), snap.pbc_mask, &snap.active_pos);
        let anchor = snap
            .active_mic_contact
            .map(|c| c.i)
            .unwrap_or_else(|| snap.hero_atom_index.min(n - 1));
        let mut dists: Vec<(f64, usize)> = (0..n)
            .filter(|&j| j != anchor)
            .map(|j| {
                let d = pcell.mic_delta(snap.active_pos[anchor], snap.active_pos[j]);
                ((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt(), j)
            })
            .collect();
        dists.sort_by(|a, b| a.0.total_cmp(&b.0));
        match dists.as_slice() {
            [(_, n1), (_, n2), ..] => vec![*n1, anchor, *n2],
            [(_, n1)] => vec![anchor, *n1],
            [] => Vec::new(),
        }
    });
    if !tuple.is_empty() {
        mol.measured_atoms.set(tuple);
    }
}

fn metrology_and_rdf_hud(desk: Desk, mol: MoleculeUiState) -> AnyElement {
    dynamic(move || {
        let measured = mol.measured_atoms.get();
        let show_rdf = mol.show_rdf.get();
        if measured.len() < 2 && !show_rdf {
            return None;
        }
        let step_f = desk.sim_step_f64.get();
        let on_site = mol.on_site_lptraj.get();
        let summary = desk.simulator_comparison.with(|comp| {
            let resolved =
                resolve_simulator_trajectory(comp, step_f.round() as usize, on_site.as_deref());
            let (ResolvedSimulatorTrajectory::BundledPreset { archive, .. }
            | ResolvedSimulatorTrajectory::OnSiteLptraj { archive, .. }) = resolved
            else {
                return Some("Tier C zero-coordinate run: attach local .lptraj for multi-atom MIC metrology & g(r).".to_owned());
            };
            let snap = archive.interpolate_step_f64(step_f);
            let pcell = build_periodic_cell(Some(&snap.cell), snap.pbc_mask, &snap.active_pos);
            let mut parts = Vec::new();
            let atom_tag = |i: usize| -> String {
                let sym = snap
                    .atomic_numbers
                    .get(i)
                    .map_or("X", |&z| element_info(z).symbol);
                format!("{sym}#{}", i + 1)
            };
            if measured.len() >= 2
                && let Some(pm) = measure_pair_mic(&pcell, &snap.active_pos, measured[0], measured[1])
            {
                let pbc_tag = if pm.image_shift != [0, 0, 0] {
                    " (MIC PBC)"
                } else {
                    ""
                };
                parts.push(format!(
                    "r({}–{}) = {:.3} Å{pbc_tag}",
                    atom_tag(pm.i),
                    atom_tag(pm.j),
                    pm.distance_a
                ));
            }
            if measured.len() >= 3
                && let Some(am) = measure_angle_mic(
                    &pcell,
                    &snap.active_pos,
                    measured[0],
                    measured[1],
                    measured[2],
                )
            {
                parts.push(format!(
                    "θ({}–{}–{}) = {:.2}°",
                    atom_tag(am.a),
                    atom_tag(am.vertex_b),
                    atom_tag(am.c),
                    am.angle_deg
                ));
            }
            if measured.len() >= 4
                && let Some(dm) = measure_dihedral_mic(
                    &pcell,
                    &snap.active_pos,
                    measured[0],
                    measured[1],
                    measured[2],
                    measured[3],
                )
            {
                parts.push(fmt_minus(format!(
                    "φ({}–{}–{}–{}) = {:+.1}°",
                    atom_tag(dm.a),
                    atom_tag(dm.b),
                    atom_tag(dm.c),
                    atom_tag(dm.d),
                    dm.dihedral_deg
                )));
            }
            if show_rdf {
                let rdf = compute_rdf_curve(&pcell, &snap.atomic_numbers, &snap.active_pos, 5.8, 48);
                let cn_at_35 = rdf
                    .r_centers_a
                    .iter()
                    .zip(rdf.running_cn.iter())
                    .rfind(|&(&r, _)| r <= 3.35)
                    .map_or(0.0, |(_, &cn)| cn);
                parts.push(format!(
                    "g(r) r₁ = {:.2} Å (peak {:.1} · CN ≤ 3.3Å: {:.1} · ZBL floor {:.2} Å)",
                    rdf.first_peak_r_a,
                    rdf_first_peak_g(&rdf),
                    cn_at_35,
                    rdf.zbl_floor_a
                ));
            }
            (!parts.is_empty()).then(|| parts.join("   ·   "))
        })?;

        Some(
            view()
                .w_full()
                .min_w(px(0.0))
                .gap(px(3.5))
                .bg(NIGHT_RAISED)
                .border_1()
                .border_color(AQUA.alpha(0.55))
                .rounded(px(0.0))
                .px(px(11.0))
                .py(px(6.0))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(caption("METROLOGY & g(r)", AQUA))
                        .child(
                            row()
                                .gap(px(6.0))
                                .flex_wrap()
                                .child((!measured.is_empty()).then(|| {
                                    press("Clear measured atoms", move || {
                                        mol.measured_atoms.set(Vec::new())
                                    })
                                    .px(px(6.5))
                                    .py(px(2.0))
                                    .rounded(px(1.0))
                                    .border_1()
                                    .border_color(NIGHT_MULLION)
                                    .bg(NIGHT_KEY)
                                    .hover(|s| s.bg(NIGHT_KEY_HOVER))
                                    .child(strong(
                                        "Clear tuple ×",
                                        10.8,
                                        FAINT,
                                    ))
                                }))
                                .child(body(
                                    "Shift+Click atoms for r_ij / θ_ijk / φ_ijkl",
                                    10.8,
                                    FAINT,
                                )),
                        ),
                )
                .child(
                    body(summary, 11.6, ON_NIGHT)
                        .font_family("monospace")
                        .tabular_nums()
                        .min_w(px(0.0)),
                ),
        )
    })
}

fn transport_scrubber_canvas(desk: Desk) -> CanvasView {
    let width_sig = signal(0.0_f32);
    let scrubbing = signal(false);
    let scrub_at = move |x: f32| {
        let w = width_sig.get_untracked().max(1.0);
        let frac = ((x - 7.0) / (w - 14.0).max(1.0)).clamp(0.0, 1.0);
        let max_s = desk.simulator_comparison.with_untracked(|c| c.max_steps());
        desk.sim_playing.set(false);
        desk.scrub_sim_step_f64(f64::from(frac) * (max_s as f64));
    };

    canvas(move || {
        let w = width_sig.get();
        let h = 22.0_f32;
        let mut p = Painter::new();
        if w < 24.0 {
            return p;
        }
        let step_f = desk.sim_step_f64.get();
        let (max_s, ivs) = desk.simulator_comparison.with(|c| {
            let steps: Vec<usize> = c
                .doc
                .active_run
                .interventions
                .iter()
                .map(|iv| iv.step)
                .collect();
            (c.max_steps(), steps)
        });
        let x0 = 7.0_f32;
        let x1 = (w - 7.0).max(x0 + 1.0);
        let span = x1 - x0;
        let frac = if max_s > 0 {
            ((step_f / (max_s as f64)) as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let cy = h * 0.5;
        let play_x = x0 + span * frac;

        // Track background + filled progress bar
        p = p
            .fill_color(NIGHT_KEY)
            .fill_rect(x0, cy - 2.5, span, 5.0)
            .fill_color(AQUA)
            .fill_rect(x0, cy - 2.5, (play_x - x0).max(0.0), 5.0);

        // Intervention diamond markers along timeline
        if max_s > 0 {
            for iv_step in ivs {
                let ix = x0 + span * ((iv_step as f32) / (max_s as f32)).clamp(0.0, 1.0);
                p = p
                    .fill_color(LIME)
                    .begin_path()
                    .move_to(ix, cy - 5.2)
                    .line_to(ix + 4.0, cy)
                    .line_to(ix, cy + 5.2)
                    .line_to(ix - 4.0, cy)
                    .close_path()
                    .fill();
            }
        }

        // Playhead thumb
        p.fill_color(LIME)
            .begin_path()
            .arc(play_x, cy, 5.6, 0.0, TAU)
            .fill()
            .stroke_color(NIGHT)
            .line_width(1.3)
            .begin_path()
            .arc(play_x, cy, 5.6, 0.0, TAU)
            .stroke()
    })
    .h(px(22.0))
    .flex_1()
    .min_w(px(110.0))
    .cursor(Cursor::Pointer)
    .role(AccessibilityRole::Adjustable)
    .label("4D fractional trajectory timeline scrubber")
    .on_layout(move |b: &Bounds<Points>| width_sig.set(b.size.width.0))
    .on_press_down(move |e: &PressEvent| {
        scrubbing.set(true);
        scrub_at(e.position.x.0);
    })
    .on_mouse_move(move |e: &MouseEvent| {
        if !scrubbing.get_untracked() {
            return;
        }
        if e.pressed_button.is_none() && e.pressure <= 0.0 {
            scrubbing.set(false);
            return;
        }
        scrub_at(e.position.x.0);
    })
    .on_press_up(move |_: &PressEvent| {
        scrubbing.set(false);
    })
}

fn transport_control_bar(desk: Desk) -> View {
    const SPEEDS: [(&str, f64); 4] = [("0.5×", 0.5), ("1×", 1.0), ("2×", 2.0), ("4×", 4.0)];

    row()
        .w_full()
        .min_w(px(0.0))
        .justify_between()
        .flex_wrap()
        .gap(px(8.0))
        .bg(NIGHT_RAISED)
        .border_1()
        .border_color(NIGHT_MULLION)
        .rounded(px(0.0))
        .px(px(10.0))
        .py(px(6.0))
        .child(
            row()
                .gap(px(4.0))
                .flex_wrap()
                .child(mini_pill(
                    "|<",
                    move || desk.selected_sim_step.get() == 0 && !desk.sim_playing.get(),
                    move || desk.jump_sim_step(0),
                ))
                .child(mini_pill(
                    "<",
                    move || false,
                    move || desk.step_sim_frame(-1),
                ))
                .child(
                    press("Play or pause 4D Hermite trajectory playback", move || {
                        desk.toggle_sim_play()
                    })
                    .bg(move || if desk.sim_playing.get() { LIME } else { TEAL })
                    .border_1()
                    .border_color(move || if desk.sim_playing.get() { LIME } else { AQUA })
                    .hover(move |s| {
                        s.bg(move || {
                            if desk.sim_playing.get() {
                                rgb(0xf0d68c)
                            } else {
                                COBALT_HOVER
                            }
                        })
                    })
                    .min_h(px(25.0))
                    .px(px(10.0))
                    .py(px(3.0))
                    .rounded(px(1.0))
                    .gap(px(5.0))
                    .child(dynamic(move || {
                        let playing = desk.sim_playing.get();
                        Some(glyph(
                            if playing { Glyph::Pause } else { Glyph::Play },
                            if playing { INK } else { ON_NIGHT },
                            12.5,
                        ))
                    }))
                    .child(
                        strong(
                            move || {
                                if desk.sim_playing.get() {
                                    "Pause"
                                } else {
                                    "Play"
                                }
                            },
                            11.8,
                            INK,
                        )
                        .text_color(move || {
                            if desk.sim_playing.get() {
                                INK
                            } else {
                                ON_NIGHT
                            }
                        }),
                    ),
                )
                .child(mini_pill(
                    ">",
                    move || false,
                    move || desk.step_sim_frame(1),
                ))
                .child(mini_pill(
                    ">|",
                    move || {
                        let max_s = desk.simulator_comparison.with(|c| c.max_steps());
                        desk.selected_sim_step.get() == max_s && !desk.sim_playing.get()
                    },
                    move || {
                        let max_s = desk.simulator_comparison.with_untracked(|c| c.max_steps());
                        desk.jump_sim_step(max_s);
                    },
                )),
        )
        .child(transport_scrubber_canvas(desk))
        .child(
            row()
                .gap(px(5.0))
                .flex_wrap()
                .child(
                    body(
                        move || {
                            let st = desk.sim_step_f64.get();
                            let max_s = desk.simulator_comparison.with(|c| c.max_steps());
                            format!("Step {st:.1} / {max_s}")
                        },
                        11.5,
                        LIME,
                    )
                    .tabular_nums(),
                )
                .children(SPEEDS.map(move |(lbl, spd)| {
                    mini_pill(
                        lbl,
                        move || (desk.sim_speed.get() - spd).abs() < 1e-4,
                        move || desk.sim_speed.set(spd),
                    )
                }))
                .child(mini_pill(
                    "Loop",
                    move || desk.sim_loop.get(),
                    move || desk.sim_loop.update(|v| *v = !*v),
                )),
        )
}

fn observatory_control_bar(desk: Desk, mol: MoleculeUiState) -> View {
    const SLICE_OFFSETS: [(&str, f64); 5] = [
        ("−0.4", -0.4),
        ("−0.2", -0.2),
        ("0.0", 0.0),
        ("+0.2", 0.2),
        ("+0.4", 0.4),
    ];
    const ISO_LEVELS: [(&str, f64); 3] = [("0.8", 0.8), ("1.2", 1.2), ("2.0", 2.0)];

    view()
        .w_full()
        .min_w(px(0.0))
        .gap(px(6.5))
        .bg(NIGHT_RAISED)
        .border_1()
        .border_color(NIGHT_MULLION)
        .rounded(px(0.0))
        .px(px(10.0))
        .py(px(7.5))
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(6.0))
                .child(
                    row()
                        .gap(px(4.0))
                        .flex_wrap()
                        .child(caption("COLORMAP:", FAINT))
                        .children(ColormapMode::ALL.map(move |cm| {
                            mini_pill(
                                cm.label(),
                                move || mol.colormap_mode.get() == cm,
                                move || mol.colormap_mode.set(cm),
                            )
                        })),
                )
                .child(
                    row()
                        .gap(px(4.5))
                        .flex_wrap()
                        .child(mini_pill(
                            "g(r) RDF",
                            move || mol.show_rdf.get(),
                            move || mol.show_rdf.update(|v| *v = !*v),
                        ))
                        .child(mini_pill(
                            "Sample Triad",
                            move || mol.measured_atoms.with(|m| m.len() >= 3),
                            move || {
                                if mol.measured_atoms.with_untracked(|m| m.len() >= 3) {
                                    mol.measured_atoms.set(Vec::new());
                                } else {
                                    populate_sample_metrology_tuple(desk, mol);
                                }
                            },
                        )),
                ),
        )
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(px(7.0))
                .child(
                    row()
                        .gap(px(4.0))
                        .flex_wrap()
                        .child(caption("CELL:", FAINT))
                        .children(SupercellMode::ALL.map(move |sc| {
                            mini_pill(
                                sc.label(),
                                move || mol.supercell_mode.get() == sc,
                                move || mol.supercell_mode.set(sc),
                            )
                        })),
                )
                .child(
                    row()
                        .gap(px(4.0))
                        .flex_wrap()
                        .child(caption("[hkl] SLICE:", FAINT))
                        .children(ClipHklMode::UI_PILLS.map(move |hk| {
                            mini_pill(
                                hk.label(),
                                move || mol.clip_hkl.get() == hk,
                                move || mol.clip_hkl.set(hk),
                            )
                        }))
                        .child(dynamic(move || {
                            (mol.clip_hkl.get() != ClipHklMode::Off).then(|| {
                                row()
                                    .gap(px(3.5))
                                    .flex_wrap()
                                    .children(SLICE_OFFSETS.map(move |(lbl, off)| {
                                        mini_pill(
                                            lbl,
                                            move || (mol.clip_offset.get() - off).abs() < 1e-3,
                                            move || mol.clip_offset.set(off),
                                        )
                                    }))
                                    .child(mini_pill(
                                        "Slab 3Å",
                                        move || mol.clip_slab.get() > 0.05,
                                        move || {
                                            let cur = mol.clip_slab.get_untracked();
                                            mol.clip_slab.set(if cur > 0.05 { 0.0 } else { 3.0 });
                                        },
                                    ))
                            })
                        })),
                )
                .child(
                    row()
                        .gap(px(4.0))
                        .flex_wrap()
                        .child(caption("BULK:", FAINT))
                        .children(BulkFilterMode::ALL.map(move |bf| {
                            mini_pill(
                                bf.label(),
                                move || mol.bulk_filter.get() == bf,
                                move || mol.bulk_filter.set(bf),
                            )
                        })),
                )
                .child(
                    row()
                        .gap(px(4.0))
                        .flex_wrap()
                        .child(caption("ISOSURFACE:", FAINT))
                        .children(IsosurfaceMode::ALL.map(move |iso| {
                            mini_pill(
                                iso.label(),
                                move || mol.isosurface_mode.get() == iso,
                                move || mol.isosurface_mode.set(iso),
                            )
                        }))
                        .child(dynamic(move || {
                            (mol.isosurface_mode.get() != IsosurfaceMode::Off).then(|| {
                                row()
                                    .gap(px(3.5))
                                    .children(ISO_LEVELS.map(move |(lbl, lvl)| {
                                        mini_pill(
                                            lbl,
                                            move || (mol.isosurface_level.get() - lvl).abs() < 1e-3,
                                            move || mol.isosurface_level.set(lvl),
                                        )
                                    }))
                            })
                        })),
                ),
        )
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
    .add_color_stop(percentage(0.0), rgb(0x111b27))
    .add_color_stop(percentage(0.62), NIGHT)
    .add_color_stop(percentage(1.0), rgb(0x060b10));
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
        .fill_color(rgba(0x0b131bcc))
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
        .stroke_color(if scale_100k { APRICOT } else { rgb(0x3b4d63) })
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
    p = p.stroke_color(rgb(0x3b4d63)).line_width(3.0).stroke();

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
// 1. Simulator Plugin 360px 4D Observatory Stage (Pure-Rust Painter Parity)
// ---------------------------------------------------------------------------

struct ObservatoryDerived<'a> {
    pcell: lupine_atomistic::PeriodicCell,
    ws: crate::molecule::WignerSeitzAnalysis,
    atom_colors: Vec<Rgba>,
    atom_alphas: Vec<f32>,
    scalar_vals: Vec<f32>,
    scalar_min: f32,
    scalar_max: f32,
    clip_plane: Option<([f32; 3], f32, f32)>,
    percolation_tracks: &'a [Vec<[f32; 3]>],
}

fn draw_vacancy_wire_cube(
    mut p: Painter,
    proj: StageProjector,
    center_pos: [f32; 3],
    half_edge_a: f32,
) -> Painter {
    let e = half_edge_a;
    let corners = [
        [center_pos[0] - e, center_pos[1] - e, center_pos[2] - e],
        [center_pos[0] + e, center_pos[1] - e, center_pos[2] - e],
        [center_pos[0] - e, center_pos[1] + e, center_pos[2] - e],
        [center_pos[0] - e, center_pos[1] - e, center_pos[2] + e],
        [center_pos[0] + e, center_pos[1] + e, center_pos[2] - e],
        [center_pos[0] + e, center_pos[1] - e, center_pos[2] + e],
        [center_pos[0] - e, center_pos[1] + e, center_pos[2] + e],
        [center_pos[0] + e, center_pos[1] + e, center_pos[2] + e],
    ];
    let pr = corners.map(|v| proj.project(v));
    let pc = proj.project(center_pos);

    p = p
        .fill_color(AQUA.alpha(0.16))
        .begin_path()
        .arc(
            pc.x,
            pc.y,
            (half_edge_a * pc.px_per_a * 0.95).clamp(3.0, 22.0),
            0.0,
            TAU,
        )
        .fill();

    for &(a, b) in &UNIT_CELL_EDGES {
        p = p
            .stroke_color(AQUA.alpha(0.92))
            .line_width(1.55)
            .begin_path()
            .move_to(pr[a].x, pr[a].y)
            .line_to(pr[b].x, pr[b].y)
            .stroke();
    }
    p
}

#[allow(clippy::too_many_arguments)]
fn draw_25d_contour_envelopes(
    mut p: Painter,
    proj: StageProjector,
    mode: IsosurfaceMode,
    iso_level: f32,
    positions: &[[f32; 3]],
    calm_gammas: &[f32],
    t4_dfs: &[[f32; 3]],
    percolation_tracks: &[Vec<[f32; 3]>],
    clip_plane: Option<([f32; 3], f32, f32)>,
) -> Painter {
    let passes_clip = |pt: [f32; 3]| -> bool {
        if let Some((n_hat, d_plane, slab)) = clip_plane {
            let sd = dot3(pt, n_hat) - d_plane;
            if sd > 0.25 || (slab > 0.0 && sd < -(slab + 0.25)) {
                return false;
            }
        }
        true
    };

    match mode {
        IsosurfaceMode::Off => p,
        IsosurfaceMode::IonPercolation => {
            for track in percolation_tracks {
                if track.len() < 2 {
                    continue;
                }
                for win in track.windows(2) {
                    if !passes_clip(win[0]) && !passes_clip(win[1]) {
                        continue;
                    }
                    if dist3(win[0], win[1]) > proj.scene_radius_a * 1.15 {
                        continue;
                    }
                    let pa = proj.project(win[0]);
                    let pb = proj.project(win[1]);
                    let tube_w = (0.72 * 0.5 * (pa.px_per_a + pb.px_per_a)).clamp(5.0, 22.0);
                    p = p
                        .stroke_color(AQUA.alpha(0.18))
                        .line_cap(LineCap::Round)
                        .line_width(tube_w)
                        .begin_path()
                        .move_to(pa.x, pa.y)
                        .line_to(pb.x, pb.y)
                        .stroke()
                        .stroke_color(LIME.alpha(0.45))
                        .line_width((tube_w * 0.34).max(1.8))
                        .begin_path()
                        .move_to(pa.x, pa.y)
                        .line_to(pb.x, pb.y)
                        .stroke();
                }
                for (ti, &pt) in track.iter().enumerate() {
                    if ti % 3 == 0 && passes_clip(pt) {
                        let pr = proj.project(pt);
                        let nr = (0.48 * pr.px_per_a).clamp(3.5, 14.0);
                        p = p
                            .fill_color(AQUA.alpha(0.22))
                            .begin_path()
                            .arc(pr.x, pr.y, nr, 0.0, TAU)
                            .fill()
                            .stroke_color(AQUA.alpha(0.62))
                            .line_width(1.0)
                            .begin_path()
                            .arc(pr.x, pr.y, nr, 0.0, TAU)
                            .stroke();
                    }
                }
            }
            p
        }
        IsosurfaceMode::CalmEnvelope | IsosurfaceMode::T4Cloud => {
            let mut pockets: Vec<(f32, [f32; 3], f32, Rgba)> = Vec::new();
            let thresh = (iso_level * 0.55).max(0.18);
            let mut peak_t4 = 0.0_f32;
            if mode == IsosurfaceMode::T4Cloud {
                for df in t4_dfs {
                    peak_t4 = peak_t4.max((df[0] * df[0] + df[1] * df[1] + df[2] * df[2]).sqrt());
                }
            }
            for (i, &pos) in positions.iter().enumerate() {
                if !passes_clip(pos) {
                    continue;
                }
                let (strength, col) = if mode == IsosurfaceMode::CalmEnvelope {
                    let g = calm_gammas.get(i).copied().unwrap_or(0.0);
                    if g < thresh {
                        continue;
                    }
                    let c = if f64::from(g) >= CALM_GAMMA_LOCK_THRESHOLD {
                        RUST
                    } else {
                        APRICOT
                    };
                    ((g / iso_level.max(0.3)).clamp(0.4, 2.2), c)
                } else {
                    let df = t4_dfs.get(i).copied().unwrap_or([0.0; 3]);
                    let mag = (df[0] * df[0] + df[1] * df[1] + df[2] * df[2]).sqrt();
                    let rel = if peak_t4 > 1e-6 { mag / peak_t4 } else { 0.0 };
                    if rel < (iso_level * 0.28).clamp(0.15, 0.85) {
                        continue;
                    }
                    (rel * 1.8, rgb(0xf57d15))
                };
                let pr = proj.project(pos);
                pockets.push((pr.depth, pos, strength, col));
                if pockets.len() >= 120 {
                    break;
                }
            }
            pockets.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, pos, strength, col) in pockets {
                let pr = proj.project(pos);
                let env_r = ((0.95 + 0.45 * strength) * pr.px_per_a).clamp(7.0, 44.0);
                let grad = CanvasGradient::radial(
                    point(px(pr.x), px(pr.y)),
                    px(env_r * 0.15),
                    point(px(pr.x), px(pr.y)),
                    px(env_r),
                )
                .add_color_stop(percentage(0.0), col.alpha(0.26))
                .add_color_stop(percentage(0.72), col.alpha(0.14))
                .add_color_stop(percentage(1.0), col.alpha(0.02));
                p = p
                    .fill_style(grad)
                    .begin_path()
                    .arc(pr.x, pr.y, env_r, 0.0, TAU)
                    .fill()
                    .stroke_color(col.alpha(0.42))
                    .line_width(1.1)
                    .begin_path()
                    .arc(pr.x, pr.y, env_r * 0.88, 0.0, TAU)
                    .stroke();
            }
            p
        }
    }
}

fn draw_projected_isosurface_mesh(
    mut p: Painter,
    proj: StageProjector,
    mode: IsosurfaceMode,
    mesh: &crate::molecule::IsosurfaceMesh,
    clip_plane: Option<([f32; 3], f32, f32)>,
) -> Painter {
    if mode == IsosurfaceMode::Off || mesh.triangles.is_empty() {
        return p;
    }
    let base_col = match mode {
        IsosurfaceMode::CalmEnvelope => APRICOT,
        IsosurfaceMode::T4Cloud => rgb(0xf57d15),
        IsosurfaceMode::IonPercolation => AQUA,
        IsosurfaceMode::Off => return p,
    };
    let mut facets: Vec<(f32, [ProjectedPoint; 3], f32)> =
        Vec::with_capacity(mesh.triangles.len().min(480));
    let stride = (mesh.triangles.len() / 480).max(1);
    for tri in mesh.triangles.iter().step_by(stride) {
        let (Some(&v0), Some(&v1), Some(&v2)) = (
            mesh.vertices.get(tri[0] as usize),
            mesh.vertices.get(tri[1] as usize),
            mesh.vertices.get(tri[2] as usize),
        ) else {
            continue;
        };
        let cx = (v0[0] + v1[0] + v2[0]) / 3.0;
        let cy = (v0[1] + v1[1] + v2[1]) / 3.0;
        let cz = (v0[2] + v1[2] + v2[2]) / 3.0;
        if let Some((n_hat, d_plane, slab)) = clip_plane {
            let sd = dot3([cx, cy, cz], n_hat) - d_plane;
            if sd > 0.10 || (slab > 0.0 && sd < -(slab + 0.10)) {
                continue;
            }
        }
        let nrm = mesh
            .normals
            .get(tri[0] as usize)
            .copied()
            .unwrap_or([0.0, 0.0, 1.0]);
        let cam_n = quat_rotate_vec3(proj.camera_quat, nrm);
        let fresnel = (1.0 - cam_n[2].abs()).clamp(0.15, 1.0);
        let p0 = proj.project(v0);
        let p1 = proj.project(v1);
        let p2 = proj.project(v2);
        let avg_depth = (p0.depth + p1.depth + p2.depth) / 3.0;
        facets.push((avg_depth, [p0, p1, p2], fresnel));
    }
    facets.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, [p0, p1, p2], fresnel) in facets {
        p = p
            .fill_color(base_col.alpha(0.05 + 0.11 * fresnel))
            .begin_path()
            .move_to(p0.x, p0.y)
            .line_to(p1.x, p1.y)
            .line_to(p2.x, p2.y)
            .close_path()
            .fill()
            .stroke_color(base_col.alpha(0.14 + 0.22 * fresnel))
            .line_width(0.65)
            .begin_path()
            .move_to(p0.x, p0.y)
            .line_to(p1.x, p1.y)
            .line_to(p2.x, p2.y)
            .close_path()
            .stroke();
    }
    p
}

#[allow(clippy::too_many_arguments)]
fn draw_observatory_pane(
    mut p: Painter,
    proj: StageProjector,
    atomic_numbers: &[u8],
    positions: &[[f32; 3]],
    cell: &[f32; 9],
    pbc_mask: u16,
    periodic_bonds: &[PeriodicBond],
    ghost_positions: Option<&[[f32; 3]]>,
    t4_vectors: Option<&[[f32; 3]]>,
    calm_gammas: Option<&[f32]>,
    trail_active: Option<&[[f32; 3]]>,
    trail_passive: Option<&[[f32; 3]]>,
    mic_contact: Option<ClosestMicContact>,
    selected_idx: Option<usize>,
    measured_atoms: &[usize],
    obs: &ObservatoryDerived<'_>,
    supercell_mode: SupercellMode,
    isosurface_mode: IsosurfaceMode,
    isosurface_level: f32,
    show_cell: bool,
    cell_color: Rgba,
    dragging: bool,
) -> Painter {
    let n = atomic_numbers.len().min(positions.len());
    if n == 0 {
        return p;
    }

    let exp = expand_periodic_supercell(supercell_mode, cell, pbc_mask, &positions[..n]);
    if show_cell {
        p = draw_unit_cell_wireframe(p, proj, &exp.cell, cell_color, false);
    }

    let sphere_clip_state = |pt: [f32; 3], r_a: f32| -> Option<Option<(f32, [f32; 3])>> {
        let Some((n_hat, d_plane, slab)) = obs.clip_plane else {
            return Some(None);
        };
        let sd = dot3(pt, n_hat) - d_plane;
        if sd > r_a || (slab > 0.0 && sd < -(slab + r_a)) {
            return None;
        }
        if sd.abs() <= r_a {
            let cap_r_a = (r_a * r_a - sd * sd).max(0.0).sqrt();
            let cap_center = [
                pt[0] - sd * n_hat[0],
                pt[1] - sd * n_hat[1],
                pt[2] - sd * n_hat[2],
            ];
            return Some(Some((cap_r_a, cap_center)));
        }
        if slab > 0.0 && (sd + slab).abs() <= r_a {
            let sd_back = sd + slab;
            let cap_r_a = (r_a * r_a - sd_back * sd_back).max(0.0).sqrt();
            let cap_center = [
                pt[0] - sd_back * n_hat[0],
                pt[1] - sd_back * n_hat[1],
                pt[2] - sd_back * n_hat[2],
            ];
            return Some(Some((cap_r_a, cap_center)));
        }
        Some(None)
    };

    let point_unclipped = |pt: [f32; 3]| -> bool {
        if let Some((n_hat, d_plane, slab)) = obs.clip_plane {
            let sd = dot3(pt, n_hat) - d_plane;
            sd <= 0.0 && (slab <= 0.0 || sd >= -slab)
        } else {
            true
        }
    };

    // 0. 2.5D Projected Contour Envelopes & Marching-Tetrahedra Mesh (CALM γ / |ΔF_T4| / Ion Percolation)
    p = draw_25d_contour_envelopes(
        p,
        proj,
        isosurface_mode,
        isosurface_level,
        &positions[..n],
        calm_gammas.unwrap_or(&[]),
        t4_vectors.unwrap_or(&[]),
        obs.percolation_tracks,
        obs.clip_plane,
    );
    if !dragging && isosurface_mode != IsosurfaceMode::Off && n <= 512 {
        let iso_mesh = extract_observatory_isosurface_mesh(
            isosurface_mode,
            isosurface_level,
            None,
            &obs.pcell,
            &atomic_numbers[..n],
            &positions[..n],
            calm_gammas.unwrap_or(&[]),
            t4_vectors.unwrap_or(&[]),
            [14, 14, 14],
        );
        p = draw_projected_isosurface_mesh(p, proj, isosurface_mode, &iso_mesh, obs.clip_plane);
    }

    let projected: Vec<ProjectedPoint> =
        positions[..n].iter().map(|&pt| proj.project(pt)).collect();

    // 1. Worldline trails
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
            if (ti % 2 == 0 || ti + 1 == a_trail.len()) && point_unclipped(pt) {
                let pr = proj.project(pt);
                p = p
                    .fill_color(AQUA)
                    .begin_path()
                    .arc(pr.x, pr.y, 2.2, 0.0, TAU)
                    .fill();
            }
        }
    }

    // 2. GhostDiff passive spheres & Supercell +Ghost boundary shell
    if let Some(ghosts) = ghost_positions {
        for i in 0..n.min(ghosts.len()) {
            let alpha_i = obs.atom_alphas[i];
            if alpha_i <= 0.02 || !point_unclipped(ghosts[i]) {
                continue;
            }
            let d = dist3(ghosts[i], positions[i]);
            if d < 0.012 {
                continue;
            }
            let gp = proj.project(ghosts[i]);
            let ap = projected[i];
            let gr =
                (element_info(atomic_numbers[i]).display_radius_a * gp.px_per_a).clamp(2.4, 26.0);
            p = p
                .stroke_color(APRICOT.alpha(0.66 * alpha_i))
                .line_width(1.3)
                .begin_path()
                .move_to(gp.x, gp.y)
                .line_to(ap.x, ap.y)
                .stroke()
                .fill_color(APRICOT.alpha(0.24 * alpha_i))
                .begin_path()
                .arc(gp.x, gp.y, gr, 0.0, TAU)
                .fill()
                .stroke_color(APRICOT.alpha(0.70 * alpha_i))
                .line_width(1.0)
                .begin_path()
                .arc(gp.x, gp.y, gr, 0.0, TAU)
                .stroke();
        }
    }

    for &(base_idx, g_pos) in &exp.ghost_images {
        let a_alpha = obs.atom_alphas[base_idx];
        if a_alpha <= 0.02 || !point_unclipped(g_pos) {
            continue;
        }
        let gp = proj.project(g_pos);
        let gr = (element_info(atomic_numbers[base_idx]).display_radius_a * gp.px_per_a)
            .clamp(2.2, 22.0);
        let col = obs.atom_colors[base_idx];
        p = p
            .fill_color(col.alpha(0.18 * a_alpha))
            .begin_path()
            .arc(gp.x, gp.y, gr, 0.0, TAU)
            .fill()
            .stroke_color(AQUA.alpha(0.34 * a_alpha))
            .line_width(0.9)
            .begin_path()
            .arc(gp.x, gp.y, gr, 0.0, TAU)
            .stroke();
    }

    // 3. Back-to-front covalent bonds (including triclinic MIC PBC half-stubs!)
    if !periodic_bonds.is_empty() {
        let mut sorted_bonds: Vec<(f32, PeriodicBond)> = periodic_bonds
            .iter()
            .copied()
            .filter(|b| b.i < n && b.j < n)
            .filter(|b| obs.atom_alphas[b.i] > 0.02 && obs.atom_alphas[b.j] > 0.02)
            .map(|b| (0.5 * (projected[b.i].depth + projected[b.j].depth), b))
            .collect();
        sorted_bonds.sort_by(|a, b| a.0.total_cmp(&b.0));

        for (mid_z, b) in sorted_bonds {
            let alpha_b = obs.atom_alphas[b.i].min(obs.atom_alphas[b.j]) * 0.76;
            if alpha_b <= 0.09 {
                continue;
            }
            let fog = (0.34 - 0.34 * (mid_z / proj.scene_radius_a)).clamp(0.0, 0.56);
            let ca = shade_color(obs.atom_colors[b.i], 0.82, fog).alpha(alpha_b);
            let cb = shade_color(obs.atom_colors[b.j], 0.82, fog).alpha(alpha_b);

            if !b.crosses_pbc {
                if !point_unclipped(positions[b.i]) || !point_unclipped(positions[b.j]) {
                    continue;
                }
                let pa = projected[b.i];
                let pb = projected[b.j];
                let mx = 0.5 * (pa.x + pb.x);
                let my = 0.5 * (pa.y + pb.y);
                let w_bond = (0.14 * 0.5 * (pa.px_per_a + pb.px_per_a)).clamp(1.1, 4.2);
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
            } else {
                // Periodic boundary-crossing MIC half-bond stubs
                let pi = positions[b.i];
                let pj = positions[b.j];
                if point_unclipped(pi) {
                    let stub_i = [
                        pi[0] + 0.5 * b.mic_vec[0],
                        pi[1] + 0.5 * b.mic_vec[1],
                        pi[2] + 0.5 * b.mic_vec[2],
                    ];
                    let pa = projected[b.i];
                    let ps = proj.project(stub_i);
                    p = p
                        .stroke_color(ca.alpha(alpha_b * 0.82))
                        .line_width((0.12 * pa.px_per_a).clamp(1.0, 3.4))
                        .begin_path()
                        .move_to(pa.x, pa.y)
                        .line_to(ps.x, ps.y)
                        .stroke();
                }
                if point_unclipped(pj) {
                    let stub_j = [
                        pj[0] - 0.5 * b.mic_vec[0],
                        pj[1] - 0.5 * b.mic_vec[1],
                        pj[2] - 0.5 * b.mic_vec[2],
                    ];
                    let pb = projected[b.j];
                    let ps = proj.project(stub_j);
                    p = p
                        .stroke_color(cb.alpha(alpha_b * 0.82))
                        .line_width((0.12 * pb.px_per_a).clamp(1.0, 3.4))
                        .begin_path()
                        .move_to(pb.x, pb.y)
                        .line_to(ps.x, ps.y)
                        .stroke();
                }
            }
        }
    }

    // 4. Wigner–Seitz empty-site AQUA wireframe vacancy cubes
    for VacancySite { position, .. } in &obs.ws.vacancies {
        if point_unclipped(*position) {
            p = draw_vacancy_wire_cube(p, proj, *position, 0.52);
        }
    }

    // 5. Build renderable atom instances (primary + optional 2x2x2 supercell replicas)
    struct AtomDrawItem {
        base_idx: usize,
        pos: [f32; 3],
        pr: ProjectedPoint,
        cap: Option<(f32, [f32; 3])>,
    }
    let total_cap = n + exp.replicated_atoms.len();
    let mut draw_items = Vec::with_capacity(total_cap);
    for (idx, &pos) in positions[..n].iter().enumerate() {
        if obs.atom_alphas[idx] <= 0.01 {
            continue;
        }
        let r_a = element_info(atomic_numbers[idx]).display_radius_a;
        let Some(cap) = sphere_clip_state(pos, r_a) else {
            continue;
        };
        draw_items.push(AtomDrawItem {
            base_idx: idx,
            pos,
            pr: projected[idx],
            cap,
        });
    }
    for &(base_idx, rep_pos) in &exp.replicated_atoms {
        if obs.atom_alphas[base_idx] <= 0.01 {
            continue;
        }
        let r_a = element_info(atomic_numbers[base_idx]).display_radius_a;
        let Some(cap) = sphere_clip_state(rep_pos, r_a) else {
            continue;
        };
        draw_items.push(AtomDrawItem {
            base_idx,
            pos: rep_pos,
            pr: proj.project(rep_pos),
            cap,
        });
    }
    draw_items.sort_by(|a, b| a.pr.depth.total_cmp(&b.pr.depth));

    let use_fast_discs = draw_items.len() > 420 && (dragging || cfg!(target_os = "windows"));
    let clip_cam_n = obs
        .clip_plane
        .map(|(nh, _, _)| quat_rotate_vec3(proj.camera_quat, [-nh[0], -nh[1], -nh[2]]));

    for item in &draw_items {
        let idx = item.base_idx;
        let pr = item.pr;
        let info = element_info(atomic_numbers[idx]);
        let base_col = obs.atom_colors[idx];
        let alpha_i = obs.atom_alphas[idx];
        let fog = (0.34 - 0.34 * (pr.depth / proj.scene_radius_a)).clamp(0.0, 0.60);
        let r = (info.display_radius_a * pr.px_per_a).clamp(2.4, 32.0);

        // X-Ray Bulk (0.10 alpha translucent glass disc)
        if alpha_i < 0.5 {
            let xray_col = shade_color(base_col, 0.92, fog).alpha(alpha_i);
            p = p
                .fill_color(xray_col)
                .begin_path()
                .arc(pr.x, pr.y, r, 0.0, TAU)
                .fill()
                .stroke_color(ON_NIGHT.alpha(alpha_i * 0.85))
                .line_width(0.75)
                .begin_path()
                .arc(pr.x, pr.y, r, 0.0, TAU)
                .stroke();
            continue;
        }

        // Split-interstitial / crowdion highlight ring
        if obs.ws.roles.get(idx) == Some(&DefectRole::Interstitial) {
            p = p
                .stroke_color(rgb(0xff5436).alpha(0.88))
                .line_width(1.9)
                .begin_path()
                .arc(pr.x, pr.y, r + 3.2, 0.0, TAU)
                .stroke();
        }

        // CALM γ halo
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

        if use_fast_discs || draw_items.len() > 420 {
            let mid = shade_color(base_col, 0.96, fog);
            p = p
                .fill_color(mid)
                .begin_path()
                .arc(pr.x, pr.y, r, 0.0, TAU)
                .fill();
            if !use_fast_discs {
                let spec = shade_color(base_col, 1.48, fog * 0.5);
                p = p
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
        } else {
            let spec = shade_color(base_col, 1.55, fog * 0.45);
            let mid = shade_color(base_col, 1.0, fog);
            let rim = shade_color(base_col, 0.42, (fog + 0.16).min(0.72));
            let grad = CanvasGradient::radial(
                point(px(pr.x - r * 0.33), px(pr.y - r * 0.35)),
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
        }

        // Flat-shaded [hkl] crystallographic cross-section cap disc + mineral section ring
        if let Some((cap_r_a, cap_c3)) = item.cap
            && cap_r_a > 0.03
        {
            let pc = proj.project(cap_c3);
            let cap_px = (cap_r_a * pc.px_per_a).clamp(1.6, r);
            let n_cam = clip_cam_n.unwrap_or([0.0, 0.0, 1.0]);
            let cap_light = (0.55 + 0.55 * n_cam[2].max(-0.3) - 0.22 * n_cam[0] + 0.28 * n_cam[1])
                .clamp(0.48, 1.28);
            let cap_fill = shade_color(base_col, cap_light, fog * 0.5);
            let ring_col = shade_color(base_col, (cap_light + 0.38).min(1.6), fog * 0.3);
            p = p
                .fill_color(cap_fill)
                .begin_path()
                .arc(pc.x, pc.y, cap_px, 0.0, TAU)
                .fill()
                .stroke_color(ring_col)
                .line_width(1.2)
                .begin_path()
                .arc(pc.x, pc.y, cap_px, 0.0, TAU)
                .stroke();
            if cap_px > 4.2 {
                p = p
                    .stroke_color(ON_NIGHT.alpha(0.32))
                    .line_width(0.8)
                    .begin_path()
                    .arc(pc.x, pc.y, cap_px * 0.56, 0.0, TAU)
                    .stroke();
            }
        }
        let _ = item.pos;
    }

    // 6. 3D T4 Force-Error Vectors
    if let Some(dfs) = t4_vectors {
        let mut peak_norm = 0.0_f32;
        for df in dfs.iter().take(n) {
            peak_norm = peak_norm.max((df[0] * df[0] + df[1] * df[1] + df[2] * df[2]).sqrt());
        }
        if peak_norm > 1e-6 {
            let scale_a = (1.65 / peak_norm).clamp(0.25, 85.0);
            let stride = (n / 180).max(1);
            for idx in (0..n.min(dfs.len())).step_by(stride) {
                if obs.atom_alphas[idx] < 0.35 || !point_unclipped(positions[idx]) {
                    continue;
                }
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

    // 7. Pulsing RUST r_min close-contact chord (triclinic MIC!)
    if let Some(cc) = mic_contact
        && cc.dist_a < CLOSE_CONTACT_CHORD_THRESHOLD_A
        && cc.i < n
        && cc.j < n
    {
        let pa = projected[cc.i];
        let pb = if cc.crosses_pbc {
            proj.project([
                positions[cc.i][0] + cc.mic_vec[0],
                positions[cc.i][1] + cc.mic_vec[1],
                positions[cc.i][2] + cc.mic_vec[2],
            ])
        } else {
            projected[cc.j]
        };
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
        let tag = format!(
            "r_min {:.2} Å{}",
            cc.dist_a,
            if cc.crosses_pbc { " (MIC)" } else { "" }
        );
        let tw = if cc.crosses_pbc { 98.0 } else { 72.0 };
        p = p
            .fill_color(rgba(0x421608e8))
            .fill_rect(mx - tw * 0.5, my - 9.0, tw, 18.0)
            .font("600 10.5px system-ui")
            .fill_color(APRICOT)
            .text_align(TextAlign::Center)
            .text_baseline(TextBaseline::Middle)
            .fill_text(&tag, mx, my);
    }

    // 8. 2/3/4-Atom Triclinic MIC Metrology Overlay (chords, shaded angle sector, torsion plane)
    let valid_m: Vec<usize> = measured_atoms
        .iter()
        .copied()
        .filter(|&i| i < n)
        .take(4)
        .collect();
    if valid_m.len() >= 2 {
        // Anchor virtual unwrapped chain from valid_m[0] via MIC vectors so PBC-crossing tuples draw cleanly!
        let mut chain3 = Vec::with_capacity(valid_m.len());
        chain3.push(positions[valid_m[0]]);
        for k in 1..valid_m.len() {
            let prev = chain3[k - 1];
            let d = obs
                .pcell
                .mic_delta(positions[valid_m[k - 1]], positions[valid_m[k]]);
            chain3.push([
                prev[0] + d[0] as f32,
                prev[1] + d[1] as f32,
                prev[2] + d[2] as f32,
            ]);
        }
        let chain2: Vec<ProjectedPoint> = chain3.iter().map(|&pt| proj.project(pt)).collect();

        // 4-atom dihedral torsion half-planes
        if chain2.len() == 4 {
            p = p
                .fill_color(AQUA.alpha(0.16))
                .begin_path()
                .move_to(chain2[0].x, chain2[0].y)
                .line_to(chain2[1].x, chain2[1].y)
                .line_to(chain2[2].x, chain2[2].y)
                .close_path()
                .fill()
                .fill_color(LIME.alpha(0.18))
                .begin_path()
                .move_to(chain2[1].x, chain2[1].y)
                .line_to(chain2[2].x, chain2[2].y)
                .line_to(chain2[3].x, chain2[3].y)
                .close_path()
                .fill();
        }

        // 3-atom shaded bond-angle arc at vertex chain2[1]
        if chain2.len() >= 3 {
            let vtx = chain3[1];
            let arm_a = [
                chain3[0][0] - vtx[0],
                chain3[0][1] - vtx[1],
                chain3[0][2] - vtx[2],
            ];
            let arm_c = [
                chain3[2][0] - vtx[0],
                chain3[2][1] - vtx[1],
                chain3[2][2] - vtx[2],
            ];
            let la = (arm_a[0].powi(2) + arm_a[1].powi(2) + arm_a[2].powi(2))
                .sqrt()
                .max(1e-4);
            let lc = (arm_c[0].powi(2) + arm_c[1].powi(2) + arm_c[2].powi(2))
                .sqrt()
                .max(1e-4);
            let r_arc = 0.38 * la.min(lc);
            p = p
                .fill_color(LIME.alpha(0.22))
                .begin_path()
                .move_to(chain2[1].x, chain2[1].y);
            for s in 0..=12 {
                let f = s as f32 / 12.0;
                let dir = [
                    (1.0 - f) * (arm_a[0] / la) + f * (arm_c[0] / lc),
                    (1.0 - f) * (arm_a[1] / la) + f * (arm_c[1] / lc),
                    (1.0 - f) * (arm_a[2] / la) + f * (arm_c[2] / lc),
                ];
                let dl = (dir[0].powi(2) + dir[1].powi(2) + dir[2].powi(2))
                    .sqrt()
                    .max(1e-4);
                let ap = proj.project([
                    vtx[0] + r_arc * dir[0] / dl,
                    vtx[1] + r_arc * dir[1] / dl,
                    vtx[2] + r_arc * dir[2] / dl,
                ]);
                p = p.line_to(ap.x, ap.y);
            }
            p = p.close_path().fill();
        }

        // Chords + numbered badges
        for win in chain2.windows(2) {
            p = p
                .stroke_color(LIME)
                .line_width(2.2)
                .begin_path()
                .move_to(win[0].x, win[0].y)
                .line_to(win[1].x, win[1].y)
                .stroke();
        }
        for (mi, pt2) in chain2.iter().enumerate() {
            let lbl = format!("{}", mi + 1);
            p = p
                .fill_color(LIME)
                .begin_path()
                .arc(pt2.x, pt2.y - 11.0, 7.5, 0.0, TAU)
                .fill()
                .font("700 9.5px system-ui")
                .fill_color(INK)
                .text_align(TextAlign::Center)
                .text_baseline(TextBaseline::Middle)
                .fill_text(&lbl, pt2.x, pt2.y - 11.0);
        }

        // Inline callout label on canvas
        let label_txt = if valid_m.len() == 2 {
            measure_pair_mic(&obs.pcell, positions, valid_m[0], valid_m[1])
                .map(|m| format!("r = {:.3} Å", m.distance_a))
        } else if valid_m.len() == 3 {
            measure_angle_mic(&obs.pcell, positions, valid_m[0], valid_m[1], valid_m[2])
                .map(|m| format!("θ = {:.1}°", m.angle_deg))
        } else {
            measure_dihedral_mic(
                &obs.pcell, positions, valid_m[0], valid_m[1], valid_m[2], valid_m[3],
            )
            .map(|m| fmt_minus(format!("φ = {:+.1}°", m.dihedral_deg)))
        };
        if let Some(txt) = label_txt {
            let mid = chain2[chain2.len() / 2];
            p = p
                .fill_color(rgba(0x082a2ee8))
                .fill_rect(mid.x - 42.0, mid.y + 8.0, 84.0, 18.0)
                .stroke_color(LIME.alpha(0.8))
                .line_width(1.0)
                .begin_path()
                .move_to(mid.x - 42.0, mid.y + 8.0)
                .line_to(mid.x + 42.0, mid.y + 8.0)
                .line_to(mid.x + 42.0, mid.y + 26.0)
                .line_to(mid.x - 42.0, mid.y + 26.0)
                .close_path()
                .stroke()
                .font("600 10.2px system-ui")
                .fill_color(LIME)
                .text_align(TextAlign::Center)
                .text_baseline(TextBaseline::Middle)
                .fill_text(&txt, mid.x, mid.y + 17.0);
        }
    }

    // 9. Selected Atom Reticle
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

fn draw_colorbar_hud(
    mut p: Painter,
    w: f32,
    mode: ColormapMode,
    values: &[f32],
    min_val: f32,
    max_val: f32,
    vacancy_count: usize,
) -> Painter {
    if mode == ColormapMode::Species || w < 240.0 {
        return p;
    }
    let card_w = 188.0_f32;
    let card_h = 62.0_f32;
    let bx = w - card_w - 11.0;
    let by = 10.0_f32;

    p = p
        .fill_color(rgba(0x072327eb))
        .fill_rect(bx, by, card_w, card_h)
        .stroke_color(rgb(0x3b4d63))
        .line_width(1.1)
        .begin_path()
        .move_to(bx, by)
        .line_to(bx + card_w, by)
        .line_to(bx + card_w, by + card_h)
        .line_to(bx, by + card_h)
        .close_path()
        .stroke();

    let unit = mode.unit();
    let title = if unit.is_empty() {
        mode.label().to_uppercase()
    } else {
        format!("{} ({unit})", mode.label().to_uppercase())
    };
    p = p
        .font("600 9.8px system-ui")
        .fill_color(AQUA)
        .text_align(TextAlign::Left)
        .text_baseline(TextBaseline::Middle)
        .fill_text(&title, bx + 9.0, by + 11.0);

    match mode {
        ColormapMode::CrystalPhase => {
            let sw_w = (card_w - 18.0) / 6.0;
            for (k, ph) in CRYSTAL_PHASES_ALL.into_iter().enumerate() {
                let sx = bx + 9.0 + (k as f32) * sw_w;
                p = p
                    .fill_color(crystal_phase_color(ph))
                    .fill_rect(sx, by + 23.0, sw_w - 2.0, 12.0)
                    .font("600 8.5px system-ui")
                    .fill_color(ON_NIGHT)
                    .text_align(TextAlign::Center)
                    .fill_text(
                        &ph.label()[..ph.label().len().min(3)],
                        sx + (sw_w - 2.0) * 0.5,
                        by + 46.0,
                    );
            }
        }
        ColormapMode::WignerSeitz => {
            let items: [(&str, Rgba); 4] = [
                ("Bulk", defect_role_color(DefectRole::BulkLattice)),
                ("Shell", defect_role_color(DefectRole::DisplacedShell)),
                ("Int", defect_role_color(DefectRole::Interstitial)),
                (if vacancy_count > 0 { "Vac✓" } else { "Vac" }, AQUA),
            ];
            let sw_w = (card_w - 18.0) / 4.0;
            for (k, (lbl, col)) in items.into_iter().enumerate() {
                let sx = bx + 9.0 + (k as f32) * sw_w;
                p = p
                    .fill_color(col)
                    .fill_rect(sx, by + 23.0, sw_w - 3.0, 12.0)
                    .font("600 8.8px system-ui")
                    .fill_color(ON_NIGHT)
                    .text_align(TextAlign::Center)
                    .fill_text(lbl, sx + (sw_w - 3.0) * 0.5, by + 46.0);
            }
        }
        _ => {
            let bar_x = bx + 9.0;
            let bar_w = card_w - 18.0;
            let hist = compute_histogram_16(values, min_val, max_val);
            let bw = bar_w / 16.0;
            for (k, &h_norm) in hist.iter().enumerate() {
                let t = (k as f32 + 0.5) / 16.0;
                let v = min_val + t * (max_val - min_val);
                let col = map_observatory_colormap(mode, v, min_val, max_val, AQUA);
                let bh = (h_norm * 13.0).max(1.0);
                p = p.fill_color(col.alpha(0.72)).fill_rect(
                    bar_x + (k as f32) * bw,
                    by + 33.0 - bh,
                    bw - 0.8,
                    bh,
                );
            }
            let segs = 24_usize;
            let sw = bar_w / (segs as f32);
            for k in 0..segs {
                let t = (k as f32 + 0.5) / (segs as f32);
                let v = min_val + t * (max_val - min_val);
                let col = map_observatory_colormap(mode, v, min_val, max_val, AQUA);
                p = p
                    .fill_color(col)
                    .fill_rect(bar_x + (k as f32) * sw, by + 35.0, sw + 0.6, 8.5);
            }
            if mode == ColormapMode::CalmGamma && max_val > 2.5 {
                let tx = bar_x + bar_w * ((2.5 - min_val) / (max_val - min_val)).clamp(0.0, 1.0);
                p = p
                    .stroke_color(LIME)
                    .line_width(1.4)
                    .begin_path()
                    .move_to(tx, by + 20.0)
                    .line_to(tx, by + 45.0)
                    .stroke();
            }
            p = p
                .font("500 9.0px system-ui")
                .fill_color(FAINT)
                .text_align(TextAlign::Left)
                .fill_text(&format!("{min_val:.2}"), bar_x, by + 53.0)
                .text_align(TextAlign::Right)
                .fill_text(&format!("{max_val:.2}"), bar_x + bar_w, by + 53.0);
        }
    }
    p
}

fn draw_rdf_inset_hud(
    mut p: Painter,
    w: f32,
    h: f32,
    pcell: &lupine_atomistic::PeriodicCell,
    atomic_numbers: &[u8],
    positions: &[[f32; 3]],
    r_min_opt: Option<f32>,
) -> Painter {
    if w < 250.0 || h < 150.0 || positions.len() < 2 {
        return p;
    }
    let rdf = compute_rdf_curve(pcell, atomic_numbers, positions, 5.8, 44);
    let box_w = 196.0_f32;
    let box_h = 84.0_f32;
    let bx = 54.0_f32;
    let by = h - box_h - 10.0;

    p = p
        .fill_color(rgba(0x072327eb))
        .fill_rect(bx, by, box_w, box_h)
        .stroke_color(AQUA.alpha(0.62))
        .line_width(1.1)
        .begin_path()
        .move_to(bx, by)
        .line_to(bx + box_w, by)
        .line_to(bx + box_w, by + box_h)
        .line_to(bx, by + box_h)
        .close_path()
        .stroke();

    let x0 = bx + 10.0;
    let x1 = bx + box_w - 10.0;
    let y_base = by + box_h - 17.0;
    let plot_h = 44.0_f32;
    let r_max = 5.8_f32;
    let peak_g = rdf_first_peak_g(&rdf).max(1.5) as f32;

    // Species-aware ZBL nuclear-overlap floor marker
    let zbl_a = (rdf.zbl_floor_a as f32).clamp(0.40, 2.20);
    let xzbl = x0 + (x1 - x0) * (zbl_a / r_max);
    p = p
        .stroke_color(RUST.alpha(0.85))
        .line_width(1.2)
        .begin_path()
        .move_to(xzbl, y_base - plot_h)
        .line_to(xzbl, y_base)
        .stroke();

    // r_min marker
    if let Some(rm) = r_min_opt {
        let xrm = x0 + (x1 - x0) * (rm / r_max).clamp(0.0, 1.0);
        p = p
            .stroke_color(APRICOT.alpha(0.85))
            .line_width(1.2)
            .begin_path()
            .move_to(xrm, y_base - plot_h)
            .line_to(xrm, y_base)
            .stroke();
    }

    // g(r) = 1 ideal gas baseline
    let y_one = y_base - plot_h * (1.0 / peak_g).clamp(0.0, 1.0);
    p = p
        .stroke_color(rgb(0x36475c))
        .line_width(0.9)
        .begin_path()
        .move_to(x0, y_one)
        .line_to(x1, y_one)
        .stroke();

    // g(r) curve
    p = p.begin_path();
    for (k, (&rc, &gv)) in rdf.r_centers_a.iter().zip(rdf.g_total.iter()).enumerate() {
        let x = x0 + (x1 - x0) * ((rc as f32) / r_max).clamp(0.0, 1.0);
        let y = y_base - plot_h * ((gv as f32) / peak_g).clamp(0.0, 1.0);
        if k == 0 {
            p = p.move_to(x, y);
        } else {
            p = p.line_to(x, y);
        }
    }
    p = p.stroke_color(AQUA).line_width(1.8).stroke();

    let hdr = format!("LIVE g(r) RDF · r₁ = {:.2} Å", rdf.first_peak_r_a);
    let zbl_lbl = format!("{zbl_a:.2}Å ZBL");
    p.font("600 9.6px system-ui")
        .fill_color(LIME)
        .text_align(TextAlign::Left)
        .text_baseline(TextBaseline::Middle)
        .fill_text(&hdr, bx + 9.0, by + 11.0)
        .font("500 8.8px system-ui")
        .fill_color(FAINT)
        .fill_text(&zbl_lbl, xzbl + 2.0, by + box_h - 8.0)
        .text_align(TextAlign::Right)
        .fill_text("5.8 Å", x1, by + box_h - 8.0)
}

#[allow(clippy::too_many_arguments)]
fn build_observatory_derived<'a>(
    snap: &DualArmSnapshot,
    positions: &[[f32; 3]],
    cell: &[f32; 9],
    t4_dfs: &[[f32; 3]],
    proj: StageProjector,
    mol: MoleculeUiState,
    percolation_tracks: &'a [Vec<[f32; 3]>],
) -> ObservatoryDerived<'a> {
    let n = snap.atomic_numbers.len().min(positions.len());
    let pcell = build_periodic_cell(Some(cell), snap.pbc_mask, &positions[..n]);
    let ref_pcell = build_periodic_cell(Some(&snap.ref_cell0), snap.pbc_mask, &snap.ref_pos0);

    let cm = mol.colormap_mode.get();
    let bf = mol.bulk_filter.get();
    let need_ws = cm == ColormapMode::WignerSeitz
        || bf != BulkFilterMode::All
        || snap.max_displacement_a > 0.25;
    let ws = if need_ws {
        analyze_wigner_seitz(
            &ref_pcell,
            &snap.atomic_numbers,
            &snap.ref_pos0,
            &pcell,
            &positions[..n],
        )
    } else {
        crate::molecule::WignerSeitzAnalysis {
            roles: vec![DefectRole::BulkLattice; n],
            nearest_site: (0..n).collect(),
            site_occupancy: vec![1; n],
            vacancies: Vec::new(),
            interstitial_atoms: Vec::new(),
        }
    };

    let phases = if cm == ColormapMode::CrystalPhase {
        classify_crystal_phases(&pcell, &positions[..n])
    } else {
        Vec::new()
    };

    let mut scalar_vals = Vec::with_capacity(n);
    for i in 0..n {
        let v = match cm {
            ColormapMode::Species => f32::from(snap.atomic_numbers[i]),
            ColormapMode::CalmGamma => snap.calm_gamma.get(i).copied().unwrap_or(0.0),
            ColormapMode::T4Force => {
                let df = t4_dfs.get(i).copied().unwrap_or([0.0; 3]);
                (df[0] * df[0] + df[1] * df[1] + df[2] * df[2]).sqrt() * 1000.0
            }
            ColormapMode::Displacement => snap.atom_displacements_a.get(i).copied().unwrap_or(0.0),
            ColormapMode::ForceMag => snap.force_mag_ev_a.get(i).copied().unwrap_or(0.0),
            ColormapMode::Coordination => {
                f32::from(snap.coordination_counts.get(i).copied().unwrap_or(0))
            }
            ColormapMode::CrystalPhase => phases.get(i).map_or(5.0, |&ph| ph as i32 as f32),
            ColormapMode::WignerSeitz => ws.roles.get(i).map_or(0.0, |&r| r as i32 as f32),
        };
        scalar_vals.push(v);
    }

    let (scalar_min, scalar_max) = match cm {
        ColormapMode::CalmGamma => (0.0, snap.peak_calm_gamma.max(2.6)),
        ColormapMode::Coordination => (0.0, 14.0),
        ColormapMode::CrystalPhase => (0.0, 5.0),
        ColormapMode::WignerSeitz => (0.0, 3.0),
        _ => {
            let hi = scalar_vals
                .iter()
                .copied()
                .fold(0.0_f32, f32::max)
                .max(0.05);
            (0.0, hi)
        }
    };

    let mut atom_colors = Vec::with_capacity(n);
    let mut atom_alphas = Vec::with_capacity(n);
    for (i, &sv) in scalar_vals.iter().enumerate().take(n) {
        let cpk = element_info(snap.atomic_numbers[i]).cpk_color;
        atom_colors.push(map_observatory_colormap(
            cm, sv, scalar_min, scalar_max, cpk,
        ));
        let is_defect = ws.roles.get(i).copied().unwrap_or(DefectRole::BulkLattice)
            != DefectRole::BulkLattice
            || snap.calm_gamma.get(i).copied().unwrap_or(0.0) >= 1.15
            || snap.atom_displacements_a.get(i).copied().unwrap_or(0.0) >= 0.25;
        let alpha = match bf {
            BulkFilterMode::All => 1.0,
            BulkFilterMode::XrayBulk => {
                if is_defect {
                    1.0
                } else {
                    0.10
                }
            }
            BulkFilterMode::DefectPocketOnly => {
                if is_defect {
                    1.0
                } else {
                    0.0
                }
            }
        };
        atom_alphas.push(alpha);
    }

    let clip_hkl = mol.clip_hkl.get();
    let clip_plane = clip_hkl.world_normal(Some(cell)).map(|n_hat| {
        let off = mol.clip_offset.get().clamp(-1.0, 1.0) as f32;
        let d_plane = dot3(proj.center, n_hat) + off * proj.scene_radius_a * 0.92;
        let slab = mol.clip_slab.get().max(0.0) as f32;
        (n_hat, d_plane, slab)
    });

    ObservatoryDerived {
        pcell,
        ws,
        atom_colors,
        atom_alphas,
        scalar_vals,
        scalar_min,
        scalar_max,
        clip_plane,
        percolation_tracks,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_simulator_snapshot_canvas(
    w: f32,
    h: f32,
    comp: &SimulatorComparison,
    archive: &LptrajArchive,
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
    let supercell_mode = mol.supercell_mode.get();
    let isosurface_mode = mol.isosurface_mode.get();
    let isosurface_level = mol.isosurface_level.get() as f32;
    let colormap_mode = mol.colormap_mode.get();
    let show_rdf = mol.show_rdf.get();
    let measured = mol.measured_atoms.get();

    let percolation_tracks = if isosurface_mode == IsosurfaceMode::IonPercolation {
        sample_ion_percolation_waypoints(archive)
    } else {
        Vec::new()
    };

    let active_exp =
        expand_periodic_supercell(supercell_mode, &snap.cell, snap.pbc_mask, &snap.active_pos);
    let cell_for_bounds = show_cell
        .then_some(&active_exp.cell)
        .or(Some(&active_exp.cell));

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
                cell_for_bounds,
                quat,
                zoom,
            );
            let proj_right = StageProjector {
                left: half_w,
                ..proj_left
            };

            let obs_left = build_observatory_derived(
                snap,
                &snap.passive_pos,
                &snap.passive_cell,
                &snap.passive_t4_df,
                proj_left,
                mol,
                &percolation_tracks,
            );
            let obs_right = build_observatory_derived(
                snap,
                &snap.active_pos,
                &snap.cell,
                &snap.active_t4_df,
                proj_right,
                mol,
                &percolation_tracks,
            );

            // Left Pane: BASELINE (PASSIVE)
            p = p.save().begin_path().rect(left_bounds).clip();
            p = draw_observatory_pane(
                p,
                proj_left,
                &snap.atomic_numbers,
                &snap.passive_pos,
                &snap.passive_cell,
                snap.pbc_mask,
                &snap.passive_periodic_bonds,
                None,
                show_t4.then_some(&snap.passive_t4_df),
                show_calm.then_some(&snap.calm_gamma),
                show_trails.then_some(&snap.passive_trail),
                None,
                snap.passive_mic_contact,
                sel_idx,
                &measured,
                &obs_left,
                supercell_mode,
                isosurface_mode,
                isosurface_level,
                show_cell,
                APRICOT,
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
            p = draw_observatory_pane(
                p,
                proj_right,
                &snap.atomic_numbers,
                &snap.active_pos,
                &snap.cell,
                snap.pbc_mask,
                &snap.periodic_bonds,
                None,
                show_t4.then_some(&snap.active_t4_df),
                show_calm.then_some(&snap.calm_gamma),
                show_trails.then_some(&snap.active_trail),
                None,
                snap.active_mic_contact,
                sel_idx,
                &measured,
                &obs_right,
                supercell_mode,
                isosurface_mode,
                isosurface_level,
                show_cell,
                AQUA,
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

            p = p
                .stroke_color(rgb(0x465b75))
                .line_width(1.5)
                .begin_path()
                .move_to(half_w, 0.0)
                .line_to(half_w, h)
                .stroke();

            p = draw_colorbar_hud(
                p,
                w,
                colormap_mode,
                &obs_right.scalar_vals,
                obs_right.scalar_min,
                obs_right.scalar_max,
                obs_right.ws.vacancies.len(),
            );
            if show_rdf {
                p = draw_rdf_inset_hud(
                    p,
                    w,
                    h,
                    &obs_right.pcell,
                    &snap.atomic_numbers,
                    &snap.active_pos,
                    snap.active_mic_contact.map(|c| c.dist_a),
                );
            }
        }
        StageCompareMode::GhostDiff | StageCompareMode::ActiveOnly => {
            let proj = StageProjector::from_positions_and_cell(
                0.0,
                0.0,
                w,
                h,
                &snap.active_pos,
                cell_for_bounds,
                quat,
                zoom,
            );
            if show_cell && mode == StageCompareMode::GhostDiff && snap.passive_cell != snap.cell {
                p = draw_unit_cell_wireframe(p, proj, &snap.passive_cell, APRICOT, true);
            }
            let obs = build_observatory_derived(
                snap,
                &snap.active_pos,
                &snap.cell,
                &snap.t4_df,
                proj,
                mol,
                &percolation_tracks,
            );
            let mic_chord = match (snap.passive_mic_contact, snap.active_mic_contact) {
                (Some(cp), Some(ca))
                    if mode == StageCompareMode::GhostDiff && cp.dist_a < ca.dist_a =>
                {
                    Some(cp)
                }
                (_, Some(ca)) => Some(ca),
                (Some(cp), None) => Some(cp),
                (None, None) => None,
            };
            p = draw_observatory_pane(
                p,
                proj,
                &snap.atomic_numbers,
                &snap.active_pos,
                &snap.cell,
                snap.pbc_mask,
                &snap.periodic_bonds,
                (mode == StageCompareMode::GhostDiff).then_some(&snap.passive_pos),
                show_t4.then_some(&snap.t4_df),
                show_calm.then_some(&snap.calm_gamma),
                show_trails.then_some(&snap.active_trail),
                (show_trails && mode == StageCompareMode::GhostDiff).then_some(&snap.passive_trail),
                mic_chord,
                sel_idx,
                &measured,
                &obs,
                supercell_mode,
                isosurface_mode,
                isosurface_level,
                show_cell,
                AQUA,
                dragging,
            );
            p = draw_colorbar_hud(
                p,
                w,
                colormap_mode,
                &obs.scalar_vals,
                obs.scalar_min,
                obs.scalar_max,
                obs.ws.vacancies.len(),
            );
            if show_rdf {
                p = draw_rdf_inset_hud(
                    p,
                    w,
                    h,
                    &obs.pcell,
                    &snap.atomic_numbers,
                    &snap.active_pos,
                    mic_chord.map(|c| c.dist_a),
                );
            }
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

    let _ = obs_phases_touch(&snap.atomic_numbers);
    draw_axis_gizmo(p, 26.0, h - 26.0, quat)
}

#[inline]
fn obs_phases_touch(zs: &[u8]) -> usize {
    zs.len()
}

fn simulator_canvas_viewport(desk: Desk, mol: MoleculeUiState) -> CanvasView {
    let size_sig = signal((0.0_f32, 0.0_f32));
    let drag_sig = signal(None::<((f32, f32), [f32; 4], bool)>);

    canvas(move || {
        let (w, h) = size_sig.get();
        let step_f64 = desk.sim_step_f64.get();
        let step_int = (step_f64.round() as usize).min(
            desk.simulator_comparison.with_untracked(|c| c.max_steps()),
        );
        let on_site = mol.on_site_lptraj.get();
        let dragging = drag_sig.with(|d| d.is_some_and(|x| x.2));
        desk.simulator_comparison.with(|comp| {
            let resolved = resolve_simulator_trajectory(comp, step_int, on_site.as_deref());
            match &resolved {
                ResolvedSimulatorTrajectory::BundledPreset { archive, .. }
                | ResolvedSimulatorTrajectory::OnSiteLptraj { archive, .. } => {
                    let mode = effective_compare_mode(
                        mol.mode_override.get(),
                        comp,
                        archive.max_arm_displacement_a,
                    );
                    let snap = archive.interpolate_step_f64(step_f64);
                    draw_simulator_snapshot_canvas(w, h, comp, archive, &snap, mode, mol, dragging)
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
                "4D Atomistic Observatory stage for {} ({} atoms) at step {} of {}. Drag to orbit, wheel to zoom, click an atom to inspect, Shift+Click up to 4 atoms for MIC metrology.",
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
        let step_f64 = desk.sim_step_f64.get_untracked();
        let on_site = mol.on_site_lptraj.get_untracked();
        let quat = mol.camera_quat.get_untracked();
        let zoom = mol.camera_zoom.get_untracked();
        let mode_ov = mol.mode_override.get_untracked();
        let sc_mode = mol.supercell_mode.get_untracked();

        let hit = desk.simulator_comparison.with_untracked(|comp| {
            let resolved =
                resolve_simulator_trajectory(comp, step_f64.round() as usize, on_site.as_deref());
            let (ResolvedSimulatorTrajectory::BundledPreset { archive, .. }
            | ResolvedSimulatorTrajectory::OnSiteLptraj { archive, .. }) = resolved
            else {
                return None;
            };
            let mode = effective_compare_mode(mode_ov, comp, archive.max_arm_displacement_a);
            let snap = archive.interpolate_step_f64(step_f64);
            let active_exp =
                expand_periodic_supercell(sc_mode, &snap.cell, snap.pbc_mask, &snap.active_pos);
            let idx = if mode == StageCompareMode::SplitLockstep {
                let half_w = (w * 0.5).max(1.0);
                let base_proj = StageProjector::from_positions_and_cell(
                    0.0,
                    0.0,
                    half_w,
                    h,
                    &snap.active_pos,
                    Some(&active_exp.cell),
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
                    Some(&active_exp.cell),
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
        if e.modifiers.shift
            && let Some(ref hud) = hit
        {
            mol.toggle_measured_atom(hud.atom_index);
        }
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
                        // Zero-thrash scene memoization: subscribes ONLY to trajectory identity
                        // (`simulator_comparison` + `on_site_lptraj`), NEVER to `selected_sim_step` or `sim_step_f64`!
                        let on_site = mol.on_site_lptraj.get();
                        desk.simulator_comparison.with(|comp| {
                            mol.cached_simulator_scene_json(comp, on_site.as_deref())
                                .value
                        })
                    })
                    .prop("state", move || {
                        let step_f64 = desk.sim_step_f64.get();
                        let on_site = mol.on_site_lptraj.get();
                        desk.simulator_comparison.with(|comp| {
                            let max_disp = on_site
                                .as_ref()
                                .filter(|a| a.2.verify_against_comparison(comp).is_ok())
                                .map(|a| a.2.max_arm_displacement_a)
                                .unwrap_or(0.0);
                            let mode =
                                effective_compare_mode(mol.mode_override.get(), comp, max_disp);
                            let mut st =
                                build_stage_state_json(step_f64, comp.max_steps(), mode, mol);
                            if comp.source_kind == SimulatorSourceKind::CloudSyncedSession
                                || (on_site.is_none()
                                    && !matches!(
                                        comp.source_kind,
                                        SimulatorSourceKind::BundledPreset(_)
                                    )
                                    && comp.doc.preset_id.is_none())
                            {
                                let step_int = (step_f64.round() as usize).min(comp.max_steps());
                                let proxy =
                                    RedactedInvariantSnapshot::from_comparison(comp, step_int);
                                if let Some(map) = st.as_object_mut() {
                                    map.insert(
                                        "calm_gamma".into(),
                                        json!(round4(proxy.calm_gamma)),
                                    );
                                    map.insert(
                                        "passive_r_min_a".into(),
                                        json!(round4(proxy.passive_r_min_a)),
                                    );
                                    map.insert(
                                        "active_r_min_a".into(),
                                        json!(round4(proxy.active_r_min_a)),
                                    );
                                    map.insert(
                                        "born_min_eigen_gpa".into(),
                                        json!(round4(proxy.active_born_min_eigen_gpa)),
                                    );
                                }
                            }
                            st
                        })
                    })
                    .on_native_event(move |ev: &NativeEvent| {
                        handle_lupi_native_event(ev, mol, |idx| {
                            let step_f = desk.sim_step_f64.get_untracked();
                            let on_site = mol.on_site_lptraj.get_untracked();
                            desk.simulator_comparison.with_untracked(|comp| {
                                let resolved = resolve_simulator_trajectory(
                                    comp,
                                    step_f.round() as usize,
                                    on_site.as_deref(),
                                );
                                match resolved {
                                    ResolvedSimulatorTrajectory::BundledPreset {
                                        archive, ..
                                    }
                                    | ResolvedSimulatorTrajectory::OnSiteLptraj {
                                        archive, ..
                                    } => archive.interpolate_step_f64(step_f).atom_hud(idx),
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

/// `360 px`-tall 4D Atomistic Observatory Theater (`Ghost Diff` · `Split Lockstep` · `Active Only`)
/// with smooth fractional Hermite transport and full `GOHOME` rectilinear Observatory controls.
#[allow(dead_code)]
pub fn simulator_stage(desk: Desk, mol: MoleculeUiState, _narrow: bool) -> View {
    view()
        .w_full()
        .min_w(px(0.0))
        .overflow_hidden()
        .gap(px(8.0))
        .child(
            row()
                .w_full()
                .min_w(px(0.0))
                .justify_between()
                .items_start()
                .flex_wrap()
                .gap(px(8.0))
                .child(dynamic(move || {
                    let on_site = mol.on_site_lptraj.get();
                    let spotlight = mol.ptx_spotlight.get();
                    let (kicker_txt, badge_col, specimen_line) =
                        desk.simulator_comparison.with(|comp| {
                            let resolved =
                                resolve_simulator_trajectory(comp, 0, on_site.as_deref());
                            match resolved {
                                ResolvedSimulatorTrajectory::BundledPreset {
                                    preset,
                                    archive,
                                    ..
                                } => (
                                    "PLATE 01 · 4D ATOMISTIC OBSERVATORY",
                                    AQUA,
                                    format!(
                                        "{} · {} atoms · SHA-256 {}…",
                                        preset.chip_label(),
                                        archive.header.n_atoms,
                                        &archive.header.initial_sha256_prefix_hex()[..12]
                                    ),
                                ),
                                ResolvedSimulatorTrajectory::OnSiteLptraj {
                                    label,
                                    archive,
                                    ..
                                } => (
                                    "PLATE 01 · ON-SITE LPT2 VERIFIED",
                                    LIME,
                                    format!(
                                        "{label} · {} atoms (local RAM) · SHA-256 {}…",
                                        archive.header.n_atoms,
                                        &archive.header.initial_sha256_prefix_hex()[..12]
                                    ),
                                ),
                                ResolvedSimulatorTrajectory::RedactedInvariant(proxy) => (
                                    "PLATE 01 · REDACTED INVARIANT PROXY",
                                    APRICOT,
                                    format!(
                                        "{} ({} atoms) · 0 raw coordinates",
                                        proxy.system_formula, proxy.atom_count
                                    ),
                                ),
                            }
                        });
                    Some(
                        view()
                            .flex_1()
                            .min_w(px(210.0))
                            .gap(px(2.5))
                            .child(
                                row()
                                    .gap(px(8.0))
                                    .flex_wrap()
                                    .min_w(px(0.0))
                                    .child(caption(kicker_txt, badge_col))
                                    .child(
                                        spotlight.map(|k| night_stamp(format!("PTX {k}"), LIME)),
                                    ),
                            )
                            .child(
                                body(
                                    move || {
                                        let step = desk.selected_sim_step.get();
                                        let max_s =
                                            desk.simulator_comparison.with(|c| c.max_steps());
                                        format!("{specimen_line} · Step {step} / {max_s}")
                                    },
                                    12.2,
                                    ON_NIGHT,
                                )
                                .font_family("monospace")
                                .tabular_nums()
                                .whitespace_normal()
                                .min_w(px(0.0)),
                            ),
                    )
                }))
                .child(
                    row()
                        .gap(px(6.0))
                        .flex_wrap()
                        .child(
                            press("Attach local on-site .lptraj archive", move || {
                                prompt_attach_on_site_lptraj(desk, mol)
                            })
                            .bg(NIGHT_KEY)
                            .border_1()
                            .border_color(NIGHT_MULLION)
                            .hover(|s| s.bg(NIGHT_KEY_HOVER))
                            .min_h(px(28.0))
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(1.0))
                            .child(strong(
                                "Attach .lptraj",
                                11.8,
                                ON_NIGHT,
                            )),
                        )
                        .child(
                            press("Copy lupi.live scene", move || {
                                copy_lupi_live_action(desk, mol)
                            })
                            .bg(TEAL)
                            .border_1()
                            .border_color(AQUA.alpha(0.6))
                            .hover(|s| s.bg(COBALT_HOVER))
                            .min_h(px(28.0))
                            .px(px(10.5))
                            .py(px(4.0))
                            .rounded(px(1.0))
                            .child(glyph(Glyph::UpRight, ON_NIGHT, 13.0))
                            .child(strong(
                                "Copy lupi.live scene",
                                11.8,
                                ON_NIGHT,
                            )),
                        ),
                ),
        )
        .child(transport_control_bar(desk))
        .child(
            view()
                .h(px(360.0))
                .w_full()
                .min_w(px(0.0))
                .rounded(px(0.0))
                .overflow_hidden()
                .border_1()
                .border_color(NIGHT_MULLION)
                .child(simulator_viewport_host(desk, mol)),
        )
        .child(atom_info_hud(mol))
        .child(metrology_and_rdf_hud(desk, mol))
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
                                    let on_site = mol.on_site_lptraj.get();
                                    desk.simulator_comparison.with(|comp| {
                                        let max_d = on_site
                                            .as_ref()
                                            .filter(|a| a.2.verify_against_comparison(comp).is_ok())
                                            .map(|a| a.2.max_arm_displacement_a)
                                            .unwrap_or(0.0);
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
        .child(observatory_control_bar(desk, mol))
}

fn sub_lens_pill(
    label: &'static str,
    selected: impl Fn() -> bool + Copy + 'static,
    action: impl Fn() + 'static,
) -> View {
    press(label, action)
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..Default::default()
        })
        .bg(move || if selected() { LIME } else { NIGHT_KEY })
        .border_1()
        .border_color(move || if selected() { LIME } else { NIGHT_MULLION })
        .hover(move |s| {
            s.bg(move || {
                if selected() {
                    rgb(0xf0d68c)
                } else {
                    NIGHT_KEY_HOVER
                }
            })
        })
        .min_h(px(26.0))
        .px(px(9.0))
        .py(px(3.0))
        .rounded(px(0.0))
        .child(
            strong(label, 11.2, INK)
                .letter_spacing(px(0.5))
                .text_color(move || if selected() { INK } else { ON_NIGHT }),
        )
}

/// Full-viewport Atrium **Zone 3** 4D Atomistic Observatory Stage (`Lupine v1.1.0`):
/// expands `<lupi-stage>` via `.flex_1().min_h(px(460.0))` so the 3D crystal is 100%
/// visible above the fold immediately on boot.
pub fn observatory_atrium_stage(desk: Desk, mol: MoleculeUiState, viewport_locked: bool) -> View {
    view()
        .when(viewport_locked, |v| {
            v.flex_1().min_h(px(0.0)).overflow_hidden()
        })
        .when(!viewport_locked, |v| v.flex_none())
        .w_full()
        .min_w(px(0.0))
        .gap(px(5.0))
        .child(
            row()
                .w_full()
                .min_w(px(0.0))
                .justify_between()
                .flex_wrap()
                .gap(px(6.0))
                .child(
                    row()
                        .gap(px(4.0))
                        .flex_wrap()
                        .min_w(px(0.0))
                        .child(sub_lens_pill(
                            "01 · LIVE 4D STAGE",
                            move || desk.page.get() == crate::desk::Page::Simulator,
                            move || desk.go(crate::desk::Page::Simulator),
                        ))
                        .child(sub_lens_pill(
                            "02 · LOCAL Ar₂ ENGINE",
                            move || desk.page.get() == crate::desk::Page::Lab,
                            move || desk.go(crate::desk::Page::Lab),
                        ))
                        .child(dynamic(move || {
                            let spotlight = mol.ptx_spotlight.get();
                            spotlight.map(|k| night_stamp(format!("PTX {k}"), LIME))
                        })),
                )
                .child(
                    row()
                        .gap(px(5.0))
                        .flex_wrap()
                        .min_w(px(0.0))
                        .child(
                            press("Attach local on-site .lptraj archive", move || {
                                prompt_attach_on_site_lptraj(desk, mol)
                            })
                            .bg(NIGHT_KEY)
                            .border_1()
                            .border_color(NIGHT_MULLION)
                            .hover(|s| s.bg(NIGHT_KEY_HOVER))
                            .min_h(px(26.0))
                            .px(px(9.0))
                            .py(px(3.0))
                            .rounded(px(0.0))
                            .child(strong(
                                "Attach .lptraj",
                                11.4,
                                ON_NIGHT,
                            )),
                        )
                        .child(
                            press("Copy lupi.live scene", move || {
                                copy_lupi_live_action(desk, mol)
                            })
                            .bg(TEAL)
                            .border_1()
                            .border_color(AQUA.alpha(0.6))
                            .hover(|s| s.bg(COBALT_HOVER))
                            .min_h(px(26.0))
                            .px(px(9.5))
                            .py(px(3.0))
                            .rounded(px(0.0))
                            .child(glyph(Glyph::UpRight, ON_NIGHT, 12.5))
                            .child(strong(
                                "Copy scene",
                                11.4,
                                ON_NIGHT,
                            )),
                        ),
                ),
        )
        .child(transport_control_bar(desk))
        .child(
            view()
                .when(viewport_locked, |v| v.flex_1())
                .when(!viewport_locked, |v| v.flex_none().h(px(468.0)))
                .min_h(px(468.0))
                .w_full()
                .min_w(px(0.0))
                .rounded(px(0.0))
                .overflow_hidden()
                .border_1()
                .border_color(NIGHT_MULLION)
                .child(simulator_viewport_host(desk, mol)),
        )
        .child(
            row()
                .w_full()
                .min_w(px(0.0))
                .justify_between()
                .flex_wrap()
                .gap(px(6.0))
                .child(row().gap(px(4.0)).flex_wrap().min_w(px(0.0)).children(
                    StageCompareMode::ALL.map(move |m| {
                        pill(
                            m.label(),
                            move || {
                                let on_site = mol.on_site_lptraj.get();
                                desk.simulator_comparison.with(|comp| {
                                    let max_d = on_site
                                        .as_ref()
                                        .filter(|a| a.2.verify_against_comparison(comp).is_ok())
                                        .map(|a| a.2.max_arm_displacement_a)
                                        .unwrap_or(0.0);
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
                    }),
                ))
                .child(
                    row()
                        .gap(px(3.5))
                        .flex_wrap()
                        .min_w(px(0.0))
                        .children(
                            CameraPreset::ALL.map(move |cp| cam_pill(cp.label(), mol, Some(cp))),
                        )
                        .child(cam_pill("FIT", mol, None)),
                )
                .child(
                    row()
                        .gap(px(4.0))
                        .flex_wrap()
                        .min_w(px(0.0))
                        .child(pill(
                            "Cell",
                            move || mol.show_unit_cell.get(),
                            move || mol.show_unit_cell.update(|v| *v = !*v),
                        ))
                        .child(pill(
                            "T4 Vec",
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
                        .child(pill(
                            "Optics & Slice ▾",
                            move || desk.optics_drawer_open.get(),
                            move || desk.optics_drawer_open.update(|v| *v = !*v),
                        )),
                ),
        )
        .child(dynamic(move || {
            desk.optics_drawer_open
                .get()
                .then(|| observatory_control_bar(desk, mol))
        }))
}

/// Zone 4 Right Marginalia slip exposing 2/3/4-atom MIC metrology, selected-atom HUD, and live $g(r)$ RDF.
pub fn metrology_marginalia_slip(desk: Desk, mol: MoleculeUiState) -> View {
    surface()
        .p(px(12.0))
        .gap(px(7.0))
        .selectable(true)
        .child(
            row()
                .w_full()
                .min_w(px(0.0))
                .justify_between()
                .flex_wrap()
                .gap(px(6.0))
                .child(caption("MIC METROLOGY & RADIAL g(r)", TEAL))
                .child(
                    row()
                        .gap(px(5.0))
                        .flex_wrap()
                        .min_w(px(0.0))
                        .child(switch(
                            "Sample Triad",
                            move || mol.measured_atoms.with(|m| m.len() >= 3),
                            move || {
                                if mol.measured_atoms.with_untracked(|m| m.len() >= 3) {
                                    mol.measured_atoms.set(Vec::new());
                                } else {
                                    populate_sample_metrology_tuple(desk, mol);
                                }
                            },
                            false,
                        ))
                        .child(switch(
                            "g(r) HUD",
                            move || mol.show_rdf.get(),
                            move || mol.show_rdf.update(|v| *v = !*v),
                            false,
                        )),
                ),
        )
        .child(dynamic(move || {
            mol.selected_atom.get().map(|hud| {
                let info = element_info(hud.atomic_number);
                view()
                    .w_full()
                    .min_w(px(0.0))
                    .bg(PAPER)
                    .border_1()
                    .border_color(LINE)
                    .p(px(8.0))
                    .gap(px(2.5))
                    .child(
                        strong(
                            format!("{} #{} ({})", hud.symbol, hud.atom_index + 1, info.name),
                            11.8,
                            INK,
                        )
                        .font_family("monospace")
                        .whitespace_normal()
                        .min_w(px(0.0)),
                    )
                    .child(
                        body(
                            fmt_minus(format!(
                                "|Δr| {:.3} Å · |ΔF_T4| {:.2} meV/Å · CALM γ {:.2}",
                                hud.disp_a,
                                hud.t4_df_norm_ev_a * 1000.0,
                                hud.calm_gamma
                            )),
                            11.4,
                            MUTED,
                        )
                        .font_family("monospace")
                        .whitespace_normal()
                        .min_w(px(0.0)),
                    )
            })
        }))
        .child(dynamic(move || {
            let measured = mol.measured_atoms.get();
            let step_f = desk.sim_step_f64.get();
            let on_site = mol.on_site_lptraj.get();
            let summary = desk.simulator_comparison.with(|comp| {
                let resolved =
                    resolve_simulator_trajectory(comp, step_f.round() as usize, on_site.as_deref());
                let archive = match resolved {
                    ResolvedSimulatorTrajectory::BundledPreset { archive, .. }
                    | ResolvedSimulatorTrajectory::OnSiteLptraj { archive, .. } => archive,
                    ResolvedSimulatorTrajectory::RedactedInvariant(_) => {
                        return "Redacted Tier C invariant proxy (0 raw coordinates; attach local .lptraj for atomic MIC metrology).".to_owned();
                    }
                };
                let snap = archive.interpolate_step_f64(step_f);
                let pcell =
                    build_periodic_cell(Some(&snap.cell), snap.pbc_mask, &snap.active_pos);
                let rdf =
                    compute_rdf_curve(&pcell, &snap.atomic_numbers, &snap.active_pos, 5.8, 48);
                let mut lines = vec![format!(
                    "g(r) r₁ = {:.2} Å · peak {:.1} · ZBL floor {:.2} Å",
                    rdf.first_peak_r_a,
                    rdf_first_peak_g(&rdf),
                    rdf.zbl_floor_a
                )];
                let n = snap.active_pos.len();
                let valid: Vec<usize> = measured.iter().copied().filter(|&i| i < n).collect();
                if valid.len() >= 2
                    && let Some(m) = measure_pair_mic(&pcell, &snap.active_pos, valid[0], valid[1])
                {
                    lines.push(format!(
                        "r(#{},#{}) = {:.3} Å",
                        valid[0], valid[1], m.distance_a
                    ));
                }
                if valid.len() >= 3
                    && let Some(m) =
                        measure_angle_mic(&pcell, &snap.active_pos, valid[0], valid[1], valid[2])
                {
                    lines.push(format!(
                        "θ(#{},#{},#{}) = {:.1}°",
                        valid[0], valid[1], valid[2], m.angle_deg
                    ));
                }
                if valid.len() >= 4
                    && let Some(m) = measure_dihedral_mic(
                        &pcell,
                        &snap.active_pos,
                        valid[0],
                        valid[1],
                        valid[2],
                        valid[3],
                    )
                {
                    lines.push(fmt_minus(format!("φ = {:+.1}°", m.dihedral_deg)));
                }
                lines.join("\n")
            });
            Some(
                body(summary, 11.4, MUTED)
                    .font_family("monospace")
                    .tabular_nums()
                    .whitespace_normal()
                    .min_w(px(0.0)),
            )
        }))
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

    let compact_hud = fmt_minus(format!(
        "C′ {:.1} GPa · γ {:.2}",
        scene.active_cprime_gpa, scene.calm_gamma
    ));
    p = p
        .font("600 10.8px monospace")
        .fill_color(ON_NIGHT)
        .text_align(TextAlign::Right)
        .text_baseline(TextBaseline::Middle)
        .fill_text(&compact_hud, (w - 10.0).max(52.0), h - 12.5);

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
                        let mut st =
                            build_stage_state_json(0.0, 1, StageCompareMode::GhostDiff, mol);
                        if let Some(map) = st.as_object_mut() {
                            let delta = mol.shear_delta.get();
                            map.insert("shear_delta".into(), json!(delta));
                            map.insert("shear_magnify".into(), json!(shear_visual_magnify(delta)));
                        }
                        st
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

    obsidian_surface()
        .overflow_hidden()
        .p(px(14.0))
        .gap(px(9.0))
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
                        "PLATE 02 · 3D C′ SHEAR & CALM SHIELD · 2×2×2 {} {}{afm}",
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
                            .child(body(sub, 11.8, FAINT).tabular_nums()),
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
                .min_w(px(0.0))
                .rounded(px(0.0))
                .overflow_hidden()
                .border_1()
                .border_color(NIGHT_MULLION)
                .child(geometry_viewport_host(desk, mol)),
        )
        .child(dynamic(move || {
            let scene = build_active_metal_scene(desk, mol)?;
            let dft_str = match scene.dft_r2scan_cprime_gpa {
                Some(v) => format!("DFT-r²SCAN {v:.1} GPa"),
                None => format!("Ref C′ {:.1} GPa", scene.ref_cprime_gpa),
            };
            let line_txt = fmt_minus(format!(
                "FP64 C′ {:.1} GPa · FP32 C′ {:.1} GPa (max T4 Δ {:.1} GPa) · {dft_str} · CALM γ {:.2}",
                scene.cprime_fp64_gpa,
                scene.cprime_fp32_gpa,
                scene.max_t4_cprime_error_gpa,
                scene.calm_gamma
            ));
            Some(
                view()
                    .w_full()
                    .min_w(px(0.0))
                    .bg(NIGHT_RAISED)
                    .border_1()
                    .border_color(NIGHT_MULLION)
                    .px(px(9.0))
                    .py(px(6.0))
                    .child(
                        body(line_txt, 11.4, ON_NIGHT)
                            .font_family("monospace")
                            .tabular_nums()
                            .whitespace_normal()
                            .min_w(px(0.0)),
                    ),
            )
        }))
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
            "r = {:.4} σ · ΔE = {:+.2} µε · F = {:+.2} ε/σ",
            cur.separation, drift_ueps, lj_force
        )
    } else {
        format!(
            "r = {:.4} σ · U = {:.4} ε · K = {:.4} ε",
            cur.separation, cur.potential, cur.kinetic
        )
    });
    p = p
        .font("600 11px monospace")
        .fill_color(ON_NIGHT)
        .text_align(TextAlign::Right)
        .text_baseline(TextBaseline::Middle)
        .fill_text(&telem, (w - 12.0).max(60.0), h - 13.0);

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
                        desk.with_samples(build_dimer_series_scene_json)
                    })
                    .prop("state", move || {
                        let step = desk.step.get() as f64;
                        let max_s = desk.with_samples(|s| s.len().saturating_sub(1));
                        build_stage_state_json(step, max_s, StageCompareMode::ActiveOnly, mol)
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
#[allow(dead_code)]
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
                .min_w(px(0.0))
                .rounded(px(0.0))
                .overflow_hidden()
                .border_1()
                .border_color(NIGHT_MULLION)
                .child(lab_viewport_host(desk, mol)),
        )
}

/// Full-viewport Atrium **Zone 3** 3D Lennard-Jones $\mathrm{Ar}_2$ Symplectic NVE Stage (`Page::Lab`).
pub fn lab_atrium_stage(desk: Desk, mol: MoleculeUiState) -> View {
    view()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .min_w(px(0.0))
        .gap(px(6.0))
        .child(
            row()
                .w_full()
                .min_w(px(0.0))
                .justify_between()
                .flex_wrap()
                .gap(px(6.0))
                .child(
                    row()
                        .gap(px(4.0))
                        .flex_wrap()
                        .min_w(px(0.0))
                        .child(sub_lens_pill(
                            "01 · LIVE 4D STAGE",
                            move || desk.page.get() == crate::desk::Page::Simulator,
                            move || desk.go(crate::desk::Page::Simulator),
                        ))
                        .child(sub_lens_pill(
                            "02 · LOCAL Ar₂ ENGINE",
                            move || desk.page.get() == crate::desk::Page::Lab,
                            move || desk.go(crate::desk::Page::Lab),
                        ))
                        .child(caption("SYMPLECTIC NVE OSCILLATOR (1.0 σ SHELLS)", AQUA)),
                )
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
                .flex_1()
                .min_h(px(320.0))
                .w_full()
                .min_w(px(0.0))
                .rounded(px(0.0))
                .overflow_hidden()
                .border_1()
                .border_color(NIGHT_MULLION)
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

    #[test]
    fn zero_thrash_scene_cache_and_fractional_observatory_state_contract_verified() {
        let cache_slot: RefCell<Option<CachedSimulatorScene>> = RefCell::new(None);
        let cantor =
            SimulatorComparison::bundled_preset(LiteraturePreset::TorchSimCantorHeaRelax).unwrap();

        let first = memoize_simulator_scene_json(&cache_slot, &cantor, None);
        assert_eq!(first.builds_count, 1);
        assert_eq!(first.value["kind"], "preset_lptraj");
        assert!(!first.serialized_json.is_empty());
        assert!(
            first.value.get("b64").is_none(),
            "preset_lptraj scene JSON must not inline megabytes of redundant Base64"
        );

        // Scrubbing across 120 fractional steps must reuse the cached scene (builds_count == 1)
        // while emitting lightweight scalar state JSON with all 10 Observatory fields!
        let state_input = StageStateInput {
            colormap_mode: ColormapMode::CalmGamma,
            supercell_mode: SupercellMode::GhostShell,
            clip_hkl: ClipHklMode::H111,
            clip_offset: 0.2,
            clip_slab: 3.0,
            bulk_filter: BulkFilterMode::XrayBulk,
            isosurface_mode: IsosurfaceMode::CalmEnvelope,
            isosurface_level: 1.8,
            show_rdf: true,
            measured_atoms: vec![0, 3, 7, 9, 12],
            ..StageStateInput::default()
        };

        for k in 0..120 {
            let step_f = (k as f64) * 0.25;
            let cached = memoize_simulator_scene_json(&cache_slot, &cantor, None);
            assert_eq!(cached.builds_count, 1);
            let st = build_stage_state_json_from_input(
                step_f,
                40,
                StageCompareMode::GhostDiff,
                state_input.clone(),
            );
            assert_eq!(st["step"], step_f);
            assert_eq!(st["colormap_mode"], "calm_gamma");
            assert_eq!(st["supercell_mode"], "ghost_shell");
            assert_eq!(st["clip_hkl"], "111");
            assert_eq!(st["clip_offset"], 0.2);
            assert_eq!(st["clip_slab"], 3.0);
            assert_eq!(st["bulk_filter"], "xray_bulk");
            assert_eq!(st["isosurface_mode"], "calm_envelope");
            assert_eq!(st["isosurface_level"], 1.8);
            assert_eq!(st["show_rdf"], true);
            assert_eq!(st["measured_atoms"], json!([0, 3, 7, 9]));
        }

        // Switching to a different preset increments builds_count cleanly once to 2.
        let argy =
            SimulatorComparison::bundled_preset(LiteraturePreset::TorchSimArgyroditeNeb).unwrap();
        let second = memoize_simulator_scene_json(&cache_slot, &argy, None);
        assert_eq!(second.builds_count, 2);
        assert_eq!(second.value["preset_id"], "torchsim-argyrodite-neb-barrier");
    }
}
