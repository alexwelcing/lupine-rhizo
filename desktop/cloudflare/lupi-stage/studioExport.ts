/**
 * Studio Publication & Structure Exporters for Lupi Stage:
 * - downloadPublicationPng: 2x/4x 4x-MSAA supersampled PNG with [a, b, c] 3D crystallographic
 *   orientation triad, calibrated Angstrom scale bar (1 / 2 / 5 / 10 A), optional scientific
 *   histogram colorbar, and SHA-256 provenance caption.
 * - WebmStageRecorder: 60 fps WebGL2 + 2D HUD composite video recorder (VP9 WebM with fallback).
 * - serializeFrameStructure / downloadFrameStructure: ASE Extended XYZ (.extxyz) & VASP 5+ POSCAR
 *   structure/defect-pocket exporters.
 */

import { drawColorbarHud } from './colormaps.ts';
import { getElementSpec } from './elements.ts';
import type { LupiGlRenderer } from './glRenderer.ts';

function studioSanitizeFilename(raw: string, fallback: string): string {
  const cleaned = (raw || '')
    .trim()
    .replace(/[^A-Za-z0-9._-]+/g, '-')
    .replace(/^-+|-+$/g, '');
  return cleaned || fallback;
}

function studioTriggerBlobDownload(blob: Blob, filename: string): void {
  if (typeof document === 'undefined' || typeof URL === 'undefined' || typeof URL.createObjectURL !== 'function') {
    return;
  }
  const url = URL.createObjectURL(blob);
  try {
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    a.style.display = 'none';
    if (document.body) {
      document.body.appendChild(a);
      a.click();
      document.body.removeChild(a);
    } else {
      a.click();
    }
  } finally {
    setTimeout(() => URL.revokeObjectURL(url), 2000);
  }
}

function studioRoundRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
): void {
  const rad = Math.max(0, Math.min(r, w * 0.5, h * 0.5));
  ctx.beginPath();
  ctx.moveTo(x + rad, y);
  ctx.lineTo(x + w - rad, y);
  ctx.quadraticCurveTo(x + w, y, x + w, y + rad);
  ctx.lineTo(x + w, y + h - rad);
  ctx.quadraticCurveTo(x + w, y + h, x + w - rad, y + h);
  ctx.lineTo(x + rad, y + h);
  ctx.quadraticCurveTo(x, y + h, x, y + h - rad);
  ctx.lineTo(x, y + rad);
  ctx.quadraticCurveTo(x, y, x + rad, y);
  ctx.closePath();
}

function studioExtractUnitCellAxes(
  cellVectors?: ArrayLike<number> | null,
): [[number, number, number], [number, number, number], [number, number, number]] {
  if (cellVectors && cellVectors.length >= 9) {
    const normAxis = (ox: number, oy: number, oz: number, fb: [number, number, number]): [number, number, number] => {
      const len = Math.hypot(ox, oy, oz);
      if (!Number.isFinite(len) || len < 1e-7) return fb;
      return [ox / len, oy / len, oz / len];
    };
    return [
      normAxis(cellVectors[0], cellVectors[1], cellVectors[2], [1, 0, 0]),
      normAxis(cellVectors[3], cellVectors[4], cellVectors[5], [0, 1, 0]),
      normAxis(cellVectors[6], cellVectors[7], cellVectors[8], [0, 0, 1]),
    ];
  }
  return [
    [1, 0, 0],
    [0, 1, 0],
    [0, 0, 1],
  ];
}

