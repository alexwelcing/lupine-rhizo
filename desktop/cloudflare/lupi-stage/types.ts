/**
 * Shared TypeScript contracts and color palette tokens for Lupine × Lupi Stage.
 */

import type { ColormapMode } from './colormaps.ts';

export type { ColormapMode };

export interface NshComponentContext {
  emit(event: string, data?: unknown): void;
  setSize(width: number, height: number): void;
}

export interface NshComponentInstance {
  element: HTMLElement;
  setProp(name: string, value: unknown): void;
  command?(name: string, args: unknown): unknown;
  destroy?(): void;
}

export interface NshPlayer {
  registerComponent(name: string, factory: (ctx: NshComponentContext) => NshComponentInstance): void;
  hostEvent?(event: string, payload?: unknown): void;
}

export interface PresetLptrajScene {
  kind: 'preset_lptraj';
  preset_id: string;
  url: string;
  initial_sha256?: string;
  problem_profile?: string;
  system_formula?: string;
  default_mode?: StageViewMode;
}

export interface InlineLptrajScene {
  kind: 'inline_lptraj_b64';
  b64: string;
  initial_sha256?: string;
  problem_profile?: string;
  system_formula?: string;
  default_mode?: StageViewMode;
}

export interface MetalUnitCellScene {
  kind: 'metal_unit_cell';
  symbol: string;
  atomic_number: number;
  structure: string;
  a0_angstrom: number;
  is_afm_b2?: boolean;
  c11_fp64_gpa: number;
  c12_fp64_gpa: number;
  c44_fp64_gpa: number;
  cprime_fp64_gpa: number;
  cprime_fp32_gpa: number;
  cprime_dft_r2scan_gpa?: number | null;
  born_stable_fp64: boolean;
  born_stable_fp32: boolean;
}

export interface DimerScene {
  kind: 'dimer';
  atomic_number: number;
  sigma_angstrom: number;
  separations_sigma: number[];
  energies_epsilon: number[];
}

export interface RedactedInvariantScene {
  kind: 'redacted_invariant';
  comparison_id?: string;
  system_formula?: string;
  atom_count?: number;
  initial_sha256?: string;
}

export type LupiSceneProp =
  | PresetLptrajScene
  | InlineLptrajScene
  | MetalUnitCellScene
  | DimerScene
  | RedactedInvariantScene;

export type StageViewMode = 'ghost_diff' | 'split_lockstep' | 'active_only';
export type CameraPresetName = 'iso' | 'xy' | 'xz' | 'yz' | 'fit';
export type SupercellMode = '1x1x1' | 'ghost_shell' | '2x2x2';
export type ClipHklMode = 'off' | '100' | '110' | '111' | '001';
export type BulkFilterMode = 'all' | 'xray_bulk' | 'defect_pocket_only';
export type IsosurfaceMode = 'off' | 'calm_envelope' | 't4_cloud' | 'ion_percolation';

export interface LupiStateProp {
  step: number;
  max_steps: number;
  mode: StageViewMode;
  camera_preset: CameraPresetName;
  camera_nonce: number;
  selected_atom: number | null;
  show_unit_cell: boolean;
  show_t4_vectors: boolean;
  show_calm_halos: boolean;
  show_trails: boolean;
  supercell_100k_scale: boolean;
  shear_delta: number;
  shear_magnify: number;
  calm_gamma: number;
  passive_r_min_a: number;
  active_r_min_a: number;
  born_min_eigen_gpa: number;
  t4_erasure_mev: number;
  work_defect_mev: number;
  ptx_spotlight: unknown;
  structure_sha256: string;
  on_site_ws_target: string;
  colormap_mode?: ColormapMode;
  supercell_mode?: SupercellMode;
  clip_hkl?: ClipHklMode;
  clip_offset?: number;
  clip_slab?: number;
  bulk_filter?: BulkFilterMode;
  isosurface_mode?: IsosurfaceMode;
  isosurface_level?: number;
  show_rdf?: boolean;
  measured_atoms?: number[];
}

