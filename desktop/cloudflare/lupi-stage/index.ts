/**
 * Entry point for the self-hosted Lupi.live × Lupine Desktop 4D Atomistic Observatory Stage:
 *   export function registerLupiStage(player)
 *
 * Registers native component "lupi-stage" on nsh-platform-web's player with:
 * - Ray-cast sphere & cylinder GPU impostors + analytic [hkl] crystallographic cross-section slicer
 * - 8-mode scientific colormaps + 16-bin distribution histogram colorbar HUD
 * - Periodic triclinic MIC bonds, supercells ('1x1x1', 'ghost_shell', '2x2x2'),
 *   Wigner–Seitz vacancy wireframe cubes, CNA crystal phase, & X-Ray Bulk (0.09 alpha) filtering
 * - 3D Marching-Tetrahedra volumetric glass isosurfaces ('calm_envelope', 't4_cloud', 'ion_percolation')
 * - 120 Hz MIC-unwrapped Catmull–Rom / cubic Hermite fractional-step trajectory interpolation
 * - Shift+Click 2/3/4-atom MIC distance/angle/dihedral metrology + live g(r) RDF overlay
 * - Compact Observatory Quick-Pill Bar (Colormap, Supercell, [hkl] Slicer, X-Ray Bulk, Isosurface,
 *   g(r), 4x Publication PNG, 60 fps WebM Recorder, & .extxyz Pocket Export)
 * - Live loopback 127.0.0.1 i-PI PRE-COMMIT COCKPIT WebSocket steering (0 cloud bytes)
 */

import { FrameDemandDriver, QuaternionCamera } from './camera.ts';
import {
  computeHklPlaneNormal,
  micDelta,
  pickAtomWithRay,
  type RdfResult,
} from './chemistry.ts';
import { drawColorbarHud, type ColormapMode } from './colormaps.ts';
import { LupiGlPipeline, type ClipSliceUniforms } from './glRenderer.ts';
import {
  decodeBase64Bytes,
  decodeLpt1,
  fetchCachedLpt1,
  verifyLpt1InitialSha,
  type Lpt1Trajectory,
} from './lptraj.ts';
import {
  buildDimerStageScene,
  buildLpt1StageScene,
  buildMetalUnitCellScene,
  buildRedactedInvariantScene,
  sampleLpt1HermiteAtStep,
  type BuiltStageScene,
  type PairTrajectorySeries,
} from './sceneBuilders.ts';
import {
  WebmStageRecorder,
  downloadFrameStructure,
  downloadPublicationPng,
  serializeFrameStructure,
} from './studioExport.ts';
import {
  DEFAULT_STAGE_STATE,
  PALETTE,
  type BulkFilterMode,
  type CameraPresetName,
  type ClipHklMode,
  type ColorbarSpec,
  type HudCallout,
  type IpiControlAction,
  type IpiControlMessage,
  type IpiTelemetryMessage,
  type IsosurfaceMode,
  type LupiSceneProp,
  type LupiStateProp,
  type MeasureAtomsPayload,
  type NshComponentContext,
  type NshComponentInstance,
  type NshPlayer,
  type StageViewMode,
  type SupercellMode,
} from './types.ts';

const COLORMAP_MODES: readonly ColormapMode[] = [
  'species',
  'calm_gamma',
  't4_force',
  'displacement',
  'force_mag',
  'coordination',
  'crystal_phase',
  'wigner_seitz',
];

const COLORMAP_LABELS: Readonly<Record<ColormapMode, string>> = {
  species: 'Species',
  calm_gamma: 'CALM γ',
  t4_force: '|ΔF_T4|',
  displacement: '|Δr| MIC',
  force_mag: '|F| Mag',
  coordination: 'Coord CN',
  crystal_phase: 'Phase CNA',
  wigner_seitz: 'W–S Defect',
};

const SUPERCELL_MODES: readonly SupercellMode[] = ['1x1x1', 'ghost_shell', '2x2x2'];
const SUPERCELL_LABELS: Readonly<Record<SupercellMode, string>> = {
  '1x1x1': '1×1×1',
  ghost_shell: '+Ghost',
  '2x2x2': '2×2×2',
};

const CLIP_HKL_MODES: readonly ClipHklMode[] = ['off', '100', '110', '111', '001'];
const CLIP_HKL_LABELS: Readonly<Record<ClipHklMode, string>> = {
  off: 'Off',
  '100': '(100)',
  '110': '(110)',
  '111': '(111)',
  '001': '(001)',
};

const BULK_FILTER_MODES: readonly BulkFilterMode[] = ['all', 'xray_bulk', 'defect_pocket_only'];
const BULK_FILTER_LABELS: Readonly<Record<BulkFilterMode, string>> = {
  all: 'All',
  xray_bulk: 'X-Ray',
  defect_pocket_only: 'Pocket',
};

const ISOSURFACE_MODES: readonly IsosurfaceMode[] = ['off', 'calm_envelope', 't4_cloud', 'ion_percolation'];
const ISOSURFACE_LABELS: Readonly<Record<IsosurfaceMode, string>> = {
  off: 'Off',
  calm_envelope: 'CALM γ',
  t4_cloud: '|ΔF_T4|',
  ion_percolation: 'Ion Tube',
};

function sanitizeMeasuredAtoms(raw: unknown, fb: number[]): number[] {
  if (!Array.isArray(raw)) return fb;
  const out: number[] = [];
  for (const item of raw) {
    if (typeof item === 'number' && Number.isFinite(item) && item >= 0) {
      const idx = Math.trunc(item);
      if (!out.includes(idx)) out.push(idx);
      if (out.length === 4) break;
    }
  }
  return out;
}

function sanitizeState(raw: unknown, prev: LupiStateProp, defaultMode?: StageViewMode): LupiStateProp {
  if (!raw || typeof raw !== 'object') return prev;
  const r = raw as Record<string, unknown>;
  const num = (v: unknown, fb: number) => (typeof v === 'number' && Number.isFinite(v) ? v : fb);
  const bool = (v: unknown, fb: boolean) => (typeof v === 'boolean' ? v : fb);
  const modeRaw = typeof r.mode === 'string' ? r.mode : (defaultMode ?? prev.mode);
  const mode: StageViewMode =
    modeRaw === 'split_lockstep' || modeRaw === 'active_only' || modeRaw === 'ghost_diff'
      ? modeRaw
      : prev.mode;
  const cpRaw = typeof r.camera_preset === 'string' ? r.camera_preset : prev.camera_preset;
  const camera_preset: CameraPresetName =
    cpRaw === 'xy' || cpRaw === 'xz' || cpRaw === 'yz' || cpRaw === 'fit' || cpRaw === 'iso'
      ? cpRaw
      : 'iso';

  const cmRaw = typeof r.colormap_mode === 'string' ? r.colormap_mode : prev.colormap_mode;
  const colormap_mode: ColormapMode = (COLORMAP_MODES as readonly string[]).includes(cmRaw || '')
    ? (cmRaw as ColormapMode)
    : (prev.colormap_mode ?? 'species');

  const scRaw = typeof r.supercell_mode === 'string' ? r.supercell_mode : prev.supercell_mode;
  const supercell_mode: SupercellMode = (SUPERCELL_MODES as readonly string[]).includes(scRaw || '')
    ? (scRaw as SupercellMode)
    : (prev.supercell_mode ?? '1x1x1');

  const hkRaw = typeof r.clip_hkl === 'string' ? r.clip_hkl : prev.clip_hkl;
  const clip_hkl: ClipHklMode = (CLIP_HKL_MODES as readonly string[]).includes(hkRaw || '')
    ? (hkRaw as ClipHklMode)
    : (prev.clip_hkl ?? 'off');

  const bfRaw = typeof r.bulk_filter === 'string' ? r.bulk_filter : prev.bulk_filter;
  const bulk_filter: BulkFilterMode = (BULK_FILTER_MODES as readonly string[]).includes(bfRaw || '')
    ? (bfRaw as BulkFilterMode)
    : (prev.bulk_filter ?? 'all');

  const isoRaw = typeof r.isosurface_mode === 'string' ? r.isosurface_mode : prev.isosurface_mode;
  const isosurface_mode: IsosurfaceMode = (ISOSURFACE_MODES as readonly string[]).includes(isoRaw || '')
    ? (isoRaw as IsosurfaceMode)
    : (prev.isosurface_mode ?? 'off');

  return {
    step: num(r.step, prev.step),
    max_steps: Math.max(1, num(r.max_steps, prev.max_steps)),
    mode,
    camera_preset,
    camera_nonce: num(r.camera_nonce, prev.camera_nonce),
    selected_atom: typeof r.selected_atom === 'number' && Number.isFinite(r.selected_atom) && r.selected_atom >= 0
      ? Math.trunc(r.selected_atom)
      : r.selected_atom === null
        ? null
        : prev.selected_atom,
    show_unit_cell: bool(r.show_unit_cell, prev.show_unit_cell),
    show_t4_vectors: bool(r.show_t4_vectors, prev.show_t4_vectors),
    show_calm_halos: bool(r.show_calm_halos, prev.show_calm_halos),
    show_trails: bool(r.show_trails, prev.show_trails),
    supercell_100k_scale: bool(r.supercell_100k_scale, prev.supercell_100k_scale),
    shear_delta: num(r.shear_delta, prev.shear_delta),
    shear_magnify: num(r.shear_magnify, prev.shear_magnify),
    calm_gamma: num(r.calm_gamma, prev.calm_gamma),
    passive_r_min_a: num(r.passive_r_min_a, prev.passive_r_min_a),
    active_r_min_a: num(r.active_r_min_a, prev.active_r_min_a),
    born_min_eigen_gpa: num(r.born_min_eigen_gpa, prev.born_min_eigen_gpa),
    t4_erasure_mev: num(r.t4_erasure_mev, prev.t4_erasure_mev),
    work_defect_mev: num(r.work_defect_mev, prev.work_defect_mev),
    ptx_spotlight: 'ptx_spotlight' in r ? r.ptx_spotlight : prev.ptx_spotlight,
    structure_sha256: typeof r.structure_sha256 === 'string' ? r.structure_sha256 : prev.structure_sha256,
    on_site_ws_target:
      typeof r.on_site_ws_target === 'string' ? r.on_site_ws_target.trim() : prev.on_site_ws_target,
    colormap_mode,
    supercell_mode,
    clip_hkl,
    clip_offset: Math.max(-1.0, Math.min(1.0, num(r.clip_offset, prev.clip_offset ?? 0.0))),
    clip_slab: Math.max(0.0, num(r.clip_slab, prev.clip_slab ?? 0.0)),
    bulk_filter,
    isosurface_mode,
    isosurface_level: Math.max(0.1, num(r.isosurface_level, prev.isosurface_level ?? 1.2)),
    show_rdf: bool(r.show_rdf, prev.show_rdf ?? false),
    measured_atoms: 'measured_atoms' in r
      ? sanitizeMeasuredAtoms(r.measured_atoms, prev.measured_atoms ?? [])
      : (prev.measured_atoms ?? []),
  };
}

function parseIpiTelemetry(raw: unknown): IpiTelemetryMessage | null {
  if (!raw || typeof raw !== 'object') return null;
  const r = raw as Record<string, unknown>;
  if (r.type !== 'ipi_telemetry') return null;
  const rb = r.routed_backend;
  const routed_backend: IpiTelemetryMessage['routed_backend'] =
    rb === 'certified_fp64' || rb === 'zbl_shield' ? rb : 'fast';
  const num = (v: unknown, fb: number) => (typeof v === 'number' && Number.isFinite(v) ? v : fb);
  return {
    type: 'ipi_telemetry',
    paused: Boolean(r.paused),
    step: Math.max(0, Math.trunc(num(r.step, 0))),
    tau_refuse: num(r.tau_refuse, 2.5),
    routed_backend,
    calm_max_gamma: num(r.calm_max_gamma, 0),
    r_min_a: num(r.r_min_a, 0),
    relabel_snapshots_saved: Math.max(0, Math.trunc(num(r.relabel_snapshots_saved, 0))),
  };
}

const MAX_BROWSER_DROP_BYTES = 16 * 1024 * 1024;
const DROP_CAP_ERROR_MSG =
  'Dropped file exceeds 16 MiB browser memory cap — use lupinectl qualify --input locally for multi-GB dumps.';
const GLOBAL_DROP_OVERLAY_ID = 'lupine-global-drop-overlay';
let lastHandledDownloadNonce = 0;

function maybeTriggerBrowserDownload(req: unknown): void {
  if (typeof document === 'undefined' || typeof URL === 'undefined' || !req || typeof req !== 'object') return;
  const r = req as Record<string, unknown>;
  const nonce = typeof r.nonce === 'number' && Number.isFinite(r.nonce) ? Math.trunc(r.nonce) : 0;
  const filename = typeof r.filename === 'string' ? r.filename.trim() : '';
  const b64 = typeof r.b64 === 'string' ? r.b64 : '';
  const mime = typeof r.mime === 'string' && r.mime ? r.mime : 'application/octet-stream';
  if (nonce <= 0 || nonce === lastHandledDownloadNonce || !filename || !b64) return;
  lastHandledDownloadNonce = nonce;
  try {
    const bytes = decodeBase64Bytes(b64);
    const blob = new Blob([bytes as unknown as BlobPart], { type: mime });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    a.style.display = 'none';
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    setTimeout(() => URL.revokeObjectURL(url), 1500);
  } catch {
    // non-fatal in headless harnesses without createObjectURL
  }
}