function studioDrawOrientationTriad(
  ctx: CanvasRenderingContext2D,
  cx: number,
  cy: number,
  radiusPx: number,
  scale: number,
  viewMatrix: Float32Array,
  cellVectors?: ArrayLike<number> | null,
): void {
  const axes = studioExtractUnitCellAxes(cellVectors);
  const specs: Array<{ label: string; color: string; vec: [number, number, number] }> = [
    { label: 'a', color: '#ff7e57', vec: axes[0] },
    { label: 'b', color: '#79e6c2', vec: axes[1] },
    { label: 'c', color: '#72b8ff', vec: axes[2] },
  ];

  const projected = specs.map((sp) => {
    const wx = sp.vec[0];
    const wy = sp.vec[1];
    const wz = sp.vec[2];
    const vx = viewMatrix[0] * wx + viewMatrix[4] * wy + viewMatrix[8] * wz;
    const vy = viewMatrix[1] * wx + viewMatrix[5] * wy + viewMatrix[9] * wz;
    const vz = viewMatrix[2] * wx + viewMatrix[6] * wy + viewMatrix[10] * wz;
    return { ...sp, vx, vy, vz };
  });
  projected.sort((p, q) => p.vz - q.vz);

  ctx.save();
  ctx.beginPath();
  ctx.arc(cx, cy, radiusPx, 0, Math.PI * 2);
  ctx.fillStyle = 'rgba(7, 29, 33, 0.84)';
  ctx.fill();
  ctx.lineWidth = Math.max(1, 1.15 * scale);
  ctx.strokeStyle = 'rgba(121, 230, 194, 0.32)';
  ctx.stroke();

  const armLen = radiusPx * 0.62;
  const headLen = Math.max(4, 5.2 * scale);
  const fontPx = Math.round(11 * scale);
  ctx.font = `700 ${fontPx}px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace`;
  ctx.textAlign = 'center';
  ctx.textBaseline = 'middle';

  for (const ax of projected) {
    const ex = cx + ax.vx * armLen;
    const ey = cy - ax.vy * armLen;
    const dx = ex - cx;
    const dy = ey - cy;
    const dLen = Math.hypot(dx, dy);

    ctx.strokeStyle = ax.color;
    ctx.fillStyle = ax.color;
    ctx.lineWidth = Math.max(1.4, 2.0 * scale);
    ctx.lineCap = 'round';
    ctx.beginPath();
    ctx.moveTo(cx, cy);
    ctx.lineTo(ex, ey);
    ctx.stroke();

    if (dLen > 2) {
      const ux = dx / dLen;
      const uy = dy / dLen;
      const px = -uy;
      const py = ux;
      ctx.beginPath();
      ctx.moveTo(ex + ux * headLen * 0.35, ey + uy * headLen * 0.35);
      ctx.lineTo(ex - ux * headLen * 0.85 + px * headLen * 0.48, ey - uy * headLen * 0.85 + py * headLen * 0.48);
      ctx.lineTo(ex - ux * headLen * 0.85 - px * headLen * 0.48, ey - uy * headLen * 0.85 - py * headLen * 0.48);
      ctx.closePath();
      ctx.fill();
    }

    const lx = cx + ax.vx * (armLen + 9.5 * scale);
    const ly = cy - ax.vy * (armLen + 9.5 * scale);
    ctx.fillText(ax.label, lx, ly);
  }

  ctx.beginPath();
  ctx.arc(cx, cy, Math.max(1.6, 2.2 * scale), 0, Math.PI * 2);
  ctx.fillStyle = '#f1faf5';
  ctx.fill();
  ctx.restore();
}

export function chooseCalibratedScaleBarAngstroms(angstromsPerPixel: number, baseWidth: number): number {
  const candidates = [1, 2, 5, 10];
  const safeApp = Number.isFinite(angstromsPerPixel) && angstromsPerPixel > 1e-6 ? angstromsPerPixel : 0.04;
  const targetBasePx = Math.max(64, Math.min(180, baseWidth * 0.16));
  const maxBasePx = Math.max(90, baseWidth * 0.42);
  let best = candidates[0];
  let bestCost = Infinity;
  for (const cand of candidates) {
    const px = cand / safeApp;
    const penalty = px > maxBasePx ? 10 : 0;
    const cost = Math.abs(Math.log(Math.max(1e-3, px) / targetBasePx)) + penalty;
    if (cost < bestCost) {
      bestCost = cost;
      best = cand;
    }
  }
  return best;
}

