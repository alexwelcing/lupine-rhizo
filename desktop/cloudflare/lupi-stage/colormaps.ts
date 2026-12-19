/**
 * 8-Mode Scientific Colormap Engine & HUD Histogram Colorbar for Lupi Stage:
 * - Continuous perceptually uniform ramps:
 *     * 'calm_gamma'   -> Turbo (Mikhailov degree-5 polynomial)
 *     * 't4_force'     -> Inferno (17-node perceptual LUT)
 *     * 'displacement' -> Viridis (17-node perceptual LUT)
 *     * 'force_mag'    -> Viridis (17-node perceptual LUT)
 *     * 'coordination' -> Cividis (17-node CVD-safe perceptual LUT)
 * - Categorical structural / defect palettes:
 *     * 'crystal_phase' -> phaseIndexToRgb (0=FCC, 1=HCP, 2=BCC, 3=ICO, 4=Diamond, 5=Disordered)
 *     * 'wigner_seitz'  -> defectRoleToRgb (0=Bulk, 1=DisplacedShell, 2=Interstitial, 3=Vacancy)
 *     * 'species'       -> CPK element fallbackRgb
 * - drawColorbarHud: rounded dark-glass card, 16-bin tinted distribution spark-histogram,
 *   continuous gradient or categorical swatches, min/max ticks, and optional tau threshold marker.
 */

export type ColormapMode =
  | 'species'
  | 'calm_gamma'
  | 't4_force'
  | 'displacement'
  | 'force_mag'
  | 'coordination'
  | 'crystal_phase'
  | 'wigner_seitz';

const CMAP_INFERNO_17 = new Float32Array([
  0.0015, 0.0005, 0.0139,
  0.0377, 0.0283, 0.1279,
  0.1131, 0.0470, 0.2723,
  0.2170, 0.0399, 0.3829,
  0.3163, 0.0534, 0.4251,
  0.4146, 0.0853, 0.4326,
  0.5128, 0.1246, 0.4203,
  0.6114, 0.1618, 0.3912,
  0.7064, 0.2028, 0.3435,
  0.7943, 0.2544, 0.2795,
  0.8692, 0.3227, 0.2041,
  0.9275, 0.4097, 0.1302,
  0.9663, 0.5126, 0.0650,
  0.9866, 0.6263, 0.0356,
  0.9874, 0.7462, 0.1439,
  0.9644, 0.8707, 0.3189,
  0.9884, 0.9984, 0.6449,
]);

const CMAP_VIRIDIS_17 = new Float32Array([
  0.2670, 0.0049, 0.3294,
  0.2823, 0.0949, 0.4173,
  0.2788, 0.1755, 0.4834,
  0.2589, 0.2515, 0.5247,
  0.2297, 0.3224, 0.5457,
  0.1994, 0.3876, 0.5546,
  0.1727, 0.4488, 0.5579,
  0.1490, 0.5081, 0.5573,
  0.1276, 0.5669, 0.5506,
  0.1206, 0.6258, 0.5335,
  0.1579, 0.6838, 0.4999,
  0.2461, 0.7389, 0.4484,
  0.3692, 0.7889, 0.3829,
  0.5178, 0.8312, 0.2981,
  0.6826, 0.8654, 0.1998,
  0.8456, 0.8913, 0.1097,
  0.9932, 0.9062, 0.1439,
]);

const CMAP_CIVIDIS_17 = new Float32Array([
  0.0000, 0.1351, 0.3048,
  0.0000, 0.1849, 0.3809,
  0.0861, 0.2323, 0.4284,
  0.1930, 0.2788, 0.4239,
  0.2678, 0.3262, 0.4216,
  0.3352, 0.3737, 0.4257,
  0.3999, 0.4215, 0.4357,
  0.4628, 0.4701, 0.4508,
  0.5258, 0.5198, 0.4673,
  0.5904, 0.5706, 0.4754,
  0.6584, 0.6230, 0.4716,
  0.7289, 0.6773, 0.4578,
  0.8012, 0.7336, 0.4337,
  0.8744, 0.7918, 0.3970,
  0.9465, 0.8520, 0.3435,
  0.9957, 0.9141, 0.2695,
  0.9957, 0.9740, 0.2199,
]);