function encodeBase64Bytes(bytes: Uint8Array): string {
  if (bytes.byteLength === 0) return '';
  if (typeof btoa === 'function') {
    const STEP = 24576;
    const parts: string[] = [];
    for (let i = 0; i < bytes.length; i += STEP) {
      const end = Math.min(bytes.length, i + STEP);
      let chunk = '';
      for (let j = i; j < end; j++) chunk += String.fromCharCode(bytes[j]);
      parts.push(btoa(chunk));
    }
    return parts.join('');
  }
  const buf = (globalThis as unknown as {
    Buffer?: { from(b: Uint8Array): { toString(enc: string): string } };
  }).Buffer;
  if (buf) return buf.from(bytes).toString('base64');
  throw new Error('Base64 encoder unavailable');
}

function normalizeLoopbackHostPort(raw: string): string | null {
  const m = /^(127\.0\.0\.1|localhost|\[::1\]|::1):(\d{1,5})$/i.exec(raw.trim());
  if (!m) return null;
  const port = Number(m[2]);
  if (!Number.isInteger(port) || port < 1 || port > 65535) return null;
  return `127.0.0.1:${port}`;
}

function parseOnSiteLoopbackSpec(spec: string): { wsHost: string; cap: string } | null {
  if (typeof spec !== 'string') return null;
  let s = spec.trim();
  if (!s) return null;

  if (/^wss?:\/\//i.test(s)) {
    if (!/^ws:\/\//i.test(s)) return null;
    try {
      const u = new URL(s);
      if (u.username || u.password) return null;
      const hostWithPort = u.port ? `${u.hostname}:${u.port}` : '';
      const wsHost = normalizeLoopbackHostPort(hostWithPort);
      if (!wsHost) return null;
      let cap = (u.searchParams.get('cap') || '').trim();
      if (!cap && u.hash) {
        const hp = new URLSearchParams(u.hash.replace(/^#/, ''));
        cap = (hp.get('cap') || '').trim();
      }
      if (!/^[A-Za-z0-9._-]{4,256}$/.test(cap)) return null;
      return { wsHost, cap };
    } catch {
      return null;
    }
  }

  if (/^https?:\/\//i.test(s)) {
    const hashIdx = s.indexOf('#');
    if (hashIdx < 0) return null;
    s = s.slice(hashIdx + 1).trim();
    if (!s.includes('on_site_ws=')) return null;
  }

  if (s.startsWith('#') || s.startsWith('?')) s = s.slice(1).trim();

  if (s.includes('on_site_ws=')) {
    const params = new URLSearchParams(s);
    const rawHost = (params.get('on_site_ws') || '').trim();
    const cap = (params.get('cap') || '').trim();
    if (/^ws:\/\//i.test(rawHost)) {
      const sep = rawHost.includes('?') ? '&' : '?';
      return parseOnSiteLoopbackSpec(cap ? `${rawHost}${sep}cap=${encodeURIComponent(cap)}` : rawHost);
    }
    const wsHost = normalizeLoopbackHostPort(rawHost);
    if (!wsHost || !/^[A-Za-z0-9._-]{4,256}$/.test(cap)) return null;
    return { wsHost, cap };
  }

  const sepMatch = /^([^/?&#]+)(?:\/?\?|\&)(.+)$/.exec(s);
  if (sepMatch) {
    const wsHost = normalizeLoopbackHostPort(sepMatch[1]);
    if (!wsHost) return null;
    const params = new URLSearchParams(sepMatch[2]);
    const cap = (params.get('cap') || '').trim();
    if (!/^[A-Za-z0-9._-]{4,256}$/.test(cap)) return null;
    return { wsHost, cap };
  }

  return null;
}

const INSTALLED_DROP_PLAYERS = new WeakSet<object>();
let activeDropPlayer: NshPlayer | null = null;
let windowDropInstalled = false;
let globalDragDepth = 0;

function hasDraggedFiles(e: DragEvent): boolean {
  const dt = e.dataTransfer;
  if (!dt) return false;
  const types = dt.types as unknown as {
    includes?: (t: string) => boolean;
    contains?: (t: string) => boolean;
    length?: number;
    [idx: number]: string;
  } | null;
  if (types) {
    if (typeof types.includes === 'function') return types.includes('Files');
    if (typeof types.contains === 'function') return types.contains('Files');
    for (let i = 0; i < (types.length ?? 0); i++) {
      if (types[i] === 'Files') return true;
    }
  }
  return Boolean(dt.files && dt.files.length > 0);
}

function ensureGlobalDropOverlay(): HTMLElement | null {
  if (typeof document === 'undefined' || !document.body) return null;
  const existing = document.getElementById(GLOBAL_DROP_OVERLAY_ID);
  if (existing) return existing;

  const overlay = document.createElement('div');
  overlay.id = GLOBAL_DROP_OVERLAY_ID;
  overlay.style.cssText =
    'position:fixed;inset:14px;z-index:99999;pointer-events:none;border-radius:0;border:1px solid #6bc4e8;background:rgba(11,19,27,0.94);color:#f2f4f7;display:none;flex-direction:column;align-items:center;justify-content:center;gap:10px;font-family:system-ui,-apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;text-align:center;padding:24px;box-sizing:border-box;';

  const pill = document.createElement('div');
  pill.textContent = 'ZERO-CLOUD PURE-RUST / WASM LAB QUALIFIER';
  pill.style.cssText =
    'padding:4px 10px;border-radius:0;border:1px solid rgba(107,196,232,0.58);background:rgba(29,59,114,0.48);color:#6bc4e8;font-size:10.5px;font-weight:700;letter-spacing:0.09em;font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;';

  const headline = document.createElement('div');
  headline.textContent = 'Drop your lab trajectory, deck, or Lupine receipt';
  headline.style.cssText = 'font-size:21px;font-weight:700;letter-spacing:-0.02em;color:#f2f4f7;';

  const formats = document.createElement('div');
  formats.textContent =
    '.extxyz · .xyz · .lammpstrj · .dump · OUTCAR · POSCAR · XDATCAR · .lptraj · .lupine.json · .csv';
  formats.style.cssText =
    'font-size:12.5px;font-weight:600;color:#e6c875;font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;';

  const privacy = document.createElement('div');
  privacy.textContent = 'Parsed & SHA-256 committed locally in browser memory — 0 atomic coordinates uploaded';
  privacy.style.cssText = 'font-size:12.5px;color:rgba(242,244,247,0.82);';

  overlay.append(pill, headline, formats, privacy);
  document.body.appendChild(overlay);
  return overlay;
}

function showGlobalDropOverlay(): void {
  const el = ensureGlobalDropOverlay();
  if (el) el.style.display = 'flex';
}

function hideGlobalDropOverlay(): void {
  globalDragDepth = 0;
  if (typeof document === 'undefined') return;
  const el = document.getElementById(GLOBAL_DROP_OVERLAY_ID);
  if (el) el.style.display = 'none';
}

function installLupineGlobalFileDrop(player: NshPlayer): void {
  if (!player || typeof player !== 'object') return;
  activeDropPlayer = player;
  INSTALLED_DROP_PLAYERS.add(player);

  if (typeof window === 'undefined' || typeof document === 'undefined') return;
  const win = window as unknown as { __lupineGlobalDropInstalled?: boolean };
  if (windowDropInstalled || win.__lupineGlobalDropInstalled) return;
  windowDropInstalled = true;
  win.__lupineGlobalDropInstalled = true;

  window.addEventListener('dragenter', (e: DragEvent) => {
    if (!hasDraggedFiles(e)) return;
    e.preventDefault();
    globalDragDepth += 1;
    showGlobalDropOverlay();
  });

  window.addEventListener('dragover', (e: DragEvent) => {
    if (!hasDraggedFiles(e)) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy';
    if (globalDragDepth <= 0) globalDragDepth = 1;
    showGlobalDropOverlay();
  });

  window.addEventListener('dragleave', (e: DragEvent) => {
    if (globalDragDepth <= 0 && !hasDraggedFiles(e)) return;
    globalDragDepth = Math.max(0, globalDragDepth - 1);
    const outOfBounds =
      e.relatedTarget == null ||
      e.clientX <= 0 ||
      e.clientY <= 0 ||
      e.clientX >= window.innerWidth ||
      e.clientY >= window.innerHeight;
    if (outOfBounds || globalDragDepth === 0) hideGlobalDropOverlay();
  });

  window.addEventListener('drop', () => hideGlobalDropOverlay(), true);

  window.addEventListener('drop', (e: DragEvent) => {
    if (!hasDraggedFiles(e) && !(e.dataTransfer?.files && e.dataTransfer.files.length > 0)) return;
    e.preventDefault();
    e.stopPropagation();
    hideGlobalDropOverlay();
    const file = e.dataTransfer?.files?.[0];
    if (!file) return;
    if (file.size > MAX_BROWSER_DROP_BYTES) {
      activeDropPlayer?.hostEvent?.('openDroppedFileError', { name: file.name, error: DROP_CAP_ERROR_MSG });
      return;
    }
    file
      .arrayBuffer()
      .then((buf) => {
        const bytes = new Uint8Array(buf);
        activeDropPlayer?.hostEvent?.('openDroppedFile', {
          name: file.name,
          size: bytes.byteLength,
          b64: encodeBase64Bytes(bytes),
        });
      })
      .catch((err) => {
        activeDropPlayer?.hostEvent?.('openDroppedFileError', {
          name: file.name,
          error: err instanceof Error ? err.message : 'Failed to read dropped file',
        });
      });
  });

  window.addEventListener('dragend', hideGlobalDropOverlay);
  window.addEventListener('blur', hideGlobalDropOverlay);
}

function sceneIdentityKey(scene: LupiSceneProp | null): string {
  if (!scene) return 'none';
  switch (scene.kind) {
    case 'preset_lptraj':
      return `preset:${scene.preset_id}:${scene.url}:${scene.initial_sha256 || ''}`;
    case 'inline_lptraj_b64':
      return `inline:${scene.initial_sha256 || ''}:${scene.b64.length}:${scene.b64.slice(0, 32)}`;
    case 'metal_unit_cell':
      return [
        'metal', scene.symbol, scene.atomic_number, scene.structure,
        scene.a0_angstrom, Boolean(scene.is_afm_b2),
        scene.c11_fp64_gpa, scene.c12_fp64_gpa, scene.c44_fp64_gpa,
        scene.cprime_fp64_gpa, scene.cprime_fp32_gpa, scene.cprime_dft_r2scan_gpa ?? 'na',
        scene.born_stable_fp64, scene.born_stable_fp32,
      ].join(':');
    case 'dimer':
      return `dimer:${scene.atomic_number}:${scene.sigma_angstrom}:${scene.separations_sigma?.length ?? 0}`;
    case 'redacted_invariant':
      return `redacted:${scene.comparison_id || ''}:${scene.initial_sha256 || ''}:${scene.system_formula || ''}`;
  }
}

function expectedSceneSha256(scene: LupiSceneProp | null): string | undefined {
  if (!scene) return undefined;
  if ('initial_sha256' in scene && typeof scene.initial_sha256 === 'string' && scene.initial_sha256.trim()) {
    return scene.initial_sha256.trim();
  }
  return undefined;
}

function sceneTitleString(scene: LupiSceneProp | null): string {
  if (!scene) return 'Lupine 4D Observatory';
  if ('system_formula' in scene && scene.system_formula) return `Lupine · ${scene.system_formula}`;
  if (scene.kind === 'metal_unit_cell') return `Lupine · ${scene.symbol} (${scene.structure.toUpperCase()})`;
  if (scene.kind === 'preset_lptraj') return `Lupine · ${scene.preset_id}`;
  return 'Lupine 4D Observatory';
}

function drawCornerTicks(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  len = 4,
): void {
  ctx.save();
  ctx.strokeStyle = 'rgba(242, 244, 247, 0.48)';
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(x, y + len); ctx.lineTo(x, y); ctx.lineTo(x + len, y);
  ctx.moveTo(x + w - len, y); ctx.lineTo(x + w, y); ctx.lineTo(x + w, y + len);
  ctx.moveTo(x, y + h - len); ctx.lineTo(x, y + h); ctx.lineTo(x + len, y + h);
  ctx.moveTo(x + w - len, y + h); ctx.lineTo(x + w, y + h); ctx.lineTo(x + w, y + h - len);
  ctx.stroke();
  ctx.restore();
}

function drawRoundedPill(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  _r: number,
  fill: string,
  stroke: string,
): void {
  ctx.beginPath();
  ctx.rect(x, y, w, h);
  ctx.fillStyle = fill;
  ctx.fill();
  ctx.strokeStyle = stroke;
  ctx.lineWidth = 1;
  ctx.stroke();
}

function toneColors(tone: HudCallout['tone']): { bg: string; border: string; text: string; dot: string } {
  switch (tone) {
    case 'aqua':
      return { bg: 'rgba(11, 19, 27, 0.92)', border: 'rgba(107, 196, 232, 0.58)', text: '#eaf4fb', dot: PALETTE.AQUA_HEX };
    case 'apricot':
      return { bg: 'rgba(24, 18, 14, 0.92)', border: 'rgba(229, 138, 84, 0.62)', text: '#fdf0e6', dot: PALETTE.APRICOT_HEX };
    case 'rust':
      return { bg: 'rgba(34, 14, 11, 0.94)', border: 'rgba(182, 58, 34, 0.82)', text: '#fde2dc', dot: '#d94e34' };
    case 'lime':
      return { bg: 'rgba(16, 22, 30, 0.92)', border: 'rgba(230, 200, 117, 0.58)', text: '#fbf5e4', dot: PALETTE.LIME_HEX };
    default:
      return { bg: 'rgba(11, 19, 27, 0.90)', border: 'rgba(151, 164, 181, 0.38)', text: '#d6dde6', dot: '#7f8fa3' };
  }
}

function drawRdfOverlayCard(
  ctx: CanvasRenderingContext2D,
  rdf: RdfResult,
  x: number,
  y: number,
  w: number,
  h: number,
): void {
  ctx.save();
  drawRoundedPill(ctx, x, y, w, h, 0, 'rgba(11, 19, 27, 0.93)', 'rgba(151, 164, 181, 0.38)');
  drawCornerTicks(ctx, x, y, w, h, 4);

  ctx.font = '600 10px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace';
  ctx.textBaseline = 'alphabetic';
  ctx.textAlign = 'left';
  ctx.fillStyle = '#f2f4f7';
  ctx.fillText('LIVE g(r) RDF', x + 9, y + 14);

  ctx.font = '500 9.5px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace';
  ctx.textAlign = 'right';
  ctx.fillStyle = '#6bc4e8';
  const peakTxt = rdf.firstPeakRA > 0 ? `r₁=${rdf.firstPeakRA.toFixed(2)}Å` : `r_min=${rdf.rMinA.toFixed(2)}Å`;
  ctx.fillText(peakTxt, x + w - 9, y + 14);

  const px0 = x + 10;
  const py0 = y + 20;
  const pw = w - 20;
  const ph = h - 35;
  const yBot = py0 + ph;
  const gCap = Math.max(1.8, rdf.maxG * 1.08);
  const xOfR = (r: number) => px0 + Math.max(0, Math.min(1, r / rdf.rMaxA)) * pw;
  const yOfG = (g: number) => yBot - Math.max(0, Math.min(1, g / gCap)) * ph;

  // g = 1 bulk asymptote line
  if (gCap >= 1.0) {
    const gy1 = yOfG(1.0);
    ctx.strokeStyle = 'rgba(177, 202, 199, 0.25)';
    ctx.setLineDash([3, 3]);
    ctx.beginPath();
    ctx.moveTo(px0, gy1);
    ctx.lineTo(px0 + pw, gy1);
    ctx.stroke();
    ctx.setLineDash([]);
  }

  // ZBL nuclear-overlap floor (1.75 Å), r_min, & covalent shell vertical markers
  const drawVMark = (rVal: number, color: string, dashed: boolean) => {
    if (!(rVal > 0 && rVal < rdf.rMaxA)) return;
    const vx = xOfR(rVal);
    ctx.strokeStyle = color;
    ctx.lineWidth = 1;
    if (dashed) ctx.setLineDash([2.5, 2.5]);
    ctx.beginPath();
    ctx.moveTo(vx, py0);
    ctx.lineTo(vx, yBot);
    ctx.stroke();
    ctx.setLineDash([]);
  };

  drawVMark(rdf.zblFloorA, 'rgba(239, 91, 42, 0.78)', true);
  drawVMark(rdf.covalentShellA, 'rgba(221, 246, 167, 0.48)', true);
  if (rdf.rMinA > 0) drawVMark(rdf.rMinA, 'rgba(255, 177, 111, 0.86)', false);

  // Filled AQUA g(r) curve
  const n = rdf.rCentersA.length;
  if (n > 1) {
    ctx.beginPath();
    ctx.moveTo(px0, yBot);
    for (let i = 0; i < n; i++) {
      ctx.lineTo(xOfR(rdf.rCentersA[i]), yOfG(rdf.gTotal[i]));
    }
    ctx.lineTo(xOfR(rdf.rCentersA[n - 1]), yBot);
    ctx.closePath();
    ctx.fillStyle = 'rgba(107, 196, 232, 0.18)';
    ctx.fill();

    ctx.beginPath();
    for (let i = 0; i < n; i++) {
      const cx = xOfR(rdf.rCentersA[i]);
      const cy = yOfG(rdf.gTotal[i]);
      if (i === 0) ctx.moveTo(cx, cy);
      else ctx.lineTo(cx, cy);
    }
    ctx.strokeStyle = '#6bc4e8';
    ctx.lineWidth = 1.5;
    ctx.stroke();
  }

  // Bottom axis & legend ticks
  ctx.strokeStyle = 'rgba(151, 164, 181, 0.32)';
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(px0, yBot);
  ctx.lineTo(px0 + pw, yBot);
  ctx.stroke();

  ctx.font = '500 9px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace';
  ctx.fillStyle = '#97a4b5';
  ctx.textAlign = 'left';
  ctx.fillText('0Å', px0, y + h - 4);
  ctx.fillStyle = '#d9583f';
  ctx.textAlign = 'center';
  ctx.fillText('ZBL', xOfR(rdf.zblFloorA), y + h - 4);
  ctx.fillStyle = '#e58a54';
  if (rdf.rMinA > 0) {
    const rMinTxt = `r_min ${rdf.rMinA.toFixed(2)}`;
    ctx.textAlign = 'right';
    ctx.fillText(rMinTxt, px0 + pw, y + h - 4);
  } else {
    ctx.textAlign = 'right';
    ctx.fillText(`${rdf.rMaxA.toFixed(1)}Å`, px0 + pw, y + h - 4);
  }
  ctx.restore();
}

function drawPairSparklineCard(
  ctx: CanvasRenderingContext2D,
  series: PairTrajectorySeries,
  currentStep: number,
  currentDistA: number,
  x: number,
  y: number,
  w: number,
  h: number,
): void {
  ctx.save();
  drawRoundedPill(ctx, x, y, w, h, 0, 'rgba(11, 19, 27, 0.92)', 'rgba(230, 200, 117, 0.45)');
  drawCornerTicks(ctx, x, y, w, h, 4);
  ctx.font = '600 10px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace';
  ctx.textBaseline = 'alphabetic';
  ctx.textAlign = 'left';
  ctx.fillStyle = '#e6c875';
  ctx.fillText(`r(#${series.i},#${series.j})(t)`, x + 9, y + 13);
  ctx.textAlign = 'right';
  ctx.fillStyle = '#f2f4f7';
  ctx.fillText(`${currentDistA.toFixed(3)} Å`, x + w - 9, y + 13);

  const px0 = x + 9, py0 = y + 18, pw = w - 18, ph = h - 27;
  const minS = series.steps[0];
  const spanS = Math.max(1e-6, series.steps[series.steps.length - 1] - minS);
  const lo = Math.min(series.minA, currentDistA) - 0.04;
  const hi = Math.max(series.maxA, currentDistA) + 0.04;
  const spanV = Math.max(1e-4, hi - lo);

  ctx.beginPath();
  for (let k = 0; k < series.steps.length; k++) {
    const sx = px0 + ((series.steps[k] - minS) / spanS) * pw;
    const sy = py0 + ph - ((series.values[k] - lo) / spanV) * ph;
    if (k === 0) ctx.moveTo(sx, sy);
    else ctx.lineTo(sx, sy);
  }
  ctx.strokeStyle = '#6bc4e8';
  ctx.lineWidth = 1.4;
  ctx.stroke();

  const curX = px0 + Math.max(0, Math.min(1, (currentStep - minS) / spanS)) * pw;
  const curY = py0 + ph - Math.max(0, Math.min(1, (currentDistA - lo) / spanV)) * ph;
  ctx.beginPath();
  ctx.arc(curX, curY, 3.0, 0, Math.PI * 2);
  ctx.fillStyle = '#e6c875';
  ctx.fill();
  ctx.restore();
}

export function createLupiStageInstance(
  ctx: NshComponentContext,
  hostPlayer?: NshPlayer,
): NshComponentInstance {
  const container = document.createElement('div');
  container.style.cssText =
    'position:relative;width:100%;height:100%;overflow:hidden;background:#0b131b;touch-action:none;user-select:none;';
  container.setAttribute('data-lupi-stage', 'webgl2');

  const glCanvas = document.createElement('canvas');
  glCanvas.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;display:block;';
  container.appendChild(glCanvas);

  const hudCanvas = document.createElement('canvas');
  hudCanvas.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;display:block;pointer-events:none;';
  container.appendChild(hudCanvas);

  // ─── Compact Top Observatory Quick-Pill Bar & Live i-PI Cockpit DOM ──────
  const quickBar = document.createElement('div');
  quickBar.setAttribute('data-lupi-observatory-bar', '1');
  quickBar.setAttribute('role', 'group');
  quickBar.setAttribute('aria-label', 'Structure display and export');
  const toolsStyle = document.createElement('style');
  toolsStyle.textContent = `
    [data-lupi-observatory-bar] button:hover { border-color: #6bc4e8 !important; color: white !important; }
    [data-lupi-observatory-bar] :focus-visible { outline: 2px solid #e6c875; outline-offset: 1px; }
    [data-lupi-observatory-bar] button[aria-pressed="true"] { box-shadow: inset 0 -2px 0 #6bc4e8; }
    [data-lupi-observatory-bar] button:disabled { opacity: .55; cursor: default !important; }
  `;
  container.appendChild(toolsStyle);
  quickBar.style.cssText =
    'position:absolute;top:7px;left:10px;right:10px;z-index:4;display:flex;flex-wrap:wrap;align-items:center;gap:4px;box-sizing:border-box;pointer-events:none;font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;';
  container.appendChild(quickBar);

  const ipiCard = document.createElement('div');
  ipiCard.setAttribute('data-lupi-ipi-cockpit', '1');
  ipiCard.style.cssText =
    'position:absolute;right:10px;bottom:38px;z-index:5;display:none;flex-direction:column;gap:5px;padding:7px 9px;border-radius:0;background:rgba(11,19,27,0.94);border:1px solid rgba(107,196,232,0.55);color:#f2f4f7;pointer-events:auto;font-family:system-ui,-apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;max-width:340px;';
  container.appendChild(ipiCard);

  const stopDomEvent = (e: Event) => e.stopPropagation();
  for (const evName of ['pointerdown', 'pointermove', 'pointerup', 'wheel', 'click', 'dblclick']) {
    ipiCard.addEventListener(evName, stopDomEvent);
  }

  let destroyed = false;
  let fallbackEmitted = false;
  const emitFallbackOnce = () => {
    if (destroyed || fallbackEmitted) return;
    fallbackEmitted = true;
    queueMicrotask(() => {
      if (!destroyed) ctx.emit('fallbackNeeded', { reason: 'webgl2_unavailable' });
    });
  };

  const forceNoWebgl2 = Boolean(
    (globalThis as unknown as { __LUPI_STAGE_FORCE_NO_WEBGL2__?: boolean }).__LUPI_STAGE_FORCE_NO_WEBGL2__,
  );
  let gl: WebGL2RenderingContext | null = null;
  let pipeline: LupiGlPipeline | null = null;

  if (!forceNoWebgl2) {
    try {
      gl = glCanvas.getContext('webgl2', {
        alpha: false,
        antialias: true,
        depth: true,
        stencil: false,
        powerPreference: 'high-performance',
        preserveDrawingBuffer: true,
      });
      if (gl) pipeline = new LupiGlPipeline(gl);
    } catch {
      gl = null;
      pipeline = null;
    }
  }

  if (!gl || !pipeline) emitFallbackOnce();

  const hudCtx = hudCanvas.getContext('2d');
  const camera = new QuaternionCamera();
  const webmRecorder = new WebmStageRecorder();

  let currentScene: LupiSceneProp | null = null;
  let currentSceneKey = 'none';
  let propState: LupiStateProp = { ...DEFAULT_STAGE_STATE };
  let localOverrides: Partial<LupiStateProp> = {};
  let currentState: LupiStateProp = { ...DEFAULT_STAGE_STATE };

  let activeTraj: Lpt1Trajectory | null = null;
  let promotedTraj: Lpt1Trajectory | null = null;
  let builtScene: BuiltStageScene | null = null;
  let gpuDirty = true;
  let needsInitialFit = true;
  let lastCameraPreset: CameraPresetName = currentState.camera_preset;
  let lastCameraNonce = currentState.camera_nonce;

  let hoverAtom = -1;
  let dragDropActive = false;
  let statusBanner: { text: string; tone: HudCallout['tone'] } | null = null;
  let onSiteWs: WebSocket | null = null;
  let onSiteEndpoint = '';
  let ipiTelemetry: IpiTelemetryMessage | null = null;

  let cssWidth = 0;
  let cssHeight = 0;
  let dpr = 1;

  const recomputeEffectiveState = (): LupiStateProp => {
    currentState = { ...propState, ...localOverrides };
    return currentState;
  };

  const measureViewport = (): boolean => {
    const rect = container.getBoundingClientRect();
    const w = Math.max(1, Math.round(rect.width || container.clientWidth || 640));
    const h = Math.max(1, Math.round(rect.height || container.clientHeight || 400));
    const nextDpr = Math.min(2.0, Math.max(1.0, typeof window !== 'undefined' ? (window.devicePixelRatio || 1) : 1));
    if (w === cssWidth && h === cssHeight && nextDpr === dpr) return false;
    cssWidth = w;
    cssHeight = h;
    dpr = nextDpr;
    const pw = Math.max(1, Math.round(w * dpr));
    const ph = Math.max(1, Math.round(h * dpr));
    if (glCanvas.width !== pw || glCanvas.height !== ph) {
      glCanvas.width = pw;
      glCanvas.height = ph;
    }
    if (hudCanvas.width !== pw || hudCanvas.height !== ph) {
      hudCanvas.width = pw;
      hudCanvas.height = ph;
    }
    return true;
  };

  const activePaneAspect = (): number => {
    const w = Math.max(1, cssWidth || 640);
    const h = Math.max(1, cssHeight || 400);
    return currentState.mode === 'split_lockstep' ? (w * 0.5) / h : w / h;
  };

  const computeClipUniforms = (): ClipSliceUniforms => {
    const hkl = currentState.clip_hkl ?? 'off';
    if (hkl === 'off' || !builtScene) {
      return { enabled: false, normalWorld: [0, 0, 1], offsetWorld: 0, slabThickness: 0, capCrossSection: true };
    }
    const normal = computeHklPlaneNormal(builtScene.triclinicCell ?? null, hkl);
    if (!normal) {
      return { enabled: false, normalWorld: [0, 0, 1], offsetWorld: 0, slabThickness: 0, capCrossSection: true };
    }
    const b = builtScene.bounds;
    let minP = Infinity;
    let maxP = -Infinity;
    for (const bx of [b.min[0], b.max[0]]) {
      for (const by of [b.min[1], b.max[1]]) {
        for (const bz of [b.min[2], b.max[2]]) {
          const p = bx * normal[0] + by * normal[1] + bz * normal[2];
          if (p < minP) minP = p;
          if (p > maxP) maxP = p;
        }
      }
    }
    const mid = (minP + maxP) * 0.5;
    const half = Math.max(0.5, (maxP - minP) * 0.5);
    const offFrac = Math.max(-1, Math.min(1, currentState.clip_offset ?? 0));
    return {
      enabled: true,
      normalWorld: normal,
      offsetWorld: mid + offFrac * half,
      slabThickness: Math.max(0, currentState.clip_slab ?? 0),
      capCrossSection: true,
    };
  };

  // ─── Quick-Pill Bar & i-PI Cockpit UI Builders ───────────────────────────

  const pillCss = (active: boolean, accent: 'aqua' | 'apricot' | 'rust' = 'aqua') => {
    const border = active
      ? (accent === 'rust' ? 'rgba(182,58,34,0.92)' : accent === 'apricot' ? 'rgba(229,138,84,0.86)' : 'rgba(107,196,232,0.88)')
      : 'rgba(151,164,181,0.34)';
    const bg = active
      ? (accent === 'rust' ? 'rgba(92,24,14,0.92)' : accent === 'apricot' ? 'rgba(64,38,18,0.90)' : 'rgba(29,59,114,0.84)')
      : 'rgba(11,19,27,0.88)';
    const col = active ? '#f2f4f7' : '#b9c5d3';
    return `pointer-events:auto;cursor:pointer;height:24px;max-width:100%;box-sizing:border-box;padding:0 7px;border-radius:0;border:1px solid ${border};background:${bg};color:${col};font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;font-size:10px;font-weight:600;letter-spacing:0.03em;line-height:19px;display:inline-flex;align-items:center;gap:4px;white-space:nowrap;`;
  };

  let syncQuickBarUi = () => {};

  const applyLocalOverride = (patch: Partial<LupiStateProp>, rebuild = true) => {
    localOverrides = { ...localOverrides, ...patch };
    recomputeEffectiveState();
    syncQuickBarUi();
    if (rebuild) rebuildStageGeometry(false);
    ctx.emit('observatory_state', {
      colormap_mode: currentState.colormap_mode,
      supercell_mode: currentState.supercell_mode,
      clip_hkl: currentState.clip_hkl,
      clip_offset: currentState.clip_offset,
      clip_slab: currentState.clip_slab,
      bulk_filter: currentState.bulk_filter,
      isosurface_mode: currentState.isosurface_mode,
      isosurface_level: currentState.isosurface_level,
      show_rdf: currentState.show_rdf,
      measured_atoms: currentState.measured_atoms,
    });
    demand.requestRender();
  };

  const makeQuickBtn = (title: string, onClick: () => void): HTMLButtonElement => {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.title = title;
    btn.setAttribute('aria-description', title);
    for (const evName of ['pointerdown', 'pointerup', 'dblclick']) {
      btn.addEventListener(evName, stopDomEvent);
    }
    btn.addEventListener('click', (e) => {
      e.stopPropagation();
      onClick();
    });
    quickBar.appendChild(btn);
    return btn;
  };

  const btnColormap = makeQuickBtn('Cycle 8 scientific colormaps', () => {
    const cur = currentState.colormap_mode ?? 'species';
    const next = COLORMAP_MODES[(COLORMAP_MODES.indexOf(cur) + 1) % COLORMAP_MODES.length];
    applyLocalOverride({ colormap_mode: next });
  });

  const btnSupercell = makeQuickBtn('Cycle periodic supercell (1x1x1 / +Ghost 3.2Å / 2x2x2)', () => {
    const cur = currentState.supercell_mode ?? '1x1x1';
    const next = SUPERCELL_MODES[(SUPERCELL_MODES.indexOf(cur) + 1) % SUPERCELL_MODES.length];
    applyLocalOverride({ supercell_mode: next });
    if (builtScene) {
      measureViewport();
      camera.applyPreset('fit', builtScene.bounds, activePaneAspect(), false);
    }
  });

  const btnSlice = makeQuickBtn('Cycle analytic [hkl] crystallographic cross-section plane', () => {
    const cur = currentState.clip_hkl ?? 'off';
    const next = CLIP_HKL_MODES[(CLIP_HKL_MODES.indexOf(cur) + 1) % CLIP_HKL_MODES.length];
    applyLocalOverride({ clip_hkl: next }, false);
  });

  const sliceSlider = document.createElement('input');
  sliceSlider.type = 'range';
  sliceSlider.min = '-0.92';
  sliceSlider.max = '0.92';
  sliceSlider.step = '0.04';
  sliceSlider.value = '0';
  sliceSlider.title = '[hkl] slice plane offset';
  sliceSlider.setAttribute('aria-label', sliceSlider.title);
  sliceSlider.style.cssText =
    'pointer-events:auto;width:52px;height:16px;margin:0 2px;accent-color:#6bc4e8;cursor:ew-resize;display:none;';
  for (const evName of ['pointerdown', 'pointermove', 'pointerup', 'click']) {
    sliceSlider.addEventListener(evName, stopDomEvent);
  }
  sliceSlider.addEventListener('input', () => {
    const val = Number(sliceSlider.value);
    if (Number.isFinite(val)) applyLocalOverride({ clip_offset: val }, false);
  });
  quickBar.appendChild(sliceSlider);

  const btnBulk = makeQuickBtn('Toggle X-Ray Bulk (0.09 alpha) / Defect Pocket isolation', () => {
    const cur = currentState.bulk_filter ?? 'all';
    const next = BULK_FILTER_MODES[(BULK_FILTER_MODES.indexOf(cur) + 1) % BULK_FILTER_MODES.length];
    applyLocalOverride({ bulk_filter: next });
  });

  const btnIso = makeQuickBtn('Cycle 3D Marching-Tetrahedra volumetric isosurface', () => {
    const cur = currentState.isosurface_mode ?? 'off';
    const next = ISOSURFACE_MODES[(ISOSURFACE_MODES.indexOf(cur) + 1) % ISOSURFACE_MODES.length];
    applyLocalOverride({ isosurface_mode: next });
  });

  const btnRdf = makeQuickBtn('Toggle live radial distribution function g(r)', () => {
    applyLocalOverride({ show_rdf: !(currentState.show_rdf ?? false) });
  });

  const drawScenePassesAtSize = (targetW: number, targetH: number) => {
    if (!pipeline || !builtScene) return;
    pipeline.setClipSlice(computeClipUniforms());
    const selAtom = currentState.selected_atom !== null && currentState.selected_atom >= 0
      ? currentState.selected_atom
      : -1;
    if (currentState.mode === 'split_lockstep' && builtScene.secondary) {
      const leftW = Math.max(1, Math.floor(targetW * 0.5));
      const rightW = Math.max(1, targetW - leftW);
      camera.updateMatrices(leftW / Math.max(1, targetH));
      pipeline.drawViewportPass(pipeline.secondaryLayer, 0, 0, leftW, targetH, camera.viewMatrix, camera.projMatrix, selAtom, hoverAtom);
      camera.updateMatrices(rightW / Math.max(1, targetH));
      pipeline.drawViewportPass(pipeline.primaryLayer, leftW, 0, rightW, targetH, camera.viewMatrix, camera.projMatrix, selAtom, hoverAtom);
    } else {
      camera.updateMatrices(targetW / Math.max(1, targetH));
      pipeline.drawViewportPass(pipeline.primaryLayer, 0, 0, targetW, targetH, camera.viewMatrix, camera.projMatrix, selAtom, hoverAtom);
    }
  };

  const triggerPublicationPng = (scale: 2 | 4 = 4) => {
    if (!pipeline || !builtScene) return;
    measureViewport();
    const baseW = Math.max(320, cssWidth || 640);
    const baseH = Math.max(240, cssHeight || 400);
    const fovRad = (camera.fovDeg * Math.PI) / 180;
    const angstromsPerPixel = (2 * camera.distance * Math.tan(fovRad * 0.5)) / Math.max(1, baseH);
    const sha = expectedSceneSha256(currentScene) || currentState.structure_sha256 || (promotedTraj ?? activeTraj)?.initShaHex24 || '';
    const cbSpec: ColorbarSpec | null = builtScene.colorbar ?? null;
    const cbArg = cbSpec
      ? {
          ...cbSpec,
          x: Math.max(12, baseW - 196),
          y: 16,
          width: 180,
          height: 72,
        }
      : null;

    camera.updateMatrices(activePaneAspect());
    downloadPublicationPng({
      renderer: pipeline,
      baseWidth: baseW,
      baseHeight: baseH,
      scale,
      transparent: false,
      cellVectors: builtScene.frameExport?.cell ?? null,
      viewMatrix: new Float32Array(camera.viewMatrix),
      angstromsPerPixel,
      title: sceneTitleString(currentScene),
      sha256: sha,
      colorbar: cbArg,
      drawSceneAtSize: (w, h) => drawScenePassesAtSize(w, h),
    }).catch(() => {
      statusBanner = { text: 'PNG EXPORT FAILED IN CURRENT CONTEXT', tone: 'rust' };
      demand.requestRender();
    });
  };

  const btnPng = makeQuickBtn('Download 4× supersampled publication PNG with triad & Å scale bar', () => {
    triggerPublicationPng(4);
  });

  const btnWebm = makeQuickBtn('Record / stop 60 fps WebM stage video', () => {
    if (webmRecorder.isRecording) {
      webmRecorder.stopAndDownload().then(() => {
        statusBanner = { text: 'WEBM SAVED', tone: 'aqua' };
      }).catch(() => {
        statusBanner = { text: 'WEBM EXPORT FAILED', tone: 'rust' };
      }).finally(() => {
        syncQuickBarUi();
        demand.requestRender();
      });
    } else {
      try {
        webmRecorder.start(glCanvas, hudCanvas, 60);
        statusBanner = { text: 'RECORDING · SELECT STOP WEBM TO SAVE', tone: 'apricot' };
      } catch {
        statusBanner = { text: 'WEBM RECORDER UNAVAILABLE IN THIS BROWSER', tone: 'rust' };
      }
      syncQuickBarUi();
      demand.requestRender();
    }
  });

  const computePocketExportIndices = (): number[] | null => {
    const fe = builtScene?.frameExport;
    if (!fe) return null;
    const n = fe.atomicNumbers.length;
    if (currentState.bulk_filter === 'defect_pocket_only' && fe.defectPocketIndices.length > 0) {
      return fe.defectPocketIndices;
    }
    if (currentState.selected_atom !== null && currentState.selected_atom >= 0 && currentState.selected_atom < n) {
      const c = currentState.selected_atom;
      const tc = builtScene?.triclinicCell ?? null;
      const cx = fe.positions[3 * c], cy = fe.positions[3 * c + 1], cz = fe.positions[3 * c + 2];
      const pocket: number[] = [];
      for (let i = 0; i < n; i++) {
        const d = micDelta(tc, cx, cy, cz, fe.positions[3 * i], fe.positions[3 * i + 1], fe.positions[3 * i + 2]).distA;
        if (d <= 5.5) pocket.push(i);
      }
      if (pocket.length > 0 && pocket.length < n) return pocket;
    }
    return null;
  };

  const btnExtxyz = makeQuickBtn('Export current frame or selected 5.5 Å defect pocket as ASE .extxyz', () => {
    const fe = builtScene?.frameExport;
    if (!fe) return;
    const sha = expectedSceneSha256(currentScene) || currentState.structure_sha256 || (promotedTraj ?? activeTraj)?.initShaHex24 || '';
    const formula = currentScene && 'system_formula' in currentScene ? currentScene.system_formula : undefined;
    const includeIndices = computePocketExportIndices();
    downloadFrameStructure({
      format: 'extxyz',
      atomicNumbers: fe.atomicNumbers,
      positions: fe.positions,
      cell: fe.cell,
      pbc: fe.pbc,
      step: fe.step,
      formula,
      sha256: sha,
      includeIndices,
    });
    statusBanner = {
      text: includeIndices ? `EXPORTED ${includeIndices.length}-ATOM POCKET .EXTXYZ` : `EXPORTED ${fe.atomicNumbers.length}-ATOM FRAME .EXTXYZ`,
      tone: 'aqua',
    };
    demand.requestRender();
  });

  const btnClearTuple = makeQuickBtn('Clear Shift+Click multi-atom measurement tuple', () => {
    applyLocalOverride({ measured_atoms: [] });
    const payload: MeasureAtomsPayload = { indices: [], atoms: [], distance_a: null, angle_deg: null, dihedral_deg: null };
    ctx.emit('measure_atoms', payload);
  });

  syncQuickBarUi = () => {
    const cm = currentState.colormap_mode ?? 'species';
    const sc = currentState.supercell_mode ?? '1x1x1';
    const hk = currentState.clip_hkl ?? 'off';
    const bf = currentState.bulk_filter ?? 'all';
    const iso = currentState.isosurface_mode ?? 'off';
    const rdfOn = Boolean(currentState.show_rdf);
    const tupleLen = currentState.measured_atoms?.length ?? 0;

    btnColormap.style.cssText = pillCss(cm !== 'species');
    btnColormap.textContent = `Color: ${COLORMAP_LABELS[cm]}`;

    btnSupercell.style.cssText = pillCss(sc !== '1x1x1');
    btnSupercell.textContent = `Cell: ${SUPERCELL_LABELS[sc]}`;

    btnSlice.style.cssText = pillCss(hk !== 'off');
    btnSlice.textContent = `Slice: ${CLIP_HKL_LABELS[hk]}`;
    sliceSlider.style.display = hk !== 'off' ? 'inline-block' : 'none';
    sliceSlider.value = String(currentState.clip_offset ?? 0);

    btnBulk.style.cssText = pillCss(bf !== 'all', bf === 'xray_bulk' ? 'aqua' : 'apricot');
    btnBulk.textContent = `Bulk: ${BULK_FILTER_LABELS[bf]}`;

    btnIso.style.cssText = pillCss(iso !== 'off', iso === 'calm_envelope' ? 'apricot' : 'aqua');
    btnIso.textContent = `Iso: ${ISOSURFACE_LABELS[iso]}`;

    btnRdf.setAttribute('aria-pressed', String(rdfOn));
    btnRdf.style.cssText = pillCss(rdfOn);
    btnRdf.textContent = 'g(r)';

    btnPng.style.cssText = pillCss(false);
    btnPng.textContent = '4× PNG';

    btnWebm.setAttribute('aria-pressed', String(webmRecorder.isRecording));
    btnWebm.style.cssText = pillCss(webmRecorder.isRecording, 'rust');
    btnWebm.textContent = webmRecorder.isRecording ? '● Stop WebM' : 'WebM Rec';

    btnExtxyz.style.cssText = pillCss(false);
    btnExtxyz.textContent = '.extxyz';
    btnExtxyz.disabled = !builtScene?.frameExport;

    btnClearTuple.style.cssText = pillCss(true, 'apricot');
    btnClearTuple.style.display = tupleLen > 0 ? 'inline-flex' : 'none';
    btnClearTuple.textContent = `×Tuple (${tupleLen})`;
  };
  syncQuickBarUi();

  // ─── Live Loopback i-PI Pre-Commit Steering Cockpit ──────────────────────

  const sendIpiControl = (action: IpiControlAction, extra?: Partial<IpiControlMessage>): boolean => {
    if (!onSiteWs || onSiteWs.readyState !== 1) return false;
    const msg: IpiControlMessage = {
      type: 'ipi_control',
      action,
      ...extra,
    };
    try {
      onSiteWs.send(JSON.stringify(msg));
      return true;
    } catch {
      return false;
    }
  };

  const renderIpiCockpitDom = () => {
    if (!ipiTelemetry) {
      ipiCard.style.display = 'none';
      return;
    }
    ipiCard.style.display = 'flex';
    ipiCard.textContent = '';

    const hdr = document.createElement('div');
    hdr.style.cssText = 'display:flex;align-items:center;justify-content:space-between;gap:8px;';

    const title = document.createElement('span');
    title.textContent = 'i-PI PRE-COMMIT COCKPIT';
    title.style.cssText = 'font-size:10px;font-weight:700;letter-spacing:0.07em;color:#6bc4e8;';

    const routeBadge = document.createElement('span');
    const rb = ipiTelemetry.routed_backend;
    const rbLabel = rb === 'certified_fp64' ? 'CERTIFIED FP64' : rb === 'zbl_shield' ? 'ZBL SHIELD' : 'FAST EVAL';
    const rbBg = rb === 'zbl_shield' ? 'rgba(182,58,34,0.72)' : rb === 'certified_fp64' ? 'rgba(229,138,84,0.28)' : 'rgba(29,59,114,0.68)';
    const rbCol = rb === 'zbl_shield' ? '#fde2dc' : rb === 'certified_fp64' ? '#e58a54' : '#e6c875';
    routeBadge.textContent = `${ipiTelemetry.paused ? 'PAUSED · ' : ''}${rbLabel}`;
    routeBadge.style.cssText = `padding:1px 6px;border-radius:0;border:1px solid rgba(151,164,181,0.34);background:${rbBg};color:${rbCol};font-size:9.5px;font-weight:700;font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;`;

    hdr.append(title, routeBadge);

    const stats = document.createElement('div');
    stats.style.cssText = 'font-size:10.5px;color:#d9eee8;font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;';
    stats.textContent =
      `step ${ipiTelemetry.step} · γ=${ipiTelemetry.calm_max_gamma.toFixed(2)}/${ipiTelemetry.tau_refuse.toFixed(1)} · r_min=${ipiTelemetry.r_min_a.toFixed(2)}Å · saved=${ipiTelemetry.relabel_snapshots_saved}`;

    const btnRow = document.createElement('div');
    btnRow.style.cssText = 'display:flex;flex-wrap:wrap;gap:4px;';

    const addCtrlBtn = (label: string, accent: 'aqua' | 'apricot' | 'rust', fn: () => void) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.textContent = label;
      b.style.cssText = pillCss(true, accent);
      b.addEventListener('click', (e) => {
        e.stopPropagation();
        fn();
      });
      btnRow.appendChild(b);
    };

    addCtrlBtn(ipiTelemetry.paused ? 'Resume' : 'Pause', ipiTelemetry.paused ? 'aqua' : 'apricot', () => {
      const nextPaused = !ipiTelemetry!.paused;
      sendIpiControl(nextPaused ? 'pause' : 'resume');
      ipiTelemetry = { ...ipiTelemetry!, paused: nextPaused };
      renderIpiCockpitDom();
    });

    addCtrlBtn('Step', 'aqua', () => {
      sendIpiControl('step_once');
    });

    addCtrlBtn('Force FP64', 'apricot', () => {
      sendIpiControl('force_certified_audit');
    });

    addCtrlBtn('Export OOD .extxyz', 'rust', () => {
      const extra: Partial<IpiControlMessage> = {};
      if (currentState.selected_atom !== null && currentState.selected_atom >= 0) {
        extra.center_atom = currentState.selected_atom;
        extra.radius_a = 5.5;
      }
      sendIpiControl('export_relabel_extxyz', extra);
    });

    ipiCard.append(hdr, stats, btnRow);
  };

  // ─── Geometry Rebuild & HUD Canvas Painting ──────────────────────────────

  const rebuildStageGeometry = (resetCameraIfNeeded: boolean) => {
    if (!pipeline) return;
    const trajToUse = promotedTraj ?? activeTraj;
    let built: BuiltStageScene | null = null;

    if (trajToUse) {
      const profile =
        currentScene && 'problem_profile' in currentScene ? currentScene.problem_profile : undefined;
      built = buildLpt1StageScene(trajToUse, profile, currentState);
    } else if (currentScene) {
      if (currentScene.kind === 'metal_unit_cell') {
        built = buildMetalUnitCellScene(currentScene, currentState);
      } else if (currentScene.kind === 'dimer') {
        built = buildDimerStageScene(currentScene, currentState);
      } else if (currentScene.kind === 'redacted_invariant') {
        built = buildRedactedInvariantScene(currentScene, currentState);
      }
    }

    builtScene = built;
    gpuDirty = true;

    if (built && (resetCameraIfNeeded || needsInitialFit)) {
      measureViewport();
      camera.applyPreset(currentState.camera_preset, built.bounds, activePaneAspect(), needsInitialFit);
      needsInitialFit = false;
    }
  };

  const drawHud = () => {
    if (!hudCtx || cssWidth <= 0 || cssHeight <= 0) return;
    hudCtx.save();
    hudCtx.setTransform(dpr, 0, 0, dpr, 0, 0);
    hudCtx.clearRect(0, 0, cssWidth, cssHeight);
    hudCtx.font = '600 11.5px system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
    hudCtx.textBaseline = 'middle';

    btnExtxyz.disabled = !builtScene?.frameExport;
    const barH = quickBar.offsetHeight || 24;
    const topSafeY = Math.max(34, barH + 12);
    const isSplit = currentState.mode === 'split_lockstep' && Boolean(builtScene?.secondary);
    const placedBoxes: Array<{ x: number; y: number; w: number; h: number }> = [];

    if (isSplit) {
      const midX = Math.floor(cssWidth * 0.5) + 0.5;
      hudCtx.beginPath();
      hudCtx.moveTo(midX, topSafeY - 4);
      hudCtx.lineTo(midX, cssHeight);
      hudCtx.strokeStyle = 'rgba(151, 164, 181, 0.36)';
      hudCtx.lineWidth = 1;
      hudCtx.stroke();

      const drawCornerPill = (x: number, y: number, label: string, tone: 'apricot' | 'aqua') => {
        const tc = toneColors(tone);
        const tw = hudCtx.measureText(label).width;
        const pw = Math.min(tw + 26, Math.floor(cssWidth / 2) - 24);
        if (pw < 42) return;
        const ph = 22;
        drawRoundedPill(hudCtx, x, y, pw, ph, 0, tc.bg, tc.border);
        hudCtx.fillStyle = tc.dot;
        hudCtx.fillRect(x + 8, y + ph * 0.5 - 3, 6, 6);
        hudCtx.fillStyle = tc.text;
        hudCtx.fillText(label, x + 19, y + ph * 0.5 + 0.5, pw - 24);
        placedBoxes.push({ x, y, w: pw, h: ph });
      };

      drawCornerPill(12, topSafeY, 'BASELINE (PASSIVE)', 'apricot');
      drawCornerPill(Math.floor(cssWidth * 0.5) + 12, topSafeY, 'WITH LUPINE (ACTIVE)', 'aqua');
    }

    // 1. Scientific 16-bin histogram colorbar card (top-right below quickBar)
    if (builtScene?.colorbar && cssWidth >= 300) {
      const cbW = Math.min(186, Math.max(142, Math.round(cssWidth * 0.25)));
      const cbH = 72;
      const cbX = cssWidth - cbW - 12;
      const cbY = topSafeY + (isSplit ? 29 : 2);
      drawColorbarHud(hudCtx, {
        ...builtScene.colorbar,
        x: cbX,
        y: cbY,
        width: cbW,
        height: cbH,
      });
      placedBoxes.push({ x: cbX - 4, y: cbY - 4, w: cbW + 8, h: cbH + 8 });
    }

    // 2. Bottom-left Selected Atom / Multi-Atom Metrology Readout + Sparkline + Live g(r) RDF
    let leftBottomCursorY = cssHeight - 10;

    const met = builtScene?.metrology;
    if (met && met.indices.length >= 2) {
      const parts = [`MET [${met.indices.map((i) => `#${i}`).join(',')}]`];
      if (met.pair) parts.push(`r=${met.pair.distanceA.toFixed(3)} Å`);
      if (met.angle) parts.push(`θ=${met.angle.angleDeg.toFixed(1)}°`);
      if (met.dihedral) {
        const sgn = met.dihedral.dihedralDeg >= 0 ? '+' : '';
        parts.push(`φ=${sgn}${met.dihedral.dihedralDeg.toFixed(1)}°`);
      }
      const label = parts.join(' · ');
      const tc = toneColors('lime');
      const tw = hudCtx.measureText(label).width;
      const pw = Math.min(cssWidth - 24, tw + 20);
      const py = leftBottomCursorY - 22;
      drawRoundedPill(hudCtx, 12, py, pw, 22, 0, tc.bg, tc.border);
      hudCtx.fillStyle = tc.text;
      hudCtx.fillText(label, 22, py + 11.5, pw - 16);
      placedBoxes.push({ x: 12, y: py, w: pw, h: 22 });
      leftBottomCursorY = py - 6;
    } else if (
      currentState.selected_atom !== null &&
      currentState.selected_atom >= 0 &&
      builtScene?.getAtomMeta
    ) {
      const meta = builtScene.getAtomMeta(currentState.selected_atom);
      if (meta) {
        const hint = (currentState.measured_atoms?.length ?? 0) === 1 ? ' · Shift+Click 2nd atom' : '';
        const label = `#${meta.index} ${meta.symbol} (Z=${meta.atomic_number}) · |Δr|=${meta.disp_a.toFixed(3)} Å · |ΔF_T4|=${meta.t4_df_ev_a.toFixed(4)} eV/Å · γ=${meta.calm_gamma.toFixed(2)}${hint}`;
        const tc = toneColors('lime');
        const tw = hudCtx.measureText(label).width;
        const pw = Math.min(cssWidth - 24, tw + 20);
        const py = leftBottomCursorY - 22;
        drawRoundedPill(hudCtx, 12, py, pw, 22, 0, tc.bg, tc.border);
        hudCtx.fillStyle = tc.text;
        hudCtx.fillText(label, 22, py + 11.5, pw - 16);
        placedBoxes.push({ x: 12, y: py, w: pw, h: 22 });
        leftBottomCursorY = py - 6;
      }
    }

    if (builtScene?.pairSeries && met?.pair && leftBottomCursorY > topSafeY + 64) {
      const spW = Math.min(196, cssWidth - 24);
      const spH = 54;
      const spY = leftBottomCursorY - spH;
      drawPairSparklineCard(hudCtx, builtScene.pairSeries, currentState.step, met.pair.distanceA, 12, spY, spW, spH);
      placedBoxes.push({ x: 12, y: spY, w: spW, h: spH });
      leftBottomCursorY = spY - 6;
    }

    if (currentState.show_rdf && builtScene?.rdf && leftBottomCursorY > topSafeY + 102) {
      const rdfW = Math.min(226, cssWidth - 24);
      const rdfH = 96;
      const rdfY = leftBottomCursorY - rdfH;
      drawRdfOverlayCard(hudCtx, builtScene.rdf, 12, rdfY, rdfW, rdfH);
      placedBoxes.push({ x: 12, y: rdfY, w: rdfW, h: rdfH });
      leftBottomCursorY = rdfY - 6;
    }

    // Reserve i-PI cockpit box on right so callouts avoid it
    if (ipiTelemetry) {
      const ipiW = ipiCard.offsetWidth || 280;
      const ipiH = ipiCard.offsetHeight || 78;
      placedBoxes.push({ x: cssWidth - ipiW - 14, y: cssHeight - ipiH - 42, w: ipiW + 8, h: ipiH + 8 });
    }

    // 3. Bottom-right PTX spotlight & Tier B status badges
    const rightBadges: { text: string; tone: HudCallout['tone'] }[] = [];
    if (builtScene?.ptxBadge) {
      rightBadges.push(builtScene.ptxBadge);
    } else if (currentState.ptx_spotlight) {
      const ptxText = typeof currentState.ptx_spotlight === 'string' && currentState.ptx_spotlight.length > 0
        ? `PTX ${currentState.ptx_spotlight}`
        : 'sm_90 PTX VERIFIED';
      rightBadges.push({ text: ptxText, tone: 'aqua' });
    }
    if (statusBanner) rightBadges.push(statusBanner);

    let badgeY = cssHeight - 32;
    for (const b of rightBadges) {
      const tc = toneColors(b.tone);
      const tw = hudCtx.measureText(b.text).width;
      const pw = Math.min(cssWidth - 24, tw + 20);
      const bx = Math.max(12, cssWidth - pw - 12);
      // Keep export and PTX badges clear of the metrology, RDF and i-PI cards.
      while (placedBoxes.some((b) => bx < b.x + b.w + 5 && bx + pw + 5 > b.x &&
              badgeY < b.y + b.h + 4 && badgeY + 26 > b.y)) badgeY -= 26;
      if (badgeY < topSafeY) break;
      drawRoundedPill(hudCtx, bx, badgeY, pw, 22, 0, tc.bg, tc.border);
      hudCtx.fillStyle = tc.text;
      hudCtx.fillText(b.text, bx + 10, badgeY + 11.5, pw - 18);
      placedBoxes.push({ x: bx, y: badgeY, w: pw, h: 22 });
      badgeY -= 26;
    }

    // 4. Project 3D scientific callouts with collision avoidance against all HUD cards
    if (builtScene && builtScene.callouts.length > 0) {
      const aspect = activePaneAspect();
      camera.updateMatrices(aspect);
      const minY = topSafeY + (isSplit ? 28 : 2);

      const drawCalloutInPane = (c: HudCallout, pX: number, pW: number) => {
        const proj = camera.projectToPane(c.world, pX, 0, pW, cssHeight);
        if (!proj.visible) return;
        const tc = toneColors(c.tone);
        const tw = hudCtx.measureText(c.text).width;
        const pw = Math.min(pW - 12, tw + 18);
        const ph = 22;
        const maxY = cssHeight - ph - 36;
        if (maxY <= minY) return;
        const bx = Math.max(pX + 6, Math.min(pX + pW - pw - 6, proj.x - pw * 0.5));
        let by = Math.max(minY, Math.min(maxY, proj.y - ph - 8));
        for (let attempt = 0; attempt < 8; attempt++) {
          const hit = placedBoxes.find(
            (b) => bx < b.x + b.w + 6 && bx + pw + 6 > b.x && by < b.y + b.h + 4 && by + ph + 4 > b.y,
          );
          if (!hit) break;
          by = hit.y + hit.h + 5 <= maxY ? hit.y + hit.h + 5 : Math.max(minY, hit.y - ph - 5);
        }
        if (placedBoxes.some((b) => bx < b.x + b.w + 6 && bx + pw + 6 > b.x &&
            by < b.y + b.h + 4 && by + ph + 4 > b.y)) return;
        placedBoxes.push({ x: bx, y: by, w: pw, h: ph });
        drawRoundedPill(hudCtx, bx, by, pw, ph, 0, tc.bg, tc.border);
        hudCtx.fillStyle = tc.text;
        hudCtx.fillText(c.text, bx + 9, by + ph * 0.5 + 0.5, pw - 16);
      };

      for (const c of builtScene.callouts) {
        if (isSplit) {
          const halfW = cssWidth * 0.5;
          if (c.pane === 'left') drawCalloutInPane(c, 0, halfW);
          else if (c.pane === 'right') drawCalloutInPane(c, halfW, halfW);
          else {
            drawCalloutInPane(c, 0, halfW);
            drawCalloutInPane(c, halfW, halfW);
          }
        } else {
          drawCalloutInPane(c, 0, cssWidth);
        }
      }
    }

    // 5. Drag-and-drop highlight overlay
    if (dragDropActive) {
      hudCtx.strokeStyle = PALETTE.AQUA_HEX;
      hudCtx.lineWidth = 2.5;
      hudCtx.setLineDash([7, 5]);
      hudCtx.strokeRect(6, 6, cssWidth - 12, cssHeight - 12);
      hudCtx.setLineDash([]);
      const msg = 'DROP LOCAL .LPTRAJ — SHA-256 COMMITMENT VERIFIED IN BROWSER';
      const tw = hudCtx.measureText(msg).width;
      const pw = tw + 28;
      const bx = (cssWidth - pw) * 0.5;
      const by = (cssHeight - 30) * 0.5;
      const tc = toneColors('aqua');
      drawRoundedPill(hudCtx, bx, by, pw, 30, 9, tc.bg, tc.border);
      hudCtx.fillStyle = tc.text;
      hudCtx.fillText(msg, bx + 14, by + 15.5);
    }

    hudCtx.restore();
  };

  const demand = new FrameDemandDriver((dtSec) => {
    if (destroyed || !pipeline || !gl) return false;
    measureViewport();
    const stillGliding = camera.stepGlide(dtSec);

    if (gpuDirty && builtScene) {
      pipeline.uploadLayer(pipeline.primaryLayer, builtScene.primary);
      if (builtScene.secondary) {
        pipeline.uploadLayer(pipeline.secondaryLayer, builtScene.secondary);
      }
      gpuDirty = false;
    }

    drawScenePassesAtSize(glCanvas.width, glCanvas.height);
    drawHud();
    if (webmRecorder.isRecording) {
      webmRecorder.tickComposite();
    }
    return stillGliding;
  });

  // ─── Tier B Promotion & Live i-PI WebSocket Loopback Hook ────────────────

  const tryPromoteLocalLptraj = (
    bytes: Uint8Array,
    sourceLabel: string,
    allowUnpinnedLiveStream = false,
  ): Lpt1Trajectory | null => {
    try {
      const traj = decodeLpt1(bytes);
      const expectedSha = expectedSceneSha256(currentScene) || currentState.structure_sha256 || undefined;
      const shaMatches = verifyLpt1InitialSha(traj, expectedSha);
      if (!shaMatches && !allowUnpinnedLiveStream) {
        statusBanner = { text: `${sourceLabel}: SHA-256 PREFIX12 MISMATCH — REJECTED`, tone: 'rust' };
        demand.requestRender();
        return null;
      }
      const isNewSystem =
        !promotedTraj ||
        promotedTraj.nAtoms !== traj.nAtoms ||
        promotedTraj.initShaHex24 !== traj.initShaHex24;
      const shouldFitCamera = (!promotedTraj && !activeTraj) || (allowUnpinnedLiveStream && isNewSystem);
      promotedTraj = traj;
      const shaShort = (traj.initShaAscii12 || traj.initShaHex24.slice(0, 12)).toLowerCase();
      statusBanner = {
        text:
          allowUnpinnedLiveStream && !shaMatches
            ? `LIVE ON-SITE STREAM (${shaShort} · ${traj.nAtoms} ATOMS)`
            : `${sourceLabel} VERIFIED (${shaShort})`,
        tone: 'aqua',
      };
      rebuildStageGeometry(shouldFitCamera);
      demand.requestRender();
      return traj;
    } catch (err) {
      statusBanner = {
        text: `${sourceLabel} INVALID LPT (${err instanceof Error ? err.message : 'parse error'})`,
        tone: 'rust',
      };
      demand.requestRender();
      return null;
    }
  };

  const closeOnSiteWs = () => {
    if (onSiteWs) {
      try {
        onSiteWs.close();
      } catch {
        // ignore close error
      }
      onSiteWs = null;
    }
    onSiteEndpoint = '';
    if (ipiTelemetry) {
      ipiTelemetry = null;
      renderIpiCockpitDom();
    }
  };

  const openOnSiteLoopbackWs = (wsHost: string, cap: string, allowUnpinnedLiveStream: boolean) => {
    if (destroyed) return;
    const endpointKey = `${wsHost}#${cap}#${allowUnpinnedLiveStream ? '1' : '0'}`;
    if (endpointKey === onSiteEndpoint && onSiteWs && onSiteWs.readyState <= 1) return;
    closeOnSiteWs();
    onSiteEndpoint = endpointKey;

    try {
      const ws = new WebSocket(`ws://${wsHost}/?cap=${encodeURIComponent(cap)}`);
      ws.binaryType = 'arraybuffer';
      onSiteWs = ws;
      ws.onopen = () => {
        if (destroyed || onSiteWs !== ws) return;
        statusBanner = { text: `ON-SITE WS CONNECTED (${wsHost})`, tone: 'aqua' };
        try {
          ws.send(JSON.stringify({ type: 'auth', cap }));
        } catch {
          // ignore if server streams immediately without auth message
        }
        ctx.emit('onSiteWsStatus', {
          status: 'connected',
          host: wsHost,
          atoms: promotedTraj ? promotedTraj.nAtoms : 0,
          frames: promotedTraj ? (promotedTraj.active.length || promotedTraj.passive.length) : 0,
        });
        demand.requestRender();
      };
      ws.onmessage = (ev) => {
        if (destroyed || onSiteWs !== ws) return;
        let payloadBytes: Uint8Array | null = null;
        if (ev.data instanceof ArrayBuffer) {
          payloadBytes = new Uint8Array(ev.data);
        } else if (typeof ev.data === 'string') {
          try {
            const parsedJson = JSON.parse(ev.data) as Record<string, unknown>;
            const telem = parseIpiTelemetry(parsedJson);
            if (telem) {
              ipiTelemetry = telem;
              renderIpiCockpitDom();
              ctx.emit('ipiTelemetry', telem);
              demand.requestRender();
            }
            const b64 = (parsedJson.lptraj_b64 || parsedJson.b64) as string | undefined;
            if (typeof b64 === 'string' && b64.length > 0) {
              payloadBytes = decodeBase64Bytes(b64);
            }
          } catch {
            // non-JSON ping ignored
          }
        }
        if (payloadBytes) {
          const promoted = tryPromoteLocalLptraj(payloadBytes, 'TIER B ON-SITE WS', allowUnpinnedLiveStream);
          ctx.emit('onSiteWsStatus', {
            status: promoted ? 'streaming' : 'error',
            host: wsHost,
            atoms: promoted ? promoted.nAtoms : 0,
            frames: promoted ? (promoted.active.length || promoted.passive.length) : 0,
          });
        }
      };
      ws.onclose = () => {
        if (destroyed || onSiteWs !== ws) return;
        if (ipiTelemetry) {
          ipiTelemetry = null;
          renderIpiCockpitDom();
          demand.requestRender();
        }
      };
      ws.onerror = () => {
        if (destroyed || onSiteWs !== ws) return;
        statusBanner = { text: `ON-SITE WS UNAVAILABLE (${wsHost})`, tone: 'apricot' };
        ctx.emit('onSiteWsStatus', { status: 'error', host: wsHost, atoms: 0, frames: 0 });
        demand.requestRender();
      };
    } catch {
      statusBanner = { text: `ON-SITE WS UNAVAILABLE (${wsHost})`, tone: 'apricot' };
      ctx.emit('onSiteWsStatus', { status: 'error', host: wsHost, atoms: 0, frames: 0 });
      demand.requestRender();
    }
  };

  const syncOnSiteHashHook = () => {
    if (destroyed || typeof window === 'undefined') return;
    if (currentState.on_site_ws_target) return;
    const rawHash = window.location.hash || '';
    if (!rawHash.includes('on_site_ws=')) {
      closeOnSiteWs();
      return;
    }
    const parsed = parseOnSiteLoopbackSpec(rawHash);
    if (!parsed) {
      closeOnSiteWs();
      return;
    }
    openOnSiteLoopbackWs(parsed.wsHost, parsed.cap, true);
  };

  const syncOnSiteTargetProp = (targetSpec: string) => {
    if (destroyed) return;
    if (!targetSpec) {
      syncOnSiteHashHook();
      return;
    }
    const parsed = parseOnSiteLoopbackSpec(targetSpec);
    if (!parsed) {
      closeOnSiteWs();
      statusBanner = { text: 'INVALID ON-SITE LOOPBACK TARGET (127.0.0.1 ONLY)', tone: 'rust' };
      ctx.emit('onSiteWsStatus', { status: 'error', host: targetSpec, atoms: 0, frames: 0 });
      demand.requestRender();
      return;
    }
    openOnSiteLoopbackWs(parsed.wsHost, parsed.cap, true);
  };

  // ─── Pointer Orbit / Pan / Wheel / Pinch & Click / Shift+Click Pick ──────

  const activePointers = new Map<number, { x: number; y: number }>();
  let downPos = { x: 0, y: 0, button: 0, shift: false };
  let maxDragDistance = 0;
  let lastPinchDist = 0;

  const pickAtClientPoint = (clientX: number, clientY: number): number => {
    if (!builtScene) return -1;
    const rect = container.getBoundingClientRect();
    const w = Math.max(1, rect.width);
    const h = Math.max(1, rect.height);
    const lx = clientX - rect.left;
    const ly = clientY - rect.top;
    if (lx < 0 || ly < 0 || lx > w || ly > h) return -1;

    const isSplit = currentState.mode === 'split_lockstep' && Boolean(builtScene.secondary);
    let paneX = 0;
    let paneW = w;
    let grid = builtScene.pickGridPrimary;
    let isLeftPassive = false;
    if (isSplit) {
      paneW = w * 0.5;
      if (lx < paneW) {
        paneX = 0;
        grid = builtScene.pickGridSecondary ?? builtScene.pickGridPrimary;
        isLeftPassive = true;
      } else {
        paneX = paneW;
        grid = builtScene.pickGridPrimary;
      }
    }
    if (!grid || grid.natoms === 0) return -1;

    const ndcX = ((lx - paneX) / Math.max(1, paneW)) * 2 - 1;
    const ndcY = 1 - (ly / h) * 2;
    const aspect = Math.max(1, paneW) / h;
    const ray = camera.unprojectRay(ndcX, ndcY, aspect);
    const rawPick = pickAtomWithRay(grid, ray.ro, ray.rd, ray.pixelsPerRad * (h * 0.5), 5.0);
    if (rawPick < 0) return -1;
    if (!isLeftPassive && builtScene.mapPickedAtom) return builtScene.mapPickedAtom(rawPick);
    return rawPick;
  };

  const onPointerDown = (e: PointerEvent) => {
    if (destroyed) return;
    activePointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    try {
      container.setPointerCapture(e.pointerId);
    } catch {
      // synthetic events in headless tests may omit real pointerId capture
    }
    if (activePointers.size === 1) {
      downPos = { x: e.clientX, y: e.clientY, button: e.button, shift: e.shiftKey };
      maxDragDistance = 0;
    } else if (activePointers.size === 2) {
      const pts = Array.from(activePointers.values());
      lastPinchDist = Math.hypot(pts[1].x - pts[0].x, pts[1].y - pts[0].y);
      maxDragDistance = 999;
    }
  };

  const onPointerMove = (e: PointerEvent) => {
    if (destroyed) return;
    const prev = activePointers.get(e.pointerId);
    if (!prev) {
      if (e.buttons === 0 && builtScene?.pickGridPrimary) {
        const nextHover = pickAtClientPoint(e.clientX, e.clientY);
        if (nextHover !== hoverAtom) {
          hoverAtom = nextHover;
          container.style.cursor = hoverAtom >= 0 ? 'pointer' : 'grab';
          demand.requestRender();
        }
      }
      return;
    }

    const dx = e.clientX - prev.x;
    const dy = e.clientY - prev.y;
    prev.x = e.clientX;
    prev.y = e.clientY;

    if (activePointers.size === 1) {
      const distFromDown = Math.hypot(e.clientX - downPos.x, e.clientY - downPos.y);
      if (distFromDown > maxDragDistance) maxDragDistance = distFromDown;
      if (Math.abs(dx) < 0.25 && Math.abs(dy) < 0.25) return;

      const h = Math.max(160, cssHeight || 400);
      if (downPos.button === 1 || downPos.button === 2 || downPos.shift || e.shiftKey) {
        camera.pan(dx, dy, h);
      } else {
        camera.orbit(dx, dy, h);
      }
      container.style.cursor = 'grabbing';
      demand.requestRender();
    } else if (activePointers.size === 2) {
      const pts = Array.from(activePointers.values());
      const dist = Math.hypot(pts[1].x - pts[0].x, pts[1].y - pts[0].y);
      if (lastPinchDist > 8 && dist > 8) {
        camera.zoom((lastPinchDist - dist) * 2.2);
      }
      lastPinchDist = dist;
      camera.pan(dx * 0.5, dy * 0.5, Math.max(160, cssHeight || 400));
      demand.requestRender();
    }
  };

  const onPointerUp = (e: PointerEvent) => {
    if (destroyed) return;
    const wasSingle = activePointers.size === 1 && activePointers.has(e.pointerId);
    activePointers.delete(e.pointerId);
    try {
      if (container.hasPointerCapture(e.pointerId)) container.releasePointerCapture(e.pointerId);
    } catch {
      // ignore
    }
    container.style.cursor = hoverAtom >= 0 ? 'pointer' : 'grab';

    if (wasSingle && downPos.button === 0 && maxDragDistance <= 4.0 && builtScene?.getAtomMeta) {
      const picked = pickAtClientPoint(e.clientX, e.clientY);
      const isShift = Boolean(downPos.shift || e.shiftKey);
      if (picked >= 0) {
        const meta = builtScene.getAtomMeta(picked);
        if (meta) {
          if (isShift) {
            const curList = [...(currentState.measured_atoms ?? [])];
            let nextList: number[];
            if (curList.includes(picked)) {
              nextList = curList.filter((idx) => idx !== picked);
            } else if (
              curList.length === 0 &&
              currentState.selected_atom !== null &&
              currentState.selected_atom >= 0 &&
              currentState.selected_atom !== picked
            ) {
              nextList = [currentState.selected_atom, picked];
            } else if (curList.length >= 4) {
              nextList = [curList[1], curList[2], curList[3], picked];
            } else {
              nextList = [...curList, picked];
            }
            localOverrides = { ...localOverrides, selected_atom: picked, measured_atoms: nextList };
            recomputeEffectiveState();
            syncQuickBarUi();
            rebuildStageGeometry(false);

            const met = builtScene?.metrology;
            const mPayload: MeasureAtomsPayload = {
              indices: nextList,
              atoms: nextList,
              distance_a: met?.pair ? Number(met.pair.distanceA.toFixed(5)) : null,
              angle_deg: met?.angle ? Number(met.angle.angleDeg.toFixed(3)) : null,
              dihedral_deg: met?.dihedral ? Number(met.dihedral.dihedralDeg.toFixed(3)) : null,
            };
            ctx.emit('selectAtom', { ...meta, shift_key: true, measured_atoms: nextList });
            ctx.emit('measure_atoms', mPayload);
            demand.requestRender();
          } else {
            localOverrides = { ...localOverrides, selected_atom: picked };
            recomputeEffectiveState();
            ctx.emit('selectAtom', meta);
            demand.requestRender();
          }
        }
      }
    }
  };

  const onPointerLeave = () => {
    if (hoverAtom !== -1 && activePointers.size === 0) {
      hoverAtom = -1;
      container.style.cursor = 'grab';
      demand.requestRender();
    }
  };

  const onWheel = (e: WheelEvent) => {
    if (destroyed) return;
    e.preventDefault();
    camera.zoom(e.deltaY);
    demand.requestRender();
  };

  const onContextMenu = (e: MouseEvent) => e.preventDefault();

  const onDragEnterOver = (e: DragEvent) => {
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy';
    if (!dragDropActive) {
      dragDropActive = true;
      demand.requestRender();
    }
  };

  const onDragLeave = (e: DragEvent) => {
    if (e.relatedTarget && container.contains(e.relatedTarget as Node)) return;
    if (dragDropActive) {
      dragDropActive = false;
      demand.requestRender();
    }
  };

  const onDrop = (e: DragEvent) => {
    e.preventDefault();
    e.stopPropagation();
    dragDropActive = false;
    hideGlobalDropOverlay();
    const file = e.dataTransfer?.files?.[0];
    if (!file) {
      demand.requestRender();
      return;
    }
    const targetPlayer = hostPlayer ?? activeDropPlayer;
    if (file.size > MAX_BROWSER_DROP_BYTES) {
      statusBanner = { text: 'FILE EXCEEDS 16 MIB BROWSER CAP', tone: 'rust' };
      targetPlayer?.hostEvent?.('openDroppedFileError', { name: file.name, error: DROP_CAP_ERROR_MSG });
      demand.requestRender();
      return;
    }
    file
      .arrayBuffer()
      .then((buf) => {
        if (destroyed) return;
        const bytes = new Uint8Array(buf);
        const b64 = encodeBase64Bytes(bytes);
        const isLptMagic =
          bytes.byteLength >= 32 &&
          bytes[0] === 0x4c &&
          bytes[1] === 0x50 &&
          bytes[2] === 0x54 &&
          (bytes[3] === 0x31 || bytes[3] === 0x32);
        let promotedLocally = false;
        if (isLptMagic) {
          try {
            const decoded = decodeLpt1(bytes);
            const expectedSha = expectedSceneSha256(currentScene) || currentState.structure_sha256 || undefined;
            if ((expectedSha && verifyLpt1InitialSha(decoded, expectedSha)) || (!expectedSha && !targetPlayer?.hostEvent)) {
              const wasZeroCoord = !promotedTraj && !activeTraj;
              promotedTraj = decoded;
              const shaShort = (decoded.initShaAscii12 || decoded.initShaHex24.slice(0, 12)).toLowerCase();
              statusBanner = { text: `LOCAL .LPTRAJ VERIFIED (${shaShort})`, tone: 'aqua' };
              rebuildStageGeometry(wasZeroCoord);
              promotedLocally = true;
            }
          } catch {
            // Forward non-LPT or corrupted files cleanly to Rust/WASM qualifier
          }
        }
        if (!promotedLocally) {
          statusBanner = { text: `QUALIFYING ${file.name.toUpperCase()} IN RUST/WASM…`, tone: 'aqua' };
        }
        targetPlayer?.hostEvent?.('openDroppedFile', { name: file.name, size: bytes.byteLength, b64 });
        demand.requestRender();
      })
      .catch((err) => {
        if (!destroyed) {
          statusBanner = { text: 'FAILED TO READ DROPPED FILE', tone: 'rust' };
          targetPlayer?.hostEvent?.('openDroppedFileError', {
            name: file.name,
            error: err instanceof Error ? err.message : 'Failed to read dropped file',
          });
          demand.requestRender();
        }
      });
  };

  const onContextLost = (e: Event) => {
    e.preventDefault();
    emitFallbackOnce();
  };

  const domListeners: Array<[EventTarget, string, EventListener, AddEventListenerOptions | undefined]> = [
    [container, 'pointerdown', onPointerDown as EventListener, undefined],
    [container, 'pointermove', onPointerMove as EventListener, undefined],
    [container, 'pointerup', onPointerUp as EventListener, undefined],
    [container, 'pointercancel', onPointerUp as EventListener, undefined],
    [container, 'pointerleave', onPointerLeave as EventListener, undefined],
    [container, 'wheel', onWheel as EventListener, { passive: false }],
    [container, 'contextmenu', onContextMenu as EventListener, undefined],
    [container, 'dragenter', onDragEnterOver as EventListener, undefined],
    [container, 'dragover', onDragEnterOver as EventListener, undefined],
    [container, 'dragleave', onDragLeave as EventListener, undefined],
    [container, 'drop', onDrop as EventListener, undefined],
    [glCanvas, 'webglcontextlost', onContextLost as EventListener, undefined],
  ];
  for (const [el, ev, fn, opt] of domListeners) el.addEventListener(ev, fn, opt);

  let resizeObserver: ResizeObserver | null = null;
  if (typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(() => {
      if (destroyed) return;
      if (measureViewport()) demand.requestRender();
    });
    resizeObserver.observe(container);
  }

  if (typeof window !== 'undefined') {
    window.addEventListener('hashchange', syncOnSiteHashHook);
    syncOnSiteHashHook();
  }

  // ─── Prop Updates (scene & state with bidirectional override sync) ────────

  let sceneLoadToken = 0;

  const applySceneProp = (raw: unknown) => {
    if (!pipeline) {
      emitFallbackOnce();
      return;
    }
    if (!raw || typeof raw !== 'object') return;
    const nextScene = raw as LupiSceneProp;
    const nextKey = sceneIdentityKey(nextScene);
    if (nextKey === currentSceneKey) return;

    const prevSha = expectedSceneSha256(currentScene);
    const nextSha = expectedSceneSha256(nextScene);
    currentScene = nextScene;
    currentSceneKey = nextKey;
    needsInitialFit = true;

    // Clear atom-index-specific metrology overrides on scene switch
    delete localOverrides.measured_atoms;
    delete localOverrides.selected_atom;
    recomputeEffectiveState();
    syncQuickBarUi();

    const keepUnpinnedLive = Boolean(currentState.on_site_ws_target && onSiteWs);
    if (
      promotedTraj &&
      !keepUnpinnedLive &&
      (!nextSha || prevSha !== nextSha || !verifyLpt1InitialSha(promotedTraj, nextSha))
    ) {
      promotedTraj = null;
      statusBanner = null;
    }

    if ('default_mode' in nextScene && nextScene.default_mode && !propState.mode) {
      propState = { ...propState, mode: nextScene.default_mode };
      recomputeEffectiveState();
    }

    const token = ++sceneLoadToken;

    if (nextScene.kind === 'preset_lptraj') {
      activeTraj = null;
      statusBanner = { text: `LOADING ${nextScene.preset_id.toUpperCase()}…`, tone: 'muted' };
      demand.requestRender();
      fetchCachedLpt1(nextScene.url)
        .then((traj) => {
          if (destroyed || token !== sceneLoadToken) return;
          if (!verifyLpt1InitialSha(traj, nextScene.initial_sha256)) {
            statusBanner = { text: 'PRESET SHA-256 COMMITMENT MISMATCH', tone: 'rust' };
            demand.requestRender();
            return;
          }
          activeTraj = traj;
          statusBanner = null;
          rebuildStageGeometry(true);
          demand.requestRender();
        })
        .catch(() => {
          if (destroyed || token !== sceneLoadToken) return;
          statusBanner = { text: `FAILED TO LOAD ${nextScene.preset_id}`, tone: 'rust' };
          demand.requestRender();
        });
      return;
    }

    if (nextScene.kind === 'inline_lptraj_b64') {
      try {
        const bytes = decodeBase64Bytes(nextScene.b64);
        const traj = decodeLpt1(bytes);
        if (!verifyLpt1InitialSha(traj, nextScene.initial_sha256)) {
          activeTraj = null;
          statusBanner = { text: 'INLINE LPT SHA-256 MISMATCH', tone: 'rust' };
        } else {
          activeTraj = traj;
          statusBanner = null;
        }
      } catch {
        activeTraj = null;
        statusBanner = { text: 'INVALID INLINE LPT PAYLOAD', tone: 'rust' };
      }
      rebuildStageGeometry(true);
      demand.requestRender();
      return;
    }

    activeTraj = null;
    if (statusBanner?.tone === 'muted') statusBanner = null;
    rebuildStageGeometry(true);
    demand.requestRender();
  };

  const applyStateProp = (raw: unknown) => {
    const defaultMode = currentScene && 'default_mode' in currentScene ? currentScene.default_mode : undefined;
    const prevProp = propState;
    const prevEffective = currentState;
    const nextProp = sanitizeState(raw, prevProp, defaultMode);

    // If Rust explicitly changed an Observatory prop, clear our local stage override for that key
    if (nextProp.selected_atom !== prevProp.selected_atom) delete localOverrides.selected_atom;
    if (nextProp.colormap_mode !== prevProp.colormap_mode) delete localOverrides.colormap_mode;
    if (nextProp.supercell_mode !== prevProp.supercell_mode) delete localOverrides.supercell_mode;
    if (nextProp.clip_hkl !== prevProp.clip_hkl) delete localOverrides.clip_hkl;
    if (nextProp.clip_offset !== prevProp.clip_offset) delete localOverrides.clip_offset;
    if (nextProp.clip_slab !== prevProp.clip_slab) delete localOverrides.clip_slab;
    if (nextProp.bulk_filter !== prevProp.bulk_filter) delete localOverrides.bulk_filter;
    if (nextProp.isosurface_mode !== prevProp.isosurface_mode) delete localOverrides.isosurface_mode;
    if (nextProp.isosurface_level !== prevProp.isosurface_level) delete localOverrides.isosurface_level;
    if (nextProp.show_rdf !== prevProp.show_rdf) delete localOverrides.show_rdf;
    if ((nextProp.measured_atoms ?? []).join(',') !== (prevProp.measured_atoms ?? []).join(',')) {
      delete localOverrides.measured_atoms;
    }

    propState = nextProp;
    const nextState = recomputeEffectiveState();
    syncQuickBarUi();

    if (nextState.on_site_ws_target !== prevEffective.on_site_ws_target) {
      syncOnSiteTargetProp(nextState.on_site_ws_target);
    }

    if (!pipeline) {
      emitFallbackOnce();
      return;
    }

    const cameraTriggered =
      nextState.camera_nonce !== lastCameraNonce ||
      nextState.camera_preset !== lastCameraPreset;
    lastCameraNonce = nextState.camera_nonce;
    lastCameraPreset = nextState.camera_preset;

    const geometryChanged =
      nextState.step !== prevEffective.step ||
      nextState.max_steps !== prevEffective.max_steps ||
      nextState.mode !== prevEffective.mode ||
      nextState.show_unit_cell !== prevEffective.show_unit_cell ||
      nextState.show_t4_vectors !== prevEffective.show_t4_vectors ||
      nextState.show_calm_halos !== prevEffective.show_calm_halos ||
      nextState.show_trails !== prevEffective.show_trails ||
      nextState.supercell_100k_scale !== prevEffective.supercell_100k_scale ||
      nextState.shear_delta !== prevEffective.shear_delta ||
      nextState.shear_magnify !== prevEffective.shear_magnify ||
      nextState.calm_gamma !== prevEffective.calm_gamma ||
      nextState.passive_r_min_a !== prevEffective.passive_r_min_a ||
      nextState.active_r_min_a !== prevEffective.active_r_min_a ||
      nextState.born_min_eigen_gpa !== prevEffective.born_min_eigen_gpa ||
      nextState.ptx_spotlight !== prevEffective.ptx_spotlight ||
      nextState.colormap_mode !== prevEffective.colormap_mode ||
      nextState.supercell_mode !== prevEffective.supercell_mode ||
      nextState.bulk_filter !== prevEffective.bulk_filter ||
      nextState.isosurface_mode !== prevEffective.isosurface_mode ||
      nextState.isosurface_level !== prevEffective.isosurface_level ||
      nextState.show_rdf !== prevEffective.show_rdf ||
      (nextState.measured_atoms ?? []).join(',') !== (prevEffective.measured_atoms ?? []).join(',');

    if (geometryChanged || !builtScene) {
      rebuildStageGeometry(false);
      if (
        (nextState.mode !== prevEffective.mode || nextState.supercell_mode !== prevEffective.supercell_mode) &&
        builtScene
      ) {
        measureViewport();
        camera.applyPreset('fit', builtScene.bounds, activePaneAspect(), false);
      }
    }

    if (cameraTriggered && builtScene) {
      measureViewport();
      camera.applyPreset(nextState.camera_preset, builtScene.bounds, activePaneAspect(), false);
    }

    demand.requestRender();
  };

  measureViewport();
  demand.requestRender();

  return {
    element: container,
    setProp(name: string, value: unknown): void {
      if (destroyed) return;
      if (name === 'scene') applySceneProp(value);
      else if (name === 'state') applyStateProp(value);
    },
    command(name: string, args: unknown): unknown {
      if (name === 'promoteLptrajBytes' && args instanceof Uint8Array) {
        tryPromoteLocalLptraj(args, 'LOCAL .LPTRAJ');
        return true;
      }
      if (name === 'exportPublicationPng') {
        const sc = (args && typeof args === 'object' && (args as { scale?: number }).scale === 2) ? 2 : 4;
        triggerPublicationPng(sc);
        return true;
      }
      if (name === 'serializeStructure') {
        const fe = builtScene?.frameExport;
        if (!fe) return '';
        const fmt = (args && typeof args === 'object' && (args as { format?: string }).format === 'poscar')
          ? 'poscar'
          : 'extxyz';
        return serializeFrameStructure({
          format: fmt,
          atomicNumbers: fe.atomicNumbers,
          positions: fe.positions,
          cell: fe.cell,
          pbc: fe.pbc,
          step: fe.step,
          includeIndices: computePocketExportIndices(),
        });
      }
      if (name === 'sendIpiControl' && args && typeof args === 'object') {
        const a = (args as { action?: IpiControlAction }).action;
        if (a) return sendIpiControl(a, args as Partial<IpiControlMessage>);
      }
      if (name === 'stats') {
        return {
          renderedFrames: demand.renderedFrames,
          idle: demand.isIdle(),
          hasWebgl2: Boolean(pipeline),
          observatory: {
            colormap_mode: currentState.colormap_mode,
            supercell_mode: currentState.supercell_mode,
            clip_hkl: currentState.clip_hkl,
            bulk_filter: currentState.bulk_filter,
            isosurface_mode: currentState.isosurface_mode,
            show_rdf: currentState.show_rdf,
            measured_atoms: currentState.measured_atoms,
            ipi_active: Boolean(ipiTelemetry),
          },
        };
      }
      return null;
    },
    destroy(): void {
      if (destroyed) return;
      destroyed = true;
      if (webmRecorder.isRecording) {
        webmRecorder.stopAndDownload().catch(() => {});
      }
      demand.destroy();
      closeOnSiteWs();
      resizeObserver?.disconnect();
      if (typeof window !== 'undefined') {
        window.removeEventListener('hashchange', syncOnSiteHashHook);
      }
      for (const [el, ev, fn] of domListeners) el.removeEventListener(ev, fn);
      pipeline?.destroy();
      pipeline = null;
      gl = null;
    },
  };
}

export function registerLupiStage(player: NshPlayer): void {
  if (!player || typeof player.registerComponent !== 'function') {
    throw new Error('registerLupiStage requires an nsh player supporting registerComponent');
  }
  installLupineGlobalFileDrop(player);
  // The shell owns downloads. Studies can be saved on pages with no 3D stage.
  player.registerComponent('lupine-download', () => ({
    element: document.createElement('span'),
    setProp(name: string, value: unknown) {
      if (name === 'request') maybeTriggerBrowserDownload(value);
    },
  }));
  player.registerComponent('lupi-stage', (ctx) => createLupiStageInstance(ctx, player));
}

export { installLupineGlobalFileDrop, encodeBase64Bytes, parseOnSiteLoopbackSpec, sampleLpt1HermiteAtStep };
export { decodeLpt1, sampleLpt1AtStep, verifyLpt1InitialSha } from './lptraj.ts';