function studioDrawScaleBar(
  ctx: CanvasRenderingContext2D,
  x: number,
  bottomY: number,
  scale: number,
  angstromsPerPixel: number,
  baseWidth: number,
): void {
  const safeApp = Number.isFinite(angstromsPerPixel) && angstromsPerPixel > 1e-6 ? angstromsPerPixel : 0.04;
  const barAngstroms = chooseCalibratedScaleBarAngstroms(safeApp, baseWidth);
  const rawBarPx = (barAngstroms / safeApp) * scale;
  const barPx = Math.max(36 * scale, Math.min(baseWidth * scale * 0.45, rawBarPx));

  const padX = Math.round(11 * scale);
  const cardH = Math.round(34 * scale);
  const cardW = Math.round(barPx + padX * 2);
  const cardY = bottomY - cardH;

  ctx.save();
  studioRoundRect(ctx, x, cardY, cardW, cardH, 8 * scale);
  ctx.fillStyle = 'rgba(7, 29, 33, 0.84)';
  ctx.fill();
  ctx.lineWidth = Math.max(1, 1.1 * scale);
  ctx.strokeStyle = 'rgba(121, 230, 194, 0.32)';
  ctx.stroke();

  const label = `${barAngstroms} \u00c5`;
  const fontPx = Math.round(11 * scale);
  ctx.font = `600 ${fontPx}px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace`;
  ctx.fillStyle = '#f1faf5';
  ctx.textAlign = 'center';
  ctx.textBaseline = 'alphabetic';
  ctx.fillText(label, x + cardW * 0.5, cardY + Math.round(14.5 * scale));

  const lineY = cardY + cardH - Math.round(9 * scale);
  const x0 = x + padX;
  const x1 = x0 + barPx;
  const tickH = Math.round(4.2 * scale);

  ctx.strokeStyle = '#79e6c2';
  ctx.lineWidth = Math.max(1.6, 2.2 * scale);
  ctx.lineCap = 'butt';
  ctx.beginPath();
  ctx.moveTo(x0, lineY);
  ctx.lineTo(x1, lineY);
  ctx.moveTo(x0, lineY - tickH);
  ctx.lineTo(x0, lineY + tickH * 0.6);
  ctx.moveTo(x1, lineY - tickH);
  ctx.lineTo(x1, lineY + tickH * 0.6);
  ctx.stroke();
  ctx.restore();
}

function studioDrawProvenanceCaption(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  maxWidth: number,
  scale: number,
  title: string,
  sha256: string,
): void {
  const cleanTitle = (title || 'Lupine 4D Atomistic Observatory').trim();
  const cleanSha = (sha256 || '').trim();
  const shaLine = cleanSha
    ? `SHA-256 ${cleanSha.length > 24 ? `${cleanSha.slice(0, 16)}\u2026${cleanSha.slice(-8)}` : cleanSha}`
    : 'LUPINE VERIFIED OBSERVATORY';

  const padX = Math.round(12 * scale);
  const padY = Math.round(8 * scale);
  const titlePx = Math.round(12 * scale);
  const shaPx = Math.round(10 * scale);

  ctx.save();
  ctx.font = `600 ${titlePx}px system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif`;
  const wTitle = ctx.measureText(cleanTitle).width;
  ctx.font = `500 ${shaPx}px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace`;
  const wSha = ctx.measureText(shaLine).width;

  const cardW = Math.min(maxWidth, Math.ceil(Math.max(wTitle, wSha) + padX * 2));
  const cardH = Math.round(padY * 2 + titlePx + shaPx + 5 * scale);

  studioRoundRect(ctx, x, y, cardW, cardH, 8.5 * scale);
  ctx.fillStyle = 'rgba(7, 29, 33, 0.86)';
  ctx.fill();
  ctx.lineWidth = Math.max(1, 1.1 * scale);
  ctx.strokeStyle = 'rgba(121, 230, 194, 0.34)';
  ctx.stroke();

  ctx.textAlign = 'left';
  ctx.textBaseline = 'alphabetic';
  ctx.font = `600 ${titlePx}px system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif`;
  ctx.fillStyle = '#f1faf5';
  ctx.fillText(cleanTitle, x + padX, y + padY + titlePx * 0.85, cardW - padX * 2);

  ctx.font = `500 ${shaPx}px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace`;
  ctx.fillStyle = '#79e6c2';
  ctx.fillText(shaLine, x + padX, y + padY + titlePx + 4 * scale + shaPx * 0.85, cardW - padX * 2);
  ctx.restore();
}