export interface SelectAtomPayload {
  index: number;
  atomic_number: number;
  symbol: string;
  disp_a: number;
  t4_df_ev_a: number;
  calm_gamma: number;
}

export interface MeasureAtomsPayload {
  indices: number[];
  atoms: number[];
  distance_a?: number | null;
  angle_deg?: number | null;
  dihedral_deg?: number | null;
}

export type IpiControlAction =
  | 'pause'
  | 'resume'
  | 'step_once'
  | 'force_certified_audit'
  | 'set_calm_threshold'
  | 'export_relabel_extxyz';

export interface IpiControlMessage {
  type: 'ipi_control';
  action: IpiControlAction;
  tau_refuse?: number;
  center_atom?: number;
  radius_a?: number;
}

export interface IpiTelemetryMessage {
  type: 'ipi_telemetry';
  paused: boolean;
  step: number;
  tau_refuse: number;
  routed_backend: 'fast' | 'certified_fp64' | 'zbl_shield';
  calm_max_gamma: number;
  r_min_a: number;
  relabel_snapshots_saved: number;
}

export interface HudCallout {
  world: [number, number, number];
  text: string;
  tone: 'aqua' | 'apricot' | 'rust' | 'lime' | 'muted';
  pane?: 'both' | 'left' | 'right';
}

export interface ColorbarSpec {
  mode: ColormapMode;
  label: string;
  unit: string;
  minVal: number;
  maxVal: number;
  threshold?: number | null;
  histogram: Float32Array | number[];
}

export const PALETTE = {
  NIGHT_HEX: '#0b131b',
  ON_NIGHT_HEX: '#f2f4f7',
  TEAL_HEX: '#1d3b72',
  AQUA_HEX: '#6bc4e8',
  APRICOT_HEX: '#e58a54',
  RUST_HEX: '#b63a22',
  LIME_HEX: '#e6c875',
  CELL_SLATE_HEX: '#5a6b7e',
  AQUA: [0x6b / 255, 0xc4 / 255, 0xe8 / 255] as const,
  APRICOT: [0xe5 / 255, 0x8a / 255, 0x54 / 255] as const,
  RUST: [0xb6 / 255, 0x3a / 255, 0x22 / 255] as const,
  TEAL: [0x1d / 255, 0x3b / 255, 0x72 / 255] as const,
  LIME: [0xe6 / 255, 0xc8 / 255, 0x75 / 255] as const,
  CELL_SLATE: [0x5a / 255, 0x6b / 255, 0x7e / 255] as const,
  ON_NIGHT: [0xf2 / 255, 0xf4 / 255, 0xf7 / 255] as const,
};

export const DEFAULT_STAGE_STATE: LupiStateProp = {
  step: 0,
  max_steps: 100,
  mode: 'ghost_diff',
  camera_preset: 'iso',
  camera_nonce: 0,
  selected_atom: null,
  show_unit_cell: true,
  show_t4_vectors: true,
  show_calm_halos: true,
  show_trails: true,
  supercell_100k_scale: false,
  shear_delta: 0.003,
  shear_magnify: 40,
  calm_gamma: 0.45,
  passive_r_min_a: 1.52,
  active_r_min_a: 2.18,
  born_min_eigen_gpa: 42.0,
  t4_erasure_mev: 0.0,
  work_defect_mev: 0.0,
  ptx_spotlight: null,
  structure_sha256: '',
  on_site_ws_target: '',
  colormap_mode: 'species',
  supercell_mode: '1x1x1',
  clip_hkl: 'off',
  clip_offset: 0.0,
  clip_slab: 0.0,
  bulk_filter: 'all',
  isosurface_mode: 'off',
  isosurface_level: 1.2,
  show_rdf: false,
  measured_atoms: [],
};
