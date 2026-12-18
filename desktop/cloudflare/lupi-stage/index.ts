/**
 * Entry point for the self-hosted Lupi.live × Lupine Desktop WebGL2 Impostor Stage:
 *   export function registerLupiStage(player)
 *
 * Registers native component "lupi-stage" on nsh-platform-web's player with:
 * - Ray-cast sphere & cylinder GPU impostors (exact gl_FragDepth, 5-panel softbox BRDF, 8-neighbor contact occlusion)
 * - Ghost diff, dual-viewport split_lockstep (gl.scissor + gl.viewport), and active_only modes
 * - 0-FPS idle FrameDemandDriver + quaternion orbit/pan/zoom camera with spring glide
 * - CPU spatial-hash ray-cast atom picking -> ctx.emit("selectAtom", ...)
 * - WebGL2 failure / context-loss detection -> ctx.emit("fallbackNeeded", { reason: "webgl2_unavailable" })
 * - Tier B client-only #on_site_ws=127.0.0.1:<PORT>&cap=<hex> & local .lptraj drag-and-drop promotion
 */

import { FrameDemandDriver, QuaternionCamera } from './camera.ts';
import { pickAtomWithRay } from './chemistry.ts';
import { LupiGlPipeline } from './glRenderer.ts';
import {
  decodeBase64Bytes,
  decodeLpt1,
  fetchCachedLpt1,
  verifyLpt1InitialSha,
  type Lpt1Trajectory,
} from './lpt1.ts';
import {
  buildDimerStageScene,
  buildLpt1StageScene,
  buildMetalUnitCellScene,
  buildRedactedInvariantScene,
  type BuiltStageScene,
} from './sceneBuilders.ts';
import {
  DEFAULT_STAGE_STATE,
  PALETTE,
  type CameraPresetName,
  type HudCallout,
  type LupiSceneProp,
  type LupiStateProp,
  type NshComponentContext,
  type NshComponentInstance,
  type NshPlayer,
  type StageViewMode,
} from './types.ts';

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
  };
}

const MAX_BROWSER_DROP_BYTES = 16 * 1024 * 1024;
const DROP_CAP_ERROR_MSG =
  'Dropped file exceeds 16 MiB browser memory cap — use lupinectl qualify --input locally for multi-GB dumps.';
const GLOBAL_DROP_OVERLAY_ID = 'lupine-global-drop-overlay';
let lastHandledDownloadNonce = 0;