async function studioCanvasToPngBlob(canvas: HTMLCanvasElement): Promise<Blob> {
  if (typeof canvas.toBlob === 'function') {
    const blob = await new Promise<Blob | null>((resolve) => {
      canvas.toBlob((b) => resolve(b), 'image/png');
    });
    if (blob) return blob;
  }
  const dataUrl = canvas.toDataURL('image/png');
  const comma = dataUrl.indexOf(',');
  const b64 = comma >= 0 ? dataUrl.slice(comma + 1) : '';
  const bin = typeof atob === 'function' ? atob(b64) : '';
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return new Blob([bytes], { type: 'image/png' });
}

export async function downloadPublicationPng(opts: {
  renderer: LupiGlRenderer;
  baseWidth: number;
  baseHeight: number;
  scale: 2 | 4;
  transparent: boolean;
  cellVectors?: ArrayLike<number> | null;
  viewMatrix: Float32Array;
  angstromsPerPixel: number;
  title: string;
  sha256: string;
  colorbar?: Parameters<typeof drawColorbarHud>[1] | null;
  drawSceneAtSize: (w: number, h: number) => void;
  filename?: string;
}): Promise<void> {
  const scale = opts.scale === 4 ? 4 : 2;
  const baseW = Math.max(64, Math.round(opts.baseWidth));
  const baseH = Math.max(64, Math.round(opts.baseHeight));
  const outW = baseW * scale;
  const outH = baseH * scale;

  const pixels = opts.renderer.renderSupersampledPixels(
    outW,
    outH,
    Boolean(opts.transparent),
    opts.drawSceneAtSize,
  );

  if (typeof document === 'undefined') return;
  const canvas = document.createElement('canvas');
  canvas.width = outW;
  canvas.height = outH;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('2D canvas context unavailable for publication PNG export');

  const imgData = ctx.createImageData(outW, outH);
  imgData.data.set(pixels);
  ctx.putImageData(imgData, 0, 0);

  const margin = Math.round(16 * scale);
  const triadRadius = Math.round(33 * scale);

  // 1. Top-left title & SHA-256 provenance plaque
  studioDrawProvenanceCaption(
    ctx,
    margin,
    margin,
    Math.round(outW * 0.56),
    scale,
    opts.title,
    opts.sha256,
  );

  // 2. Bottom-left [a, b, c] 3D crystallographic orientation triad
  const triadCx = margin + triadRadius;
  const triadCy = outH - margin - triadRadius;
  studioDrawOrientationTriad(ctx, triadCx, triadCy, triadRadius, scale, opts.viewMatrix, opts.cellVectors);

  // 3. Calibrated Angstrom scale bar beside triad
  studioDrawScaleBar(
    ctx,
    margin + triadRadius * 2 + Math.round(12 * scale),
    outH - margin,
    scale,
    opts.angstromsPerPixel,
    baseW,
  );

  // 4. Optional scientific colorbar HUD (auto-upscaled if passed in 1x base coordinates)
  if (opts.colorbar) {
    const cb = opts.colorbar;
    const isBaseCoords =
      cb.width <= 340 &&
      cb.height <= 135 &&
      cb.x + cb.width <= baseW + 8 &&
      cb.y + cb.height <= baseH + 8;
    const k = isBaseCoords ? scale : 1;
    drawColorbarHud(ctx, {
      ...cb,
      x: cb.x * k,
      y: cb.y * k,
      width: cb.width * k,
      height: cb.height * k,
    });
  }

  const blob = await studioCanvasToPngBlob(canvas);
  const defaultName = `${studioSanitizeFilename(opts.title, 'lupine-observatory')}-${scale}x.png`;
  const finalName = opts.filename
    ? opts.filename.endsWith('.png')
      ? opts.filename
      : `${opts.filename}.png`
    : defaultName;
  studioTriggerBlobDownload(blob, finalName);
}