// 0=FCC emerald/teal, 1=HCP coral/apricot stacking fault, 2=BCC azure/sky,
// 3=ICO gold, 4=Diamond mint, 5=Disordered slate/magenta
const CMAP_PHASE_PALETTE: ReadonlyArray<readonly [number, number, number]> = [
  [0.122, 0.780, 0.620], // 0 FCC emerald/teal
  [1.000, 0.561, 0.341], // 1 HCP coral/apricot
  [0.239, 0.659, 0.980], // 2 BCC azure/sky
  [0.961, 0.800, 0.220], // 3 ICO gold
  [0.522, 0.941, 0.741], // 4 Diamond mint
  [0.761, 0.380, 0.741], // 5 Disordered slate/magenta
];

// 0=Bulk muted slate, 1=DisplacedShell apricot, 2=Interstitial vivid rust-crimson, 3=Vacancy electric aqua
const CMAP_DEFECT_PALETTE: ReadonlyArray<readonly [number, number, number]> = [
  [0.420, 0.529, 0.561], // 0 Bulk muted slate
  [1.000, 0.694, 0.435], // 1 DisplacedShell apricot
  [0.910, 0.259, 0.149], // 2 Interstitial vivid rust-crimson
  [0.251, 0.949, 0.820], // 3 Vacancy electric aqua
];

function cmapClamp01(v: number): number {
  return v <= 0 ? 0 : v >= 1 ? 1 : v;
}

function cmapTurbo(tIn: number): [number, number, number] {
  const x = cmapClamp01(tIn);
  const r = 0.13572138 + x * (4.61539260 + x * (-42.66032258 + x * (132.13108234 + x * (-152.94239396 + x * 59.28637943))));
  const g = 0.09140261 + x * (2.19418839 + x * (4.84296658 + x * (-14.18503333 + x * (4.27729857 + x * 2.82956604))));
  const b = 0.10667330 + x * (12.64194608 + x * (-60.58204836 + x * (110.36276771 + x * (-89.90310912 + x * 27.34824973))));
  return [cmapClamp01(r), cmapClamp01(g), cmapClamp01(b)];
}

function cmapSampleLut17(lut: Float32Array, tIn: number): [number, number, number] {
  const s = cmapClamp01(tIn) * 16;
  const idx = Math.min(15, Math.floor(s));
  const f = s - idx;
  const a = idx * 3;
  const b = a + 3;
  return [
    cmapClamp01(lut[a] + (lut[b] - lut[a]) * f),
    cmapClamp01(lut[a + 1] + (lut[b + 1] - lut[a + 1]) * f),
    cmapClamp01(lut[a + 2] + (lut[b + 2] - lut[a + 2]) * f),
  ];
}

export function phaseIndexToRgb(phaseIdx: number): [number, number, number] {
  const i = Number.isFinite(phaseIdx) ? Math.round(phaseIdx) : 5;
  const c = CMAP_PHASE_PALETTE[i >= 0 && i < CMAP_PHASE_PALETTE.length ? i : 5];
  return [c[0], c[1], c[2]];
}

export function defectRoleToRgb(roleIdx: number): [number, number, number] {
  const i = Number.isFinite(roleIdx) ? Math.round(roleIdx) : 0;
  const clamped = i < 0 ? 0 : i >= CMAP_DEFECT_PALETTE.length ? CMAP_DEFECT_PALETTE.length - 1 : i;
  const c = CMAP_DEFECT_PALETTE[clamped];
  return [c[0], c[1], c[2]];
}