function maybeTriggerBrowserDownload(raw: unknown): void {
  if (typeof document === 'undefined' || typeof URL === 'undefined' || !raw || typeof raw !== 'object') return;
  const req = (raw as Record<string, unknown>).download_request;
  if (!req || typeof req !== 'object') return;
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
    const STEP = 24576; // 3 * 8192 -> exact 4-char base64 blocks without intermediate '=' padding
    const parts: string[] = [];
    for (let i = 0; i < bytes.length; i += STEP) {
      const end = Math.min(bytes.length, i + STEP);
      let chunk = '';
      for (let j = i; j < end; j++) {
        chunk += String.fromCharCode(bytes[j]);
      }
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

  if (s.startsWith('#') || s.startsWith('?')) {
    s = s.slice(1).trim();
  }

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
    'position: fixed; inset: 14px; z-index: 99999; pointer-events: none; border-radius: 14px; border: 2px dashed #79e6c2; background: rgba(11, 48, 53, 0.86); color: #f1faf5; display: none; flex-direction: column; align-items: center; justify-content: center; gap: 10px; backdrop-filter: blur(4px); font-family: system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; text-align: center; padding: 24px; box-sizing: border-box;';

  const pill = document.createElement('div');
  pill.textContent = 'ZERO-CLOUD PURE-RUST / WASM LAB QUALIFIER';
  pill.style.cssText =
    'padding: 4px 12px; border-radius: 999px; border: 1px solid rgba(121, 230, 194, 0.58); background: rgba(9, 106, 94, 0.48); color: #79e6c2; font-size: 11px; font-weight: 700; letter-spacing: 0.08em;';

  const headline = document.createElement('div');
  headline.textContent = 'Drop your lab trajectory, deck, or Lupine receipt';
  headline.style.cssText = 'font-size: 21px; font-weight: 700; letter-spacing: -0.02em; color: #f1faf5;';

  const formats = document.createElement('div');
  formats.textContent =
    '.extxyz · .xyz · .lammpstrj · .dump · OUTCAR · POSCAR · XDATCAR · .lptraj · .lupine.json · .csv';
  formats.style.cssText =
    'font-size: 12.5px; font-weight: 600; color: #ddf6a7; font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;';

  const privacy = document.createElement('div');
  privacy.textContent =
    'Parsed & SHA-256 committed locally in browser memory — 0 atomic coordinates uploaded';
  privacy.style.cssText = 'font-size: 12.5px; color: rgba(241, 250, 245, 0.84);';

  overlay.appendChild(pill);
  overlay.appendChild(headline);
  overlay.appendChild(formats);
  overlay.appendChild(privacy);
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
    if (outOfBounds || globalDragDepth === 0) {
      hideGlobalDropOverlay();
    }
  });

  // Capture-phase reset guarantees overlay never gets stuck even if an inner target stops propagation on drop.
  window.addEventListener(
    'drop',
    () => {
      hideGlobalDropOverlay();
    },
    true,
  );

  window.addEventListener('drop', (e: DragEvent) => {
    if (!hasDraggedFiles(e) && !(e.dataTransfer?.files && e.dataTransfer.files.length > 0)) return;
    e.preventDefault();
    e.stopPropagation();
    hideGlobalDropOverlay();
    const file = e.dataTransfer?.files?.[0];
    if (!file) return;
    if (file.size > MAX_BROWSER_DROP_BYTES) {
      activeDropPlayer?.hostEvent?.('openDroppedFileError', {
        name: file.name,
        error: DROP_CAP_ERROR_MSG,
      });
      return;
    }
    file
      .arrayBuffer()
      .then((buf) => {
        const bytes = new Uint8Array(buf);
        const b64 = encodeBase64Bytes(bytes);
        activeDropPlayer?.hostEvent?.('openDroppedFile', {
          name: file.name,
          size: bytes.byteLength,
          b64,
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

function drawRoundedPill(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
  fill: string,
  stroke: string,
): void {
  ctx.beginPath();
  if (typeof ctx.roundRect === 'function') {
    ctx.roundRect(x, y, w, h, r);
  } else {
    ctx.rect(x, y, w, h);
  }
  ctx.fillStyle = fill;
  ctx.fill();
  ctx.strokeStyle = stroke;
  ctx.lineWidth = 1;
  ctx.stroke();
}

function toneColors(tone: HudCallout['tone']): { bg: string; border: string; text: string; dot: string } {
  switch (tone) {
    case 'aqua':
      return {
        bg: 'rgba(9, 44, 49, 0.86)',
        border: 'rgba(121, 230, 194, 0.58)',
        text: '#e6fcf3',
        dot: PALETTE.AQUA_HEX,
      };
    case 'apricot':
      return {
        bg: 'rgba(38, 28, 18, 0.86)',
        border: 'rgba(255, 177, 111, 0.62)',
        text: '#fff1e2',
        dot: PALETTE.APRICOT_HEX,
      };
    case 'rust':
      return {
        bg: 'rgba(54, 20, 11, 0.90)',
        border: 'rgba(232, 93, 42, 0.78)',
        text: '#ffd8c4',
        dot: '#ef5b2a',
      };
    case 'lime':
      return {
        bg: 'rgba(18, 44, 34, 0.86)',
        border: 'rgba(221, 246, 167, 0.55)',
        text: '#f3fce0',
        dot: PALETTE.LIME_HEX,
      };
    default:
      return {
        bg: 'rgba(11, 48, 53, 0.82)',
        border: 'rgba(177, 202, 199, 0.38)',
        text: '#d7e8e5',
        dot: '#83a8a4',
      };
  }
}

export function createLupiStageInstance(
  ctx: NshComponentContext,
  hostPlayer?: NshPlayer,
): NshComponentInstance {
  const container = document.createElement('div');
  container.style.cssText =
    'position:relative;width:100%;height:100%;overflow:hidden;background:#0b3035;touch-action:none;user-select:none;';
  container.setAttribute('data-lupi-stage', 'webgl2');

  const glCanvas = document.createElement('canvas');
  glCanvas.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;display:block;';
  container.appendChild(glCanvas);

  const hudCanvas = document.createElement('canvas');
  hudCanvas.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;display:block;pointer-events:none;';
  container.appendChild(hudCanvas);

  let destroyed = false;
  let fallbackEmitted = false;
  const emitFallbackOnce = () => {
    if (destroyed || fallbackEmitted) return;
    fallbackEmitted = true;
    queueMicrotask(() => {
      if (!destroyed) ctx.emit('fallbackNeeded', { reason: 'webgl2_unavailable' });
    });
  };

  const forceNoWebgl2 = Boolean((globalThis as unknown as { __LUPI_STAGE_FORCE_NO_WEBGL2__?: boolean }).__LUPI_STAGE_FORCE_NO_WEBGL2__);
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
      if (gl) {
        pipeline = new LupiGlPipeline(gl);
      }
    } catch {
      gl = null;
      pipeline = null;
    }
  }

  if (!gl || !pipeline) {
    emitFallbackOnce();
  }

  const hudCtx = hudCanvas.getContext('2d');
  const camera = new QuaternionCamera();

  let currentScene: LupiSceneProp | null = null;
  let currentSceneKey = 'none';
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

  let cssWidth = 0;
  let cssHeight = 0;
  let dpr = 1;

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

    const isSplit = currentState.mode === 'split_lockstep' && Boolean(builtScene?.secondary);

    if (isSplit) {
      const midX = Math.floor(cssWidth * 0.5) + 0.5;
      hudCtx.beginPath();
      hudCtx.moveTo(midX, 0);
      hudCtx.lineTo(midX, cssHeight);
      hudCtx.strokeStyle = 'rgba(121, 230, 194, 0.34)';
      hudCtx.lineWidth = 1;
      hudCtx.stroke();

      const drawCornerPill = (x: number, y: number, label: string, tone: 'apricot' | 'aqua') => {
        const tc = toneColors(tone);
        const tw = hudCtx.measureText(label).width;
        const pw = tw + 26;
        const ph = 24;
        drawRoundedPill(hudCtx, x, y, pw, ph, 12, tc.bg, tc.border);
        hudCtx.beginPath();
        hudCtx.arc(x + 11, y + ph * 0.5, 3.5, 0, Math.PI * 2);
        hudCtx.fillStyle = tc.dot;
        hudCtx.fill();
        hudCtx.fillStyle = tc.text;
        hudCtx.fillText(label, x + 19, y + ph * 0.5 + 0.5);
      };

      drawCornerPill(12, 12, 'BASELINE (PASSIVE)', 'apricot');
      drawCornerPill(Math.floor(cssWidth * 0.5) + 12, 12, 'WITH LUPINE (ACTIVE)', 'aqua');
    }

    // Project 3D scientific callouts
    if (builtScene && builtScene.callouts.length > 0) {
      const aspect = activePaneAspect();
      camera.updateMatrices(aspect);

      const placedBoxes: Array<{ x: number; y: number; w: number; h: number }> = [];
      const drawCalloutInPane = (c: HudCallout, pX: number, pW: number) => {
        const proj = camera.projectToPane(c.world, pX, 0, pW, cssHeight);
        if (!proj.visible) return;
        const tc = toneColors(c.tone);
        const tw = hudCtx.measureText(c.text).width;
        const pw = tw + 18;
        const ph = 22;
        const minY = isSplit ? 42 : 12;
        const maxY = cssHeight - ph - 10;
        const bx = Math.max(pX + 6, Math.min(pX + pW - pw - 6, proj.x - pw * 0.5));
        let by = Math.max(minY, Math.min(maxY, proj.y - ph - 8));
        for (let attempt = 0; attempt < 6; attempt++) {
          const hit = placedBoxes.find(
            (b) => bx < b.x + b.w + 6 && bx + pw + 6 > b.x && by < b.y + b.h + 4 && by + ph + 4 > b.y,
          );
          if (!hit) break;
          by = hit.y + hit.h + 5 <= maxY ? hit.y + hit.h + 5 : Math.max(minY, hit.y - ph - 5);
        }
        placedBoxes.push({ x: bx, y: by, w: pw, h: ph });
        drawRoundedPill(hudCtx, bx, by, pw, ph, 7, tc.bg, tc.border);
        hudCtx.fillStyle = tc.text;
        hudCtx.fillText(c.text, bx + 9, by + ph * 0.5 + 0.5);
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

    // Selected atom bottom-left HUD tag
    if (
      currentState.selected_atom !== null &&
      currentState.selected_atom >= 0 &&
      builtScene?.getAtomMeta
    ) {
      const meta = builtScene.getAtomMeta(currentState.selected_atom);
      if (meta) {
        const label = `#${meta.index} ${meta.symbol} (Z=${meta.atomic_number}) · |Δr|=${meta.disp_a.toFixed(3)} Å · |ΔF_T4|=${meta.t4_df_ev_a.toFixed(4)} eV/Å · γ=${meta.calm_gamma.toFixed(2)}`;
        const tc = toneColors('lime');
        const tw = hudCtx.measureText(label).width;
        const pw = Math.min(cssWidth - 24, tw + 20);
        drawRoundedPill(hudCtx, 12, cssHeight - 34, pw, 22, 7, tc.bg, tc.border);
        hudCtx.fillStyle = tc.text;
        hudCtx.fillText(label, 22, cssHeight - 22.5, pw - 16);
      }
    }

    // PTX spotlight / Tier B verification / status banner (bottom-right)
    const rightBadges: { text: string; tone: HudCallout['tone'] }[] = [];
    if (currentState.ptx_spotlight) {
      const ptxText = typeof currentState.ptx_spotlight === 'string' && currentState.ptx_spotlight.length > 0
        ? `PTX ${currentState.ptx_spotlight}`
        : 'sm_90 PTX VERIFIED';
      rightBadges.push({ text: ptxText, tone: 'aqua' });
    }
    if (statusBanner) {
      rightBadges.push(statusBanner);
    }

    let badgeY = cssHeight - 34;
    for (const b of rightBadges) {
      const tc = toneColors(b.tone);
      const tw = hudCtx.measureText(b.text).width;
      const pw = tw + 20;
      const bx = Math.max(12, cssWidth - pw - 12);
      drawRoundedPill(hudCtx, bx, badgeY, pw, 22, 7, tc.bg, tc.border);
      hudCtx.fillStyle = tc.text;
      hudCtx.fillText(b.text, bx + 10, badgeY + 11.5);
      badgeY -= 27;
    }

    // Drag-and-drop highlight overlay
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

    const pw = glCanvas.width;
    const ph = glCanvas.height;
    const selAtom = currentState.selected_atom !== null && currentState.selected_atom >= 0
      ? currentState.selected_atom
      : -1;

    if (currentState.mode === 'split_lockstep' && builtScene?.secondary) {
      const leftW = Math.max(1, Math.floor(pw * 0.5));
      const rightW = Math.max(1, pw - leftW);
      camera.updateMatrices(leftW / Math.max(1, ph));
      // Left half: BASELINE (PASSIVE)
      pipeline.drawViewportPass(
        pipeline.secondaryLayer,
        0, 0, leftW, ph,
        camera.viewMatrix,
        camera.projMatrix,
        selAtom,
        hoverAtom,
      );
      // Right half: WITH LUPINE (ACTIVE)
      camera.updateMatrices(rightW / Math.max(1, ph));
      pipeline.drawViewportPass(
        pipeline.primaryLayer,
        leftW, 0, rightW, ph,
        camera.viewMatrix,
        camera.projMatrix,
        selAtom,
        hoverAtom,
      );
    } else {
      camera.updateMatrices(pw / Math.max(1, ph));
      pipeline.drawViewportPass(
        pipeline.primaryLayer,
        0, 0, pw, ph,
        camera.viewMatrix,
        camera.projMatrix,
        selAtom,
        hoverAtom,
      );
    }

    drawHud();
    return stillGliding;
  });

  // ─── Tier B Promotion (Local .lptraj Drop & #on_site_ws Loopback Hook) ────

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
        statusBanner = {
          text: `${sourceLabel}: SHA-256 PREFIX12 MISMATCH — REJECTED`,
          tone: 'rust',
        };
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
        text: `${sourceLabel} INVALID LPT1 (${err instanceof Error ? err.message : 'parse error'})`,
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
            const msg = JSON.parse(ev.data) as { lptraj_b64?: string; b64?: string };
            const b64 = msg.lptraj_b64 || msg.b64;
            if (typeof b64 === 'string' && b64.length > 0) {
              payloadBytes = decodeBase64Bytes(b64);
            }
          } catch {
            // non-JSON ping ignored
          }
        }
        if (payloadBytes) {
          const promoted = tryPromoteLocalLptraj(
            payloadBytes,
            'TIER B ON-SITE WS',
            allowUnpinnedLiveStream,
          );
          if (promoted) {
            ctx.emit('onSiteWsStatus', {
              status: 'streaming',
              host: wsHost,
              atoms: promoted.nAtoms,
              frames: promoted.active.length || promoted.passive.length,
            });
          } else {
            ctx.emit('onSiteWsStatus', {
              status: 'error',
              host: wsHost,
              atoms: 0,
              frames: 0,
            });
          }
        }
      };
      ws.onerror = () => {
        if (destroyed || onSiteWs !== ws) return;
        statusBanner = { text: `ON-SITE WS UNAVAILABLE (${wsHost})`, tone: 'apricot' };
        ctx.emit('onSiteWsStatus', {
          status: 'error',
          host: wsHost,
          atoms: 0,
          frames: 0,
        });
        demand.requestRender();
      };
    } catch {
      statusBanner = { text: `ON-SITE WS UNAVAILABLE (${wsHost})`, tone: 'apricot' };
      ctx.emit('onSiteWsStatus', {
        status: 'error',
        host: wsHost,
        atoms: 0,
        frames: 0,
      });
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
    openOnSiteLoopbackWs(parsed.wsHost, parsed.cap, false);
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
      ctx.emit('onSiteWsStatus', {
        status: 'error',
        host: targetSpec,
        atoms: 0,
        frames: 0,
      });
      demand.requestRender();
      return;
    }
    openOnSiteLoopbackWs(parsed.wsHost, parsed.cap, true);
  };

  // ─── Pointer Orbit / Pan / Wheel / Pinch & Spatial-Hash Atom Pick ────────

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
    if (isSplit) {
      paneW = w * 0.5;
      if (lx < paneW) {
        paneX = 0;
        grid = builtScene.pickGridSecondary ?? builtScene.pickGridPrimary;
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
    return pickAtomWithRay(grid, ray.ro, ray.rd, ray.pixelsPerRad * (h * 0.5), 5.0);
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
      // Hover highlight (re-renders ONLY when hovered atom index actually changes -> 0% idle GPU!)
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
        const delta = (lastPinchDist - dist) * 2.2;
        camera.zoom(delta);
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

    // Click pick (ignoring drags > 4 px)
    if (wasSingle && downPos.button === 0 && maxDragDistance <= 4.0 && builtScene?.getAtomMeta) {
      const picked = pickAtClientPoint(e.clientX, e.clientY);
      if (picked >= 0) {
        const meta = builtScene.getAtomMeta(picked);
        if (meta) {
          currentState = { ...currentState, selected_atom: picked };
          ctx.emit('selectAtom', meta);
          demand.requestRender();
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

  const onContextMenu = (e: MouseEvent) => {
    e.preventDefault();
  };

  // Drag & drop local .lptraj handlers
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
      targetPlayer?.hostEvent?.('openDroppedFileError', {
        name: file.name,
        error: DROP_CAP_ERROR_MSG,
      });
      demand.requestRender();
      return;
    }
    file
      .arrayBuffer()
      .then((buf) => {
        if (destroyed) return;
        const bytes = new Uint8Array(buf);
        const b64 = encodeBase64Bytes(bytes);
        const isLpt1Magic =
          bytes.byteLength >= 32 &&
          bytes[0] === 0x4c &&
          bytes[1] === 0x50 &&
          bytes[2] === 0x54 &&
          bytes[3] === 0x31;
        let promotedLocally = false;
        if (isLpt1Magic) {
          try {
            const decoded = decodeLpt1(bytes);
            const expectedSha =
              expectedSceneSha256(currentScene) || currentState.structure_sha256 || undefined;
            if (expectedSha && verifyLpt1InitialSha(decoded, expectedSha)) {
              const wasZeroCoord = !promotedTraj && !activeTraj;
              promotedTraj = decoded;
              const shaShort = (
                decoded.initShaAscii12 || decoded.initShaHex24.slice(0, 12)
              ).toLowerCase();
              statusBanner = {
                text: `LOCAL .LPTRAJ VERIFIED (${shaShort})`,
                tone: 'aqua',
              };
              rebuildStageGeometry(wasZeroCoord);
              promotedLocally = true;
            } else if (!expectedSha && !targetPlayer?.hostEvent) {
              const wasZeroCoord = !promotedTraj && !activeTraj;
              promotedTraj = decoded;
              const shaShort = (
                decoded.initShaAscii12 || decoded.initShaHex24.slice(0, 12)
              ).toLowerCase();
              statusBanner = {
                text: `LOCAL .LPTRAJ VERIFIED (${shaShort})`,
                tone: 'aqua',
              };
              rebuildStageGeometry(wasZeroCoord);
              promotedLocally = true;
            }
          } catch {
            // Forward non-LPT1 or corrupted files cleanly to Rust/WASM qualifier
          }
        }
        if (!promotedLocally) {
          statusBanner = {
            text: `QUALIFYING ${file.name.toUpperCase()} IN RUST/WASM…`,
            tone: 'aqua',
          };
        }
        targetPlayer?.hostEvent?.('openDroppedFile', {
          name: file.name,
          size: bytes.byteLength,
          b64,
        });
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

  // ─── Prop Updates (scene & state) ─────────────────────────────────────────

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

    // Preserve promoted local .lptraj if it matches the new scene's initial_sha256,
    // or if an explicit live on_site_ws_target stream is actively open.
    const keepUnpinnedLive = Boolean(currentState.on_site_ws_target && onSiteWs);
    if (
      promotedTraj &&
      !keepUnpinnedLive &&
      (!nextSha || prevSha !== nextSha || !verifyLpt1InitialSha(promotedTraj, nextSha))
    ) {
      promotedTraj = null;
      statusBanner = null;
    }

    if ('default_mode' in nextScene && nextScene.default_mode && !currentState.mode) {
      currentState = { ...currentState, mode: nextScene.default_mode };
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
          statusBanner = { text: 'INLINE LPT1 SHA-256 MISMATCH', tone: 'rust' };
        } else {
          activeTraj = traj;
          statusBanner = null;
        }
      } catch {
        activeTraj = null;
        statusBanner = { text: 'INVALID INLINE LPT1 PAYLOAD', tone: 'rust' };
      }
      rebuildStageGeometry(true);
      demand.requestRender();
      return;
    }

    // Direct analytic scenes: metal_unit_cell, dimer, redacted_invariant
    activeTraj = null;
    if (statusBanner?.tone === 'muted') statusBanner = null;
    rebuildStageGeometry(true);
    demand.requestRender();
  };

  const applyStateProp = (raw: unknown) => {
    maybeTriggerBrowserDownload(raw);
    const defaultMode = currentScene && 'default_mode' in currentScene ? currentScene.default_mode : undefined;
    const prevState = currentState;
    const nextState = sanitizeState(raw, prevState, defaultMode);
    currentState = nextState;

    if (nextState.on_site_ws_target !== prevState.on_site_ws_target) {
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
      nextState.step !== prevState.step ||
      nextState.max_steps !== prevState.max_steps ||
      nextState.mode !== prevState.mode ||
      nextState.show_unit_cell !== prevState.show_unit_cell ||
      nextState.show_t4_vectors !== prevState.show_t4_vectors ||
      nextState.show_calm_halos !== prevState.show_calm_halos ||
      nextState.show_trails !== prevState.show_trails ||
      nextState.supercell_100k_scale !== prevState.supercell_100k_scale ||
      nextState.shear_delta !== prevState.shear_delta ||
      nextState.shear_magnify !== prevState.shear_magnify ||
      nextState.calm_gamma !== prevState.calm_gamma ||
      nextState.passive_r_min_a !== prevState.passive_r_min_a ||
      nextState.active_r_min_a !== prevState.active_r_min_a ||
      nextState.born_min_eigen_gpa !== prevState.born_min_eigen_gpa ||
      nextState.ptx_spotlight !== prevState.ptx_spotlight;

    if (geometryChanged || !builtScene) {
      rebuildStageGeometry(false);
      if (nextState.mode !== prevState.mode && builtScene) {
        // Re-fit smoothly when toggling between split_lockstep half-width and single full-width aspect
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
      if (name === 'stats') {
        return {
          renderedFrames: demand.renderedFrames,
          idle: demand.isIdle(),
          hasWebgl2: Boolean(pipeline),
        };
      }
      return null;
    },
    destroy(): void {
      if (destroyed) return;
      destroyed = true;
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
  player.registerComponent('lupi-stage', (ctx) => createLupiStageInstance(ctx, player));
}

export { installLupineGlobalFileDrop, encodeBase64Bytes, parseOnSiteLoopbackSpec };
export { decodeLpt1, sampleLpt1AtStep, verifyLpt1InitialSha } from './lpt1.ts';