export class WebmStageRecorder {
  isRecording = false;
  private compCanvas: HTMLCanvasElement | null = null;
  private compCtx: CanvasRenderingContext2D | null = null;
  private glCanvas: HTMLCanvasElement | null = null;
  private hudCanvas: HTMLCanvasElement | null = null;
  private recorder: MediaRecorder | null = null;
  private stream: MediaStream | null = null;
  private chunks: Blob[] = [];
  private mimeType = 'video/webm';

  start(glCanvas: HTMLCanvasElement, hudCanvas?: HTMLCanvasElement | null, fps = 60): void {
    if (this.isRecording) return;
    if (typeof document === 'undefined' || typeof MediaRecorder === 'undefined') {
      throw new Error('MediaRecorder WebM capture is not supported in this browser');
    }

    const w = Math.max(2, glCanvas.width || 800);
    const h = Math.max(2, glCanvas.height || 600);
    const comp = document.createElement('canvas');
    comp.width = w;
    comp.height = h;
    const ctx = comp.getContext('2d');
    if (!ctx) throw new Error('2D composite context unavailable for WebM recording');
    if (typeof comp.captureStream !== 'function') {
      throw new Error('Canvas captureStream is not supported in this browser');
    }

    const candidates = ['video/webm;codecs=vp9', 'video/webm;codecs=vp8', 'video/webm'];
    let chosenMime = '';
    if (typeof MediaRecorder.isTypeSupported === 'function') {
      for (const mime of candidates) {
        if (MediaRecorder.isTypeSupported(mime)) {
          chosenMime = mime;
          break;
        }
      }
    }

    this.compCanvas = comp;
    this.compCtx = ctx;
    this.glCanvas = glCanvas;
    this.hudCanvas = hudCanvas ?? null;
    this.chunks = [];
    this.mimeType = chosenMime || 'video/webm';
    this.isRecording = true;

    this.tickComposite();

    const targetFps = Number.isFinite(fps) ? Math.max(1, Math.min(120, Math.round(fps))) : 60;
    const stream = comp.captureStream(targetFps);
    let rec: MediaRecorder;
    try {
      rec = chosenMime
        ? new MediaRecorder(stream, { mimeType: chosenMime, videoBitsPerSecond: 12_000_000 })
        : new MediaRecorder(stream);
    } catch {
      rec = new MediaRecorder(stream);
    }

    rec.ondataavailable = (ev: BlobEvent) => {
      if (ev.data && ev.data.size > 0) {
        this.chunks.push(ev.data);
      }
    };

    this.stream = stream;
    this.recorder = rec;
    rec.start(100);
  }

  tickComposite(): void {
    if (!this.isRecording || !this.compCanvas || !this.compCtx || !this.glCanvas) return;
    const w = this.compCanvas.width;
    const h = this.compCanvas.height;
    this.compCtx.clearRect(0, 0, w, h);
    if (this.glCanvas.width > 0 && this.glCanvas.height > 0) {
      this.compCtx.drawImage(this.glCanvas, 0, 0, w, h);
    }
    if (this.hudCanvas && this.hudCanvas.width > 0 && this.hudCanvas.height > 0) {
      this.compCtx.drawImage(this.hudCanvas, 0, 0, w, h);
    }
  }

  stopAndDownload(filename?: string): Promise<void> {
    const rec = this.recorder;
    if (!this.isRecording || !rec) {
      this.isRecording = false;
      return Promise.resolve();
    }

    const finalName = filename
      ? filename.endsWith('.webm')
        ? filename
        : `${filename}.webm`
      : 'lupine-observatory-60fps.webm';

    return new Promise<void>((resolve) => {
      const finalize = () => {
        const blob = new Blob(this.chunks, { type: this.mimeType || 'video/webm' });
        if (this.stream) {
          for (const track of this.stream.getTracks()) {
            try {
              track.stop();
            } catch {
              // ignore track stop error
            }
          }
        }
        this.isRecording = false;
        this.recorder = null;
        this.stream = null;
        this.compCanvas = null;
        this.compCtx = null;
        this.glCanvas = null;
        this.hudCanvas = null;
        this.chunks = [];
        if (blob.size > 0) {
          studioTriggerBlobDownload(blob, finalName);
        }
        resolve();
      };

      rec.onstop = finalize;
      try {
        if (rec.state !== 'inactive') {
          rec.stop();
        } else {
          finalize();
        }
      } catch {
        finalize();
      }
    });
  }
}