export function mapScalarToRgb(
  mode: ColormapMode,
  value: number,
  minVal: number,
  maxVal: number,
  fallbackRgb: readonly [number, number, number],
): [number, number, number] {
  if (mode === 'species') {
    return [fallbackRgb[0], fallbackRgb[1], fallbackRgb[2]];
  }
  if (mode === 'crystal_phase') {
    return phaseIndexToRgb(value);
  }
  if (mode === 'wigner_seitz') {
    return defectRoleToRgb(value);
  }
  if (!Number.isFinite(value)) {
    return [fallbackRgb[0], fallbackRgb[1], fallbackRgb[2]];
  }

  const lo = Number.isFinite(minVal) ? minVal : 0;
  const hi = Number.isFinite(maxVal) ? maxVal : lo + 1;
  const span = hi - lo;
  const t = span > 1e-12 ? cmapClamp01((value - lo) / span) : 0;

  if (mode === 'calm_gamma') return cmapTurbo(t);
  if (mode === 't4_force') return cmapSampleLut17(CMAP_INFERNO_17, t);
  if (mode === 'coordination') return cmapSampleLut17(CMAP_CIVIDIS_17, t);
  return cmapSampleLut17(CMAP_VIRIDIS_17, t);
}

function cmapRgbCss(rgb: readonly [number, number, number], alpha = 1): string {
  const r = Math.round(cmapClamp01(rgb[0]) * 255);
  const g = Math.round(cmapClamp01(rgb[1]) * 255);
  const b = Math.round(cmapClamp01(rgb[2]) * 255);
  return alpha >= 0.999 ? `rgb(${r},${g},${b})` : `rgba(${r},${g},${b},${alpha.toFixed(3)})`;
}

function cmapFormatTick(v: number): string {
  if (!Number.isFinite(v)) return '0';
  const av = Math.abs(v);
  if (av === 0) return '0';
  if (av >= 1000 || av < 0.001) return v.toExponential(1);
  if (av >= 100) return v.toFixed(0);
  if (av >= 10) return v.toFixed(1);
  if (av >= 1) return v.toFixed(2);
  return v.toFixed(3);
}

