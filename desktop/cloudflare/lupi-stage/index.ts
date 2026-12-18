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
  };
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

export function createLupiStageInstance(ctx: NshComponentContext): NshComponentInstance {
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

  const tryPromoteLocalLptraj = (bytes: Uint8Array, sourceLabel: string) => {
    try {
      const traj = decodeLpt1(bytes);
      const expectedSha = expectedSceneSha256(currentScene) || currentState.structure_sha256 || undefined;
      if (!verifyLpt1InitialSha(traj, expectedSha)) {
        statusBanner = {
          text: `${sourceLabel}: SHA-256 PREFIX12 MISMATCH — REJECTED`,
          tone: 'rust',
        };
        demand.requestRender();
        return;
      }
      const wasZeroCoord = !promotedTraj && !activeTraj;
      promotedTraj = traj;
      statusBanner = {
        text: `${sourceLabel} VERIFIED (${(traj.initShaAscii12 || traj.initShaHex24.slice(0, 12)).toLowerCase()})`,
        tone: 'aqua',
      };
      rebuildStageGeometry(wasZeroCoord);
      demand.requestRender();
    } catch (err) {
      statusBanner = {
        text: `${sourceLabel} INVALID LPT1 (${err instanceof Error ? err.message : 'parse error'})`,
        tone: 'rust',
      };
      demand.requestRender();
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

  const syncOnSiteHashHook = () => {
    if (destroyed || typeof window === 'undefined') return;
    const rawHash = window.location.hash || '';
    if (!rawHash.includes('on_site_ws=')) {
      closeOnSiteWs();
      return;
    }
    const params = new URLSearchParams(rawHash.startsWith('#') ? rawHash.slice(1) : rawHash);
    const wsHost = (params.get('on_site_ws') || '').trim();
    const cap = (params.get('cap') || '').trim();
    if (!/^(127\.0\.0\.1|localhost):\d{2,5}$/.test(wsHost) || !/^[0-9a-fA-F]{8,128}$/.test(cap)) {
      return;
    }
    const endpointKey = `${wsHost}#${cap}`;
    if (endpointKey === onSiteEndpoint && onSiteWs) return;
    closeOnSiteWs();
    onSiteEndpoint = endpointKey;

    try {
      const ws = new WebSocket(`ws://${wsHost}/lptraj?cap=${encodeURIComponent(cap)}`);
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
        demand.requestRender();
      };
      ws.onmessage = (ev) => {
        if (destroyed || onSiteWs !== ws) return;
        if (ev.data instanceof ArrayBuffer) {
          tryPromoteLocalLptraj(new Uint8Array(ev.data), 'TIER B ON-SITE WS');
        } else if (typeof ev.data === 'string') {
          try {
            const msg = JSON.parse(ev.data) as { lptraj_b64?: string; b64?: string };
            const b64 = msg.lptraj_b64 || msg.b64;
            if (typeof b64 === 'string' && b64.length > 0) {
              tryPromoteLocalLptraj(decodeBase64Bytes(b64), 'TIER B ON-SITE WS');
            }
          } catch {
            // non-JSON ping ignored
          }
        }
      };
      ws.onerror = () => {
        if (destroyed || onSiteWs !== ws) return;
        statusBanner = { text: `ON-SITE WS UNAVAILABLE (${wsHost})`, tone: 'apricot' };
        demand.requestRender();
      };
    } catch {
      // WebSocket blocked by environment
    }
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
    const file = e.dataTransfer?.files?.[0];
    if (!file) {
      demand.requestRender();
      return;
    }
    file
      .arrayBuffer()
      .then((buf) => {
        if (!destroyed) tryPromoteLocalLptraj(new Uint8Array(buf), 'LOCAL .LPTRAJ');
      })
      .catch(() => {
        if (!destroyed) {
          statusBanner = { text: 'FAILED TO READ DROPPED FILE', tone: 'rust' };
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

    // Preserve promoted local .lptraj ONLY if it still matches the new scene's initial_sha256
    if (promotedTraj && (!nextSha || prevSha !== nextSha || !verifyLpt1InitialSha(promotedTraj, nextSha))) {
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
    if (!pipeline) {
      emitFallbackOnce();
      return;
    }
    const defaultMode = currentScene && 'default_mode' in currentScene ? currentScene.default_mode : undefined;
    const prevState = currentState;
    const nextState = sanitizeState(raw, prevState, defaultMode);
    currentState = nextState;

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
  player.registerComponent('lupi-stage', (ctx) => createLupiStageInstance(ctx));
}

export { decodeLpt1, sampleLpt1AtStep, verifyLpt1InitialSha } from './lpt1.ts';