export interface FrameStructureExportOptions {
  format: 'extxyz' | 'poscar';
  atomicNumbers: ArrayLike<number>;
  positions: ArrayLike<number>;
  cell?: ArrayLike<number> | null;
  pbc?: [boolean, boolean, boolean];
  step: number;
  formula?: string;
  sha256?: string;
  includeIndices?: number[] | null;
}

function studioHasValidCell(cell?: ArrayLike<number> | null): cell is ArrayLike<number> {
  if (!cell || cell.length < 9) return false;
  let normSq = 0;
  for (let i = 0; i < 9; i++) {
    const v = cell[i];
    if (!Number.isFinite(v)) return false;
    normSq += v * v;
  }
  if (normSq < 1e-12) return false;
  const ax = cell[0], ay = cell[1], az = cell[2];
  const bx = cell[3], by = cell[4], bz = cell[5];
  const cx = cell[6], cy = cell[7], cz = cell[8];
  const det = ax * (by * cz - bz * cy) - ay * (bx * cz - bz * cx) + az * (bx * cy - by * cx);
  return Math.abs(det) > 1e-8;
}

function studioCleanMetaToken(s: string): string {
  return s.replace(/["\r\n]+/g, ' ').trim();
}

export function serializeFrameStructure(opts: FrameStructureExportOptions): string {
  const nTotal = Math.min(
    opts.atomicNumbers ? opts.atomicNumbers.length : 0,
    opts.positions ? Math.floor(opts.positions.length / 3) : 0,
  );

  const indices: number[] = [];
  if (opts.includeIndices && opts.includeIndices.length > 0) {
    for (let k = 0; k < opts.includeIndices.length; k++) {
      const idx = Math.trunc(opts.includeIndices[k]);
      if (idx >= 0 && idx < nTotal) indices.push(idx);
    }
  } else {
    for (let i = 0; i < nTotal; i++) indices.push(i);
  }

  const hasCell = studioHasValidCell(opts.cell);
  const pbc: [boolean, boolean, boolean] = opts.pbc ?? (hasCell ? [true, true, true] : [false, false, false]);
  const stepInt = Number.isFinite(opts.step) ? Math.round(opts.step) : 0;

  if (opts.format === 'poscar') {
    let cell9: number[];
    if (hasCell && opts.cell) {
      cell9 = [
        opts.cell[0], opts.cell[1], opts.cell[2],
        opts.cell[3], opts.cell[4], opts.cell[5],
        opts.cell[6], opts.cell[7], opts.cell[8],
      ];
    } else {
      let minX = Infinity, minY = Infinity, minZ = Infinity;
      let maxX = -Infinity, maxY = -Infinity, maxZ = -Infinity;
      for (const idx of indices) {
        const px = opts.positions[idx * 3];
        const py = opts.positions[idx * 3 + 1];
        const pz = opts.positions[idx * 3 + 2];
        if (px < minX) minX = px;
        if (py < minY) minY = py;
        if (pz < minZ) minZ = pz;
        if (px > maxX) maxX = px;
        if (py > maxY) maxY = py;
        if (pz > maxZ) maxZ = pz;
      }
      const lx = Number.isFinite(maxX - minX) ? Math.max(12.0, maxX - minX + 10.0) : 15.0;
      const ly = Number.isFinite(maxY - minY) ? Math.max(12.0, maxY - minY + 10.0) : 15.0;
      const lz = Number.isFinite(maxZ - minZ) ? Math.max(12.0, maxZ - minZ + 10.0) : 15.0;
      cell9 = [lx, 0, 0, 0, ly, 0, 0, 0, lz];
    }

    // Group included atoms by chemical symbol in order of first appearance (VASP 5+ standard)
    const speciesOrder: string[] = [];
    const groupedIndices = new Map<string, number[]>();
    for (const idx of indices) {
      const sym = getElementSpec(opts.atomicNumbers[idx]).symbol;
      let bucket = groupedIndices.get(sym);
      if (!bucket) {
        bucket = [];
        groupedIndices.set(sym, bucket);
        speciesOrder.push(sym);
      }
      bucket.push(idx);
    }

    const commentParts = [opts.formula ? studioCleanMetaToken(opts.formula) : 'LupineStructure', `step=${stepInt}`];
    if (opts.sha256) commentParts.push(`sha256=${studioCleanMetaToken(opts.sha256)}`);

    const lines: string[] = [
      commentParts.join(' '),
      '1.00000000',
      `  ${cell9[0].toFixed(8)}  ${cell9[1].toFixed(8)}  ${cell9[2].toFixed(8)}`,
      `  ${cell9[3].toFixed(8)}  ${cell9[4].toFixed(8)}  ${cell9[5].toFixed(8)}`,
      `  ${cell9[6].toFixed(8)}  ${cell9[7].toFixed(8)}  ${cell9[8].toFixed(8)}`,
    ];

    if (speciesOrder.length > 0) {
      lines.push(`  ${speciesOrder.join('  ')}`);
      lines.push(`  ${speciesOrder.map((sym) => groupedIndices.get(sym)!.length).join('  ')}`);
    } else {
      lines.push('  X');
      lines.push('  0');
    }
    lines.push('Cartesian');

    for (const sym of speciesOrder) {
      for (const idx of groupedIndices.get(sym)!) {
        const px = opts.positions[idx * 3];
        const py = opts.positions[idx * 3 + 1];
        const pz = opts.positions[idx * 3 + 2];
        lines.push(`  ${px.toFixed(8)}  ${py.toFixed(8)}  ${pz.toFixed(8)}`);
      }
    }
    return lines.join('\n') + '\n';
  }

  // Default: ASE Extended XYZ (.extxyz)
  const kv: string[] = [];
  if (hasCell && opts.cell) {
    const lat = [
      opts.cell[0], opts.cell[1], opts.cell[2],
      opts.cell[3], opts.cell[4], opts.cell[5],
      opts.cell[6], opts.cell[7], opts.cell[8],
    ]
      .map((v) => v.toFixed(8))
      .join(' ');
    kv.push(`Lattice="${lat}"`);
  }
  kv.push('Properties=species:S:1:pos:R:3');
  kv.push(`pbc="${pbc[0] ? 'T' : 'F'} ${pbc[1] ? 'T' : 'F'} ${pbc[2] ? 'T' : 'F'}"`);
  kv.push(`step=${stepInt}`);
  if (Number.isFinite(opts.step) && Math.abs(opts.step - stepInt) > 1e-4) {
    kv.push(`substep=${opts.step.toFixed(4)}`);
  }
  if (opts.formula) kv.push(`formula="${studioCleanMetaToken(opts.formula)}"`);
  if (opts.sha256) kv.push(`structure_sha256="${studioCleanMetaToken(opts.sha256)}"`);

  const lines: string[] = [`${indices.length}`, kv.join(' ')];
  for (const idx of indices) {
    const sym = getElementSpec(opts.atomicNumbers[idx]).symbol.padEnd(3, ' ');
    const px = opts.positions[idx * 3];
    const py = opts.positions[idx * 3 + 1];
    const pz = opts.positions[idx * 3 + 2];
    lines.push(`${sym} ${px.toFixed(8)} ${py.toFixed(8)} ${pz.toFixed(8)}`);
  }
  return lines.join('\n') + '\n';
}

export function downloadFrameStructure(
  opts: FrameStructureExportOptions & { filename?: string },
): void {
  const content = serializeFrameStructure(opts);
  const stepInt = Number.isFinite(opts.step) ? Math.round(opts.step) : 0;
  const base = studioSanitizeFilename(opts.formula || 'lupine-frame', 'lupine-frame');
  const defaultName =
    opts.format === 'poscar'
      ? `${base}_step${stepInt}.poscar`
      : `${base}_step${stepInt}.extxyz`;
  const finalName = opts.filename || defaultName;
  const blob = new Blob([content], { type: 'text/plain;charset=utf-8' });
  studioTriggerBlobDownload(blob, finalName);
}