function cmapRoundRectPath(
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

function cmapResample16Bins(hist: ArrayLike<number>): Float64Array {
  const bins = new Float64Array(16);
  const n = hist ? hist.length : 0;
  if (n <= 0) return bins;
  if (n === 16) {
    for (let i = 0; i < 16; i++) {
      const v = hist[i];
      bins[i] = Number.isFinite(v) && v > 0 ? v : 0;
    }
    return bins;
  }
  for (let i = 0; i < n; i++) {
    const v = hist[i];
    if (Number.isFinite(v) && v > 0) {
      const dst = Math.min(15, Math.floor((i * 16) / n));
      bins[dst] += v;
    }
  }
  return bins;
}

export function drawColorbarHud(
  ctx: CanvasRenderingContext2D,
  opts: {
    mode: ColormapMode;
    label: string;
    unit: string;
    minVal: number;
    maxVal: number;
    threshold?: number | null;
    histogram: ArrayLike<number>;
    x: number;
    y: number;
    width: number;
    height: number;
  },
): void {
  const { x, y, width, height } = opts;
  if (!ctx || width <= 16 || height <= 16) return;

  const s = Math.max(0.82, Math.min(4.5, height / 74));
  const padX = Math.round(10 * s);
  const padY = Math.round(7 * s);
  const innerX = x + padX;
  const innerW = Math.max(12, width - padX * 2);

  ctx.save();

  // 1. Sharp rectilinear obsidian specimen plaque + corner field-note L-ticks
  ctx.beginPath();
  ctx.rect(x, y, width, height);
  ctx.fillStyle = 'rgba(11, 19, 27, 0.93)';
  ctx.fill();
  ctx.lineWidth = Math.max(1, 1.0 * s);
  ctx.strokeStyle = 'rgba(151, 164, 181, 0.38)';
  ctx.stroke();

  const tick = Math.round(4.5 * s);
  ctx.strokeStyle = 'rgba(242, 244, 247, 0.52)';
  ctx.lineWidth = Math.max(1, 1.0 * s);
  ctx.beginPath();
  ctx.moveTo(x, y + tick); ctx.lineTo(x, y); ctx.lineTo(x + tick, y);
  ctx.moveTo(x + width - tick, y); ctx.lineTo(x + width, y); ctx.lineTo(x + width, y + tick);
  ctx.moveTo(x, y + height - tick); ctx.lineTo(x, y + height); ctx.lineTo(x + tick, y + height);
  ctx.moveTo(x + width - tick, y + height); ctx.lineTo(x + width, y + height); ctx.lineTo(x + width, y + height - tick);
  ctx.stroke();

  // 2. Title & unit row
  const titleFontPx = Math.round(10.5 * s);
  const subFontPx = Math.round(9.5 * s);
  const headerY = y + padY + titleFontPx * 0.82;
  ctx.font = `600 ${titleFontPx}px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace`;
  ctx.textBaseline = 'alphabetic';
  ctx.textAlign = 'left';
  ctx.fillStyle = '#f2f4f7';
  const labelStr = (opts.label || opts.mode).toUpperCase();
  const labelW = ctx.measureText(labelStr).width;
  ctx.fillText(labelStr, innerX, headerY);

  if (opts.unit && opts.mode !== 'crystal_phase' && opts.mode !== 'wigner_seitz') {
    ctx.font = `500 ${subFontPx}px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace`;
    if (labelW + ctx.measureText(opts.unit).width + 8 * s <= innerW) {
      ctx.textAlign = 'right';
      ctx.fillStyle = '#97a4b5';
      ctx.fillText(opts.unit, innerX + innerW, headerY);
    }
  }

  // Geometry of 16-bin spark-histogram, ramp bar, and bottom tick labels
  const tickRowH = Math.round(12 * s);
  const barH = Math.max(Math.round(8 * s), Math.round(height * 0.14));
  const barY = y + height - padY - tickRowH - barH;
  const histTop = y + padY + titleFontPx + Math.round(4 * s);
  const histBottom = barY - Math.max(2, Math.round(2.5 * s));
  const histH = Math.max(0, histBottom - histTop);

  const isPhase = opts.mode === 'crystal_phase';
  const isDefect = opts.mode === 'wigner_seitz';
  const lo = Number.isFinite(opts.minVal) ? opts.minVal : 0;
  const hi = Number.isFinite(opts.maxVal) && opts.maxVal > lo ? opts.maxVal : lo + 1;

  // 3. 16-bin distribution spark-histogram above gradient bar
  if (histH >= 4) {
    const bins16 = cmapResample16Bins(opts.histogram);
    let maxCount = 0;
    for (let i = 0; i < 16; i++) {
      if (bins16[i] > maxCount) maxCount = bins16[i];
    }
    if (maxCount > 0) {
      const slotW = innerW / 16;
      const gap = Math.min(slotW * 0.22, 1.8 * s);
      for (let i = 0; i < 16; i++) {
        const c = bins16[i];
        if (c <= 0) continue;
        const norm = Math.sqrt(c / maxCount);
        const bh = Math.max(1.5 * s, norm * histH);
        const bx = innerX + i * slotW + gap * 0.5;
        const bw = Math.max(1, slotW - gap);
        const by = histBottom - bh;
        const sampleVal = isPhase
          ? Math.min(5, Math.floor((i * 6) / 16))
          : isDefect
            ? Math.min(3, Math.floor((i * 4) / 16))
            : lo + ((i + 0.5) / 16) * (hi - lo);
        const rgb = mapScalarToRgb(opts.mode, sampleVal, lo, hi, [0.475, 0.902, 0.761]);
        ctx.fillStyle = cmapRgbCss(rgb, 0.78);
        ctx.fillRect(bx, by, bw, bh);
        ctx.fillStyle = cmapRgbCss(rgb, 1.0);
        ctx.fillRect(bx, by, bw, Math.min(bh, Math.max(1, 1.3 * s)));
      }
    }
  }

  // 4. Gradient ramp OR discrete categorical swatches + bottom ticks
  const tickY = barY + barH + Math.round(10.5 * s);
  ctx.font = `500 ${subFontPx}px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace`;

  if (isPhase || isDefect) {
    const labels = isPhase
      ? ['FCC', 'HCP', 'BCC', 'ICO', 'DIA', 'DIS']
      : ['Bulk', 'Shell', 'Int', 'Vac'];
    const nCat = labels.length;
    const catW = innerW / nCat;
    const gap = Math.min(2.5 * s, catW * 0.12);
    for (let k = 0; k < nCat; k++) {
      const rgb = isPhase ? phaseIndexToRgb(k) : defectRoleToRgb(k);
      const sx = innerX + k * catW + gap * 0.5;
      const sw = Math.max(2, catW - gap);
      cmapRoundRectPath(ctx, sx, barY, sw, barH, 0);
      ctx.fillStyle = cmapRgbCss(rgb, 1);
      ctx.fill();
      ctx.fillStyle = '#d3dbe5';
      ctx.textAlign = 'center';
      ctx.fillText(labels[k], sx + sw * 0.5, tickY);
    }
  } else {
    const grad = ctx.createLinearGradient(innerX, 0, innerX + innerW, 0);
    const stops = 32;
    for (let i = 0; i <= stops; i++) {
      const u = i / stops;
      const v = lo + u * (hi - lo);
      const rgb = mapScalarToRgb(
        opts.mode === 'species' ? 'calm_gamma' : opts.mode,
        v,
        lo,
        hi,
        [0.475, 0.902, 0.761],
      );
      grad.addColorStop(u, cmapRgbCss(rgb, 1));
    }
    cmapRoundRectPath(ctx, innerX, barY, innerW, barH, 0);
    ctx.fillStyle = grad;
    ctx.fill();
    ctx.lineWidth = Math.max(0.8, 0.9 * s);
    ctx.strokeStyle = 'rgba(242, 244, 247, 0.28)';
    ctx.stroke();

    // Min / Max ticks
    ctx.fillStyle = '#b9c5d3';
    ctx.textAlign = 'left';
    ctx.fillText(cmapFormatTick(lo), innerX, tickY);
    ctx.textAlign = 'right';
    ctx.fillText(cmapFormatTick(hi), innerX + innerW, tickY);

    // 5. Optional tau threshold marker
    if (
      opts.threshold !== undefined &&
      opts.threshold !== null &&
      Number.isFinite(opts.threshold) &&
      hi > lo
    ) {
      const uTau = cmapClamp01((opts.threshold - lo) / (hi - lo));
      const tx = innerX + uTau * innerW;

      ctx.strokeStyle = '#e58a54';
      ctx.lineWidth = Math.max(1.2, 1.5 * s);
      ctx.beginPath();
      ctx.moveTo(tx, Math.min(barY - 2 * s, histTop + Math.max(0, histH * 0.15)));
      ctx.lineTo(tx, barY + barH + 2 * s);
      ctx.stroke();

      // Crisp downward pointer triangle above bar
      const tri = 3.2 * s;
      ctx.fillStyle = '#e58a54';
      ctx.beginPath();
      ctx.moveTo(tx, barY + 0.5 * s);
      ctx.lineTo(tx - tri, barY - tri * 1.25);
      ctx.lineTo(tx + tri, barY - tri * 1.25);
      ctx.closePath();
      ctx.fill();

      // Tau label centered (clamped away from min/max edge collisions)
      const tauText = `\u03c4=${cmapFormatTick(opts.threshold)}`;
      const tw = ctx.measureText(tauText).width;
      const minTx = innerX + ctx.measureText(cmapFormatTick(lo)).width + 6 * s + tw * 0.5;
      const maxTx = innerX + innerW - ctx.measureText(cmapFormatTick(hi)).width - 6 * s - tw * 0.5;
      if (minTx <= maxTx) {
        const lx = Math.max(minTx, Math.min(maxTx, tx));
        ctx.textAlign = 'center';
        ctx.fillStyle = '#e58a54';
        ctx.fillText(tauText, lx, tickY);
      }
    }
  }

  ctx.restore();
}
