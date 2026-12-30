/**
 * Chemistry, Crystallographic MIC, Topological Defect, & Metrology Kernels for Lupi Stage:
 * - Triclinic Bravais minimum-image convention (MIC) & reciprocal [hkl] plane normals
 * - Periodic supercell expansion ('1x1x1', 'ghost_shell' within 3.2 Å, '2x2x2')
 * - Molecular & periodic distance bond perception + coordination counts
 * - 8-nearest-neighbor Quilez analytic contact occlusion bake (periodic MIC aware)
 * - Wigner–Seitz empty-site vacancy, split-interstitial/crowdion, & displaced-shell isolation
 * - Adaptive Common Neighbor Analysis (CNA) + tetrahedral local crystal phase classifier
 *   (0=FCC, 1=HCP, 2=BCC, 3=ICO, 4=Diamond, 5=Disordered)
 * - 2/3/4-atom triclinic MIC distance, bond-angle, IUPAC dihedral metrology & g(r) RDF
 * - PS4 / SiO4 coordination tetrahedra detection & CPU spatial-hash ray-cast atom picker
 */

import { getElementSpec } from './elements.ts';
import type { SupercellMode } from './types.ts';

export const BOND_KIND_COVALENT = 0;
export const BOND_KIND_COORDINATION = 1;
export const BOND_KIND_IONIC = 2;

export const BOND_KIND_RADIUS_SCALE = [1.0, 0.60, 0.45] as const;
/** Shader style code: 3 = solid, 2 = dashed coordination, 1 = dotted ionic, 4 = tapered displacement filament */
export const BOND_KIND_STYLE_CODE = [3.0, 2.0, 1.0] as const;

export const CONTACT_OCCLUSION_NEIGHBORS = 8;
export const CONTACT_TEXTURE_WIDTH = 2048;

const MOLECULAR_RECIPE_MAX_ATOMS = 2000;
const DEFAULT_BOND_TOLERANCE = 0.45;
const CLASH_FLOOR_A = 0.40;
const CLASH2 = CLASH_FLOOR_A * CLASH_FLOOR_A;
const ION_CONTACT_MARGIN_A = 0.35;
const METAL_METAL_SLACK_A = 0.25;
const METAL_HYDRIDE_SLACK_A = 0.30;
const HAPTIC_TRIM_RATIO = 1.15;
const METAL_COORDINATION_CAP = 12;
const ION_DONOR_PRECEDENCE_A = 0.15;
const ACUTE_ANGLE_COS2 = 0.5;
const GRID_MAX_CELL_A = 6.0;

const CLS_H = 0;
const CLS_COV = 1;
const CLS_ION = 2;
const CLS_METAL = 3;
const CLS_INERT = 4;

const ION_Z = new Set([3, 11, 19, 37, 55, 87, 12, 20, 38, 56, 88]);
const INERT_Z = new Set([2, 10, 18, 86]);
const HIGH_SPIN_RADII: Record<number, number> = { 25: 1.61, 26: 1.52, 27: 1.50 };

const ION_RADII: Record<number, number> = {
  3: 0.76, 11: 1.02, 19: 1.38, 37: 1.52, 55: 1.67, 87: 1.80,
  12: 0.72, 20: 1.00, 38: 1.18, 56: 1.35, 88: 1.48,
};

const DONOR_RADII: Record<number, number> = {
  8: 1.40, 9: 1.33, 17: 1.81, 35: 1.96, 53: 2.20, 16: 1.84, 7: 1.46, 15: 2.12,
};

const VALENCE_CAPS: Record<number, number> = {
  1: 1, 4: 4, 5: 4, 6: 4, 7: 4, 8: 3, 9: 1,
  13: 6, 31: 6, 49: 6, 81: 6,
  14: 6, 32: 6, 50: 6, 82: 6,
  15: 6, 33: 6, 51: 6, 83: 6,
  16: 6, 34: 6, 52: 6, 84: 6,
  17: 7, 35: 7, 53: 7,
  54: 8, 36: 2,
};

const OX_OR_F = new Set([8, 9]);
const F_ONLY = new Set([9]);
const PARTNER_RULES: Record<number, { allowed: Set<number>; limit: number }> = {
  17: { allowed: OX_OR_F, limit: 1 },
  35: { allowed: OX_OR_F, limit: 1 },
  53: { allowed: OX_OR_F, limit: 1 },
  54: { allowed: OX_OR_F, limit: 0 },
  36: { allowed: F_ONLY, limit: 0 },
};

const ION_COORDINATION_CAPS: Record<number, number> = {
  3: 6, 12: 6, 11: 8, 20: 8, 19: 10, 38: 10, 37: 12, 55: 12, 87: 12, 56: 12, 88: 12,
};

function isCoordinatingMetal(z: number): boolean {
  return (z >= 21 && z <= 30) || (z >= 39 && z <= 48) || (z >= 57 && z <= 80) || (z >= 89 && z <= 112);
}

function elementClass(z: number): number {
  if (z === 1) return CLS_H;
  if (ION_Z.has(z)) return CLS_ION;
  if (INERT_Z.has(z)) return CLS_INERT;
  if (isCoordinatingMetal(z)) return CLS_METAL;
  return CLS_COV;
}

function covalentRadius(z: number): number {
  return getElementSpec(z).radius;
}

function metalRadius(z: number): number {
  return HIGH_SPIN_RADII[z] ?? covalentRadius(z);
}

// ─── Triclinic Bravais Cell & Minimum-Image Convention ────

export interface TriclinicCell {
  h: Float64Array;          // 9 floats row-major [ax,ay,az, bx,by,bz, cx,cy,cz]
  inv: Float64Array | null; // 9 floats row-major H^-1 (s = r * H^-1), null if singular
  pbc: [boolean, boolean, boolean];
  hasPbc: boolean;
  isOrthorhombic: boolean;
  volume: number;
  perpWidths: [number, number, number];
  layers: BoxLayers | null;
}

// Match lupine-atomistic's restricted triclinic box. Periodic rows come
// first. The original row numbers are kept for returning the image shift.
interface BoxLayers {
  axes: number[];
  normal: Float64Array;
  height: Float64Array;
  radius: number;
}

function boxLayers(h: Float64Array, pbc: boolean[]): BoxLayers {
  const axes = [0, 1, 2].filter(i => pbc[i]);
  const normal = new Float64Array(9);
  const height = new Float64Array(3);
  for (let i = 0; i < axes.length; i++) {
    const row = 3 * axes[i];
    let x = h[row], y = h[row + 1], z = h[row + 2];
    for (let j = 0; j < 3 * i; j += 3) {
      const proj = x * normal[j] + y * normal[j + 1] + z * normal[j + 2];
      x -= proj * normal[j]; y -= proj * normal[j + 1]; z -= proj * normal[j + 2];
    }
    const d = Math.sqrt(x * x + y * y + z * z);
    if (!(d > 1e-12) || !Number.isFinite(d)) throw new RangeError('Degenerate periodic box height');
    height[i] = d;
    normal[3 * i] = x / d;
    normal[3 * i + 1] = y / d;
    normal[3 * i + 2] = z / d;
  }
  const radius = 0.5 * Math.sqrt(height[0] ** 2 + height[1] ** 2 + height[2] ** 2);
  const maxRadius = Math.max(radius, height[0]);
  let work = 1;
  for (let i = 1; i < axes.length; i++) work *= Math.ceil(2 * maxRadius / height[i]) + 3;
  if (!Number.isFinite(work) || work > 65536) throw new RangeError('Excessive periodic layers');
  return { axes, normal, height, radius };
}

// Rust f64::round breaks half-period ties away from zero.
function roundedShift(value: number): number {
  return Math.sign(value) * Math.round(Math.abs(value)) || 0;
}

function layerCenter(layers: BoxLayers, i: number, x: number, y: number, z: number): number {
  if (i >= layers.axes.length) return 0;
  const n = layers.normal;
  const j = 3 * i;
  const center = -(x * n[j] + y * n[j + 1] + z * n[j + 2]) / layers.height[i];
  // Incrementing an index outside JS's safe integer range can fail to progress.
  if (!(Math.abs(center) <= Number.MAX_SAFE_INTEGER - 65536)) {
    throw new RangeError('Unrepresentable periodic image shift');
  }
  return center;
}

export function pbcBitsToMask(pbcBits: number): [boolean, boolean, boolean] {
  const m = pbcBits & 7;
  return [(m & 1) !== 0, (m & 2) !== 0, (m & 4) !== 0];
}

export function parseTriclinicCell(
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
): TriclinicCell | null {
  if (!cell || cell.length < 9) return null;
  const h = new Float64Array(9);
  for (let i = 0; i < 9; i++) {
    const v = Number(cell[i]);
    if (!Number.isFinite(v)) return null;
    h[i] = v;
  }

  const a0 = h[0], a1 = h[1], a2 = h[2];
  const b0 = h[3], b1 = h[4], b2 = h[5];
  const c0 = h[6], c1 = h[7], c2 = h[8];

  const cf00 = b1 * c2 - b2 * c1;
  const cf01 = -(b0 * c2 - b2 * c0);
  const cf02 = b0 * c1 - b1 * c0;
  const cf10 = -(a1 * c2 - a2 * c1);
  const cf11 = a0 * c2 - a2 * c0;
  const cf12 = -(a0 * c1 - a1 * c0);
  const cf20 = a1 * b2 - a2 * b1;
  const cf21 = -(a0 * b2 - a2 * b0);
  const cf22 = a0 * b1 - a1 * b0;

  const det = a0 * cf00 + a1 * cf01 + a2 * cf02;
  const volume = Math.abs(det);
  if (!Number.isFinite(volume) || volume <= 1e-6) {
    return {
      h,
      inv: null,
      pbc: [false, false, false],
      hasPbc: false,
      isOrthorhombic: false,
      volume: 0,
      perpWidths: [0, 0, 0],
      layers: null,
    };
  }

  const idet = 1.0 / det;
  const inv = new Float64Array([
    cf00 * idet, cf10 * idet, cf20 * idet,
    cf01 * idet, cf11 * idet, cf21 * idet,
    cf02 * idet, cf12 * idet, cf22 * idet,
  ]);

  const g0 = Math.hypot(inv[0], inv[3], inv[6]);
  const g1 = Math.hypot(inv[1], inv[4], inv[7]);
  const g2 = Math.hypot(inv[2], inv[5], inv[8]);
  const perpWidths: [number, number, number] = [
    g0 > 1e-12 ? 1.0 / g0 : 0,
    g1 > 1e-12 ? 1.0 / g1 : 0,
    g2 > 1e-12 ? 1.0 / g2 : 0,
  ];

  const pbc: [boolean, boolean, boolean] = pbcMask
    ? [Boolean(pbcMask[0]), Boolean(pbcMask[1]), Boolean(pbcMask[2])]
    : [true, true, true];
  const hasPbc = pbc[0] || pbc[1] || pbc[2];
  const offDiag = Math.abs(a1) + Math.abs(a2) + Math.abs(b0) + Math.abs(b2) + Math.abs(c0) + Math.abs(c1);
  const isOrthorhombic = a0 > 1e-6 && b1 > 1e-6 && c2 > 1e-6 && offDiag === 0;
  const layers = hasPbc && !isOrthorhombic ? boxLayers(h, pbc) : null;
  return { h, inv, pbc, hasPbc, isOrthorhombic, volume, perpWidths, layers };
}

/** Infer whether cell coordinates start at [0,0,0] or are centered around [0,0,0] (origin = -0.5*(a+b+c)). */
export function inferCellOrigin(
  tc: TriclinicCell,
  positions?: ArrayLike<number> | null,
  natoms = 0,
): [number, number, number] {
  const h = tc.h;
  const hx = (h[0] + h[3] + h[6]) * 0.5;
  const hy = (h[1] + h[4] + h[7]) * 0.5;
  const hz = (h[2] + h[5] + h[8]) * 0.5;
  if (!positions || natoms <= 0) return [0, 0, 0];
  let cx = 0, cy = 0, cz = 0, cnt = 0;
  for (let i = 0; i < natoms; i++) {
    const x = positions[3 * i], y = positions[3 * i + 1], z = positions[3 * i + 2];
    if (Number.isFinite(x + y + z)) {
      cx += x; cy += y; cz += z; cnt++;
    }
  }
  if (cnt === 0) return [0, 0, 0];
  cx /= cnt; cy /= cnt; cz /= cnt;
  const dZero = Math.hypot(cx, cy, cz);
  const dHalf = Math.hypot(cx - hx, cy - hy, cz - hz);
  return dZero < dHalf * 0.65 ? [-hx, -hy, -hz] : [0, 0, 0];
}

/**
 * Zero-allocation triclinic MIC displacement `b - a`.
 * Writes `[dx, dy, dz, d2, shiftA, shiftB, shiftC]` into `out` and returns `d2`.
 */
export function micDeltaInto(
  tc: TriclinicCell | null,
  ax: number, ay: number, az: number,
  bx: number, by: number, bz: number,
  out: Float64Array,
): number {
  const rx = bx - ax;
  const ry = by - ay;
  const rz = bz - az;
  if (!tc || !tc.hasPbc || !tc.inv) {
    const d2 = rx * rx + ry * ry + rz * rz;
    out[0] = rx; out[1] = ry; out[2] = rz; out[3] = d2;
    out[4] = 0; out[5] = 0; out[6] = 0;
    return d2;
  }

  const h = tc.h;
  const pbc = tc.pbc;
  if (tc.isOrthorhombic) {
    let dx = rx, dy = ry, dz = rz;
    let s0 = 0, s1 = 0, s2 = 0;
    if (pbc[0]) { s0 = roundedShift(-dx / h[0]); dx += s0 * h[0]; }
    if (pbc[1]) { s1 = roundedShift(-dy / h[4]); dy += s1 * h[4]; }
    if (pbc[2]) { s2 = roundedShift(-dz / h[8]); dz += s2 * h[8]; }
    const d2 = dx * dx + dy * dy + dz * dz;
    out[0] = dx; out[1] = dy; out[2] = dz; out[3] = d2;
    out[4] = s0; out[5] = s1; out[6] = s2;
    return d2;
  }

  const layers = tc.layers!;
  const { axes, radius, height } = layers;
  const a = 3 * axes[0], b = 3 * (axes[1] ?? 0), c = 3 * (axes[2] ?? 0);
  // A z,y,x wrap places the periodic projection inside a rectangular
  // half-diagonal. No closer image can lie beyond its z or y layer bounds.
  let bestX = rx, bestY = ry, bestZ = rz;
  out[4] = 0; out[5] = 0; out[6] = 0;
  for (let i = axes.length - 1; i >= 0; i--) {
    const m = roundedShift(layerCenter(layers, i, bestX, bestY, bestZ));
    const row = 3 * axes[i];
    bestX += m * h[row]; bestY += m * h[row + 1]; bestZ += m * h[row + 2];
    out[4 + axes[i]] = m;
  }
  let bestD2 = bestX * bestX + bestY * bestY + bestZ * bestZ;
  const k0 = layerCenter(layers, 2, rx, ry, rz);
  const halfK = axes.length > 2 ? radius / height[2] : 0;
  const halfJ = axes.length > 1 ? radius / height[1] : 0;
  for (let k = Math.floor(k0 - halfK); k <= Math.ceil(k0 + halfK); k++) {
    const cx = rx + k * h[c], cy = ry + k * h[c + 1], cz = rz + k * h[c + 2];
    const j0 = layerCenter(layers, 1, cx, cy, cz);
    for (let j = Math.floor(j0 - halfJ); j <= Math.ceil(j0 + halfJ); j++) {
      const x = cx + j * h[b], y = cy + j * h[b + 1], z = cz + j * h[b + 2];
      const i = roundedShift(layerCenter(layers, 0, x, y, z));
      const dx = x + i * h[a], dy = y + i * h[a + 1], dz = z + i * h[a + 2];
      const d2 = dx * dx + dy * dy + dz * dz;
      if (d2 < bestD2) {
        bestX = dx; bestY = dy; bestZ = dz; bestD2 = d2;
        out[4 + axes[0]] = i;
        if (axes.length > 1) out[4 + axes[1]] = j || 0;
        if (axes.length > 2) out[4 + axes[2]] = k || 0;
      }
    }
  }
  out[0] = bestX; out[1] = bestY; out[2] = bestZ; out[3] = bestD2;
  return bestD2;
}

export interface MicDeltaResult {
  dx: number;
  dy: number;
  dz: number;
  d2: number;
  distA: number;
  shift: [number, number, number];
  crossed: boolean;
}

const SCRATCH_MIC = new Float64Array(7);

export function micDelta(
  tc: TriclinicCell | null,
  ax: number, ay: number, az: number,
  bx: number, by: number, bz: number,
): MicDeltaResult {
  const d2 = micDeltaInto(tc, ax, ay, az, bx, by, bz, SCRATCH_MIC);
  const s0 = SCRATCH_MIC[4], s1 = SCRATCH_MIC[5], s2 = SCRATCH_MIC[6];
  return {
    dx: SCRATCH_MIC[0],
    dy: SCRATCH_MIC[1],
    dz: SCRATCH_MIC[2],
    d2,
    distA: Math.sqrt(d2),
    shift: [s0, s1, s2],
    crossed: s0 !== 0 || s1 !== 0 || s2 !== 0,
  };
}

/** Exact reciprocal-lattice Miller `(hkl)` plane unit normal in world space. */
export function computeHklPlaneNormal(
  tc: TriclinicCell | null,
  clipHkl?: string | null,
): [number, number, number] | null {
  if (!clipHkl || clipHkl === 'off') return null;
  let mh = 0, mk = 0, ml = 0;
  if (clipHkl === '100') { mh = 1; }
  else if (clipHkl === '110') { mh = 1; mk = 1; }
  else if (clipHkl === '111') { mh = 1; mk = 1; ml = 1; }
  else if (clipHkl === '001') { ml = 1; }
  else return null;

  let nx = mh, ny = mk, nz = ml;
  if (tc && tc.inv) {
    const inv = tc.inv;
    // Reciprocal vectors g_alpha are columns of H^-1
    nx = mh * inv[0] + mk * inv[1] + ml * inv[2];
    ny = mh * inv[3] + mk * inv[4] + ml * inv[5];
    nz = mh * inv[6] + mk * inv[7] + ml * inv[8];
  }
  const len = Math.hypot(nx, ny, nz);
  if (len < 1e-12) return [1, 0, 0];
  return [nx / len, ny / len, nz / len];
}

// ─── Periodic Neighbor Pairs (Cartesian + Fractional Slab Spatial Hash) ──

export interface NeighborPairs {
  count: number;
  i: Int32Array;
  j: Int32Array;
  d2: Float64Array;
  dx: Float64Array;
  dy: Float64Array;
  dz: Float64Array;
  crossed: Uint8Array;
}

function wrapMod(v: number, m: number): number {
  const r = v % m;
  return r < 0 ? r + m : r;
}

export function neighborPairs(
  positions: ArrayLike<number>,
  natoms: number,
  reach: number,
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
): NeighborPairs {
  let capacity = Math.max(64, natoms * 16);
  let pi = new Int32Array(capacity);
  let pj = new Int32Array(capacity);
  let pd = new Float64Array(capacity);
  let pdx = new Float64Array(capacity);
  let pdy = new Float64Array(capacity);
  let pdz = new Float64Array(capacity);
  let pcr = new Uint8Array(capacity);
  let count = 0;

  const empty = (): NeighborPairs => ({
    count: 0,
    i: pi.subarray(0, 0),
    j: pj.subarray(0, 0),
    d2: pd.subarray(0, 0),
    dx: pdx.subarray(0, 0),
    dy: pdy.subarray(0, 0),
    dz: pdz.subarray(0, 0),
    crossed: pcr.subarray(0, 0),
  });

  if (!(natoms >= 2) || !(reach > 0) || !Number.isFinite(reach)) return empty();

  const pushPair = (a: number, b: number, d2: number, dx: number, dy: number, dz: number, cr: number) => {
    if (count === capacity) {
      capacity *= 2;
      const growI = new Int32Array(capacity); growI.set(pi); pi = growI;
      const growJ = new Int32Array(capacity); growJ.set(pj); pj = growJ;
      const growD = new Float64Array(capacity); growD.set(pd); pd = growD;
      const growX = new Float64Array(capacity); growX.set(pdx); pdx = growX;
      const growY = new Float64Array(capacity); growY.set(pdy); pdy = growY;
      const growZ = new Float64Array(capacity); growZ.set(pdz); pdz = growZ;
      const growC = new Uint8Array(capacity); growC.set(pcr); pcr = growC;
    }
    pi[count] = a;
    pj[count] = b;
    pd[count] = d2;
    pdx[count] = dx;
    pdy[count] = dy;
    pdz[count] = dz;
    pcr[count] = cr;
    count++;
  };

  const tc = parseTriclinicCell(cell, pbcMask);
  const reach2 = reach * reach;
  const micBuf = new Float64Array(7);

  if (tc && tc.hasPbc && tc.inv) {
    const binCut = reach * 1.00001;
    const pBins: [number, number, number] = [1, 1, 1];
    let smallAxis = false;
    for (let ax = 0; ax < 3; ax++) {
      if (tc.perpWidths[ax] <= 1e-6) smallAxis = true;
      if (tc.pbc[ax]) {
        const nb = Math.max(1, Math.floor(tc.perpWidths[ax] / binCut));
        pBins[ax] = nb;
        if (nb < 3) smallAxis = true;
      }
    }

    if (natoms <= 128 || smallAxis) {
      for (let a = 0; a < natoms; a++) {
        const ax = positions[3 * a], ay = positions[3 * a + 1], az = positions[3 * a + 2];
        if (!Number.isFinite(ax + ay + az)) continue;
        for (let b = a + 1; b < natoms; b++) {
          const bx = positions[3 * b], by = positions[3 * b + 1], bz = positions[3 * b + 2];
          if (!Number.isFinite(bx + by + bz)) continue;
          const d2 = micDeltaInto(tc, ax, ay, az, bx, by, bz, micBuf);
          if (d2 <= reach2) {
            const cr = (micBuf[4] !== 0 || micBuf[5] !== 0 || micBuf[6] !== 0) ? 1 : 0;
            pushPair(a, b, d2, micBuf[0], micBuf[1], micBuf[2], cr);
          }
        }
      }
      return {
        count,
        i: pi.subarray(0, count),
        j: pj.subarray(0, count),
        d2: pd.subarray(0, count),
        dx: pdx.subarray(0, count),
        dy: pdy.subarray(0, count),
        dz: pdz.subarray(0, count),
        crossed: pcr.subarray(0, count),
      };
    }

    // O(N) perpendicular-slab fractional linked-cell spatial hash
    const inv = tc.inv;
    const head = new Map<string, number>();
    const keys: [number, number, number][] = [];
    const keyMap = new Map<string, number>();
    const next = new Int32Array(natoms).fill(-1);

    for (let a = 0; a < natoms; a++) {
      const rx = positions[3 * a], ry = positions[3 * a + 1], rz = positions[3 * a + 2];
      if (!Number.isFinite(rx + ry + rz)) continue;
      const s = [
        rx * inv[0] + ry * inv[3] + rz * inv[6],
        rx * inv[1] + ry * inv[4] + rz * inv[7],
        rx * inv[2] + ry * inv[5] + rz * inv[8],
      ];
      const k: [number, number, number] = [0, 0, 0];
      for (let ax = 0; ax < 3; ax++) {
        if (tc.pbc[ax]) {
          const nb = pBins[ax];
          k[ax] = Math.min(nb - 1, Math.max(0, Math.floor(wrapMod(s[ax], 1.0) * nb)));
        } else {
          k[ax] = Math.floor((s[ax] * tc.perpWidths[ax]) / binCut);
        }
      }
      const ks = `${k[0]},${k[1]},${k[2]}`;
      if (!keyMap.has(ks)) {
        keyMap.set(ks, keys.length);
        keys.push(k);
      }
      next[a] = head.get(ks) ?? -1;
      head.set(ks, a);
    }

    const axisNbrs = (ax: number, c: number): number[] => {
      if (!tc.pbc[ax]) return [c - 1, c, c + 1];
      const nb = pBins[ax];
      return [wrapMod(c - 1, nb), wrapMod(c, nb), wrapMod(c + 1, nb)];
    };

    for (let ki = 0; ki < keys.length; ki++) {
      const ka = keys[ki];
      const ksa = `${ka[0]},${ka[1]},${ka[2]}`;
      const headA = head.get(ksa) ?? -1;
      if (headA < 0) continue;
      const xs = axisNbrs(0, ka[0]);
      const ys = axisNbrs(1, ka[1]);
      const zs = axisNbrs(2, ka[2]);

      for (const nx of xs) {
        for (const ny of ys) {
          for (const nz of zs) {
            const ksb = `${nx},${ny},${nz}`;
            const kj = keyMap.get(ksb);
            if (kj === undefined || kj < ki) continue;
            const headB = head.get(ksb) ?? -1;
            if (headB < 0) continue;

            if (kj === ki) {
              for (let a = headA; a >= 0; a = next[a]) {
                for (let b = next[a]; b >= 0; b = next[b]) {
                  const lo = a < b ? a : b;
                  const hi = a < b ? b : a;
                  const d2 = micDeltaInto(
                    tc,
                    positions[3 * lo], positions[3 * lo + 1], positions[3 * lo + 2],
                    positions[3 * hi], positions[3 * hi + 1], positions[3 * hi + 2],
                    micBuf,
                  );
                  if (d2 <= reach2) {
                    const cr = (micBuf[4] !== 0 || micBuf[5] !== 0 || micBuf[6] !== 0) ? 1 : 0;
                    pushPair(lo, hi, d2, micBuf[0], micBuf[1], micBuf[2], cr);
                  }
                }
              }
            } else {
              for (let a = headA; a >= 0; a = next[a]) {
                for (let b = headB; b >= 0; b = next[b]) {
                  const lo = a < b ? a : b;
                  const hi = a < b ? b : a;
                  const d2 = micDeltaInto(
                    tc,
                    positions[3 * lo], positions[3 * lo + 1], positions[3 * lo + 2],
                    positions[3 * hi], positions[3 * hi + 1], positions[3 * hi + 2],
                    micBuf,
                  );
                  if (d2 <= reach2) {
                    const cr = (micBuf[4] !== 0 || micBuf[5] !== 0 || micBuf[6] !== 0) ? 1 : 0;
                    pushPair(lo, hi, d2, micBuf[0], micBuf[1], micBuf[2], cr);
                  }
                }
              }
            }
          }
        }
      }
    }

    return {
      count,
      i: pi.subarray(0, count),
      j: pj.subarray(0, count),
      d2: pd.subarray(0, count),
      dx: pdx.subarray(0, count),
      dy: pdy.subarray(0, count),
      dz: pdz.subarray(0, count),
      crossed: pcr.subarray(0, count),
    };
  }

  // Open-boundary Cartesian spatial hash
  const cSize = Math.min(reach, GRID_MAX_CELL_A);
  const span = Math.ceil(reach / cSize);
  const cx = new Int32Array(natoms);
  const cy = new Int32Array(natoms);
  const cz = new Int32Array(natoms);
  const finite = new Uint8Array(natoms);
  let minX = Infinity, minY = Infinity, minZ = Infinity;
  let maxX = -Infinity, maxY = -Infinity, maxZ = -Infinity;

  for (let a = 0; a < natoms; a++) {
    const x = positions[3 * a], y = positions[3 * a + 1], z = positions[3 * a + 2];
    if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(z)) continue;
    finite[a] = 1;
    const gx = Math.floor(x / cSize), gy = Math.floor(y / cSize), gz = Math.floor(z / cSize);
    cx[a] = gx; cy[a] = gy; cz[a] = gz;
    if (gx < minX) minX = gx; if (gx > maxX) maxX = gx;
    if (gy < minY) minY = gy; if (gy > maxY) maxY = gy;
    if (gz < minZ) minZ = gz; if (gz > maxZ) maxZ = gz;
  }
  if (minX === Infinity) return empty();

  const nx = maxX - minX + 1, ny = maxY - minY + 1, nz = maxZ - minZ + 1;
  const dense = nx * ny * nz <= Math.max(4096, natoms * 8);
  const head = dense ? new Int32Array(nx * ny * nz).fill(-1) : null;
  const next = new Int32Array(natoms).fill(-1);
  const sparse = dense ? null : new Map<string, number>();

  for (let a = 0; a < natoms; a++) {
    if (!finite[a]) continue;
    if (head) {
      const c = (cx[a] - minX) + nx * ((cy[a] - minY) + ny * (cz[a] - minZ));
      next[a] = head[c];
      head[c] = a;
    } else {
      const key = `${cx[a]},${cy[a]},${cz[a]}`;
      next[a] = sparse!.get(key) ?? -1;
      sparse!.set(key, a);
    }
  }

  const firstIn = (x: number, y: number, z: number): number => {
    if (head) {
      const ox = x - minX, oy = y - minY, oz = z - minZ;
      if (ox < 0 || oy < 0 || oz < 0 || ox >= nx || oy >= ny || oz >= nz) return -1;
      return head[ox + nx * (oy + ny * oz)];
    }
    return sparse!.get(`${x},${y},${z}`) ?? -1;
  };

  for (let a = 0; a < natoms; a++) {
    if (!finite[a]) continue;
    const x = positions[3 * a], y = positions[3 * a + 1], z = positions[3 * a + 2];
    const start = count;
    for (let dz = -span; dz <= span; dz++) {
      for (let dy = -span; dy <= span; dy++) {
        for (let dx = -span; dx <= span; dx++) {
          for (let b = firstIn(cx[a] + dx, cy[a] + dy, cz[a] + dz); b >= 0; b = next[b]) {
            if (b <= a) continue;
            const ex = positions[3 * b] - x;
            const ey = positions[3 * b + 1] - y;
            const ez = positions[3 * b + 2] - z;
            const d2 = ex * ex + ey * ey + ez * ez;
            if (d2 > reach2) continue;
            pushPair(a, b, d2, ex, ey, ez, 0);
          }
        }
      }
    }
    for (let k = start + 1; k < count; k++) {
      const jk = pj[k], dk = pd[k], xk = pdx[k], yk = pdy[k], zk = pdz[k];
      let m = k - 1;
      while (m >= start && pj[m] > jk) {
        pj[m + 1] = pj[m]; pd[m + 1] = pd[m];
        pdx[m + 1] = pdx[m]; pdy[m + 1] = pdy[m]; pdz[m + 1] = pdz[m];
        m--;
      }
      pj[m + 1] = jk; pd[m + 1] = dk;
      pdx[m + 1] = xk; pdy[m + 1] = yk; pdz[m + 1] = zk;
    }
  }

  return {
    count,
    i: pi.subarray(0, count),
    j: pj.subarray(0, count),
    d2: pd.subarray(0, count),
    dx: pdx.subarray(0, count),
    dy: pdy.subarray(0, count),
    dz: pdz.subarray(0, count),
    crossed: pcr.subarray(0, count),
  };
}

// ─── Periodic Molecular & Crystal Bond Perception ────────────────────────

export interface PerceivedBondGraph {
  count: number;
  pairs: Int32Array;        // [i0, j0, i1, j1, ...]
  kinds: Uint8Array;        // 0 = covalent, 1 = coordination, 2 = ionicContact
  micVectors: Float32Array; // 3 * count: exact MIC vector r_j_image - r_i
  crossed: Uint8Array;      // 1 if bond crosses a periodic boundary
  coordination: Uint16Array;// per-atom perceived coordination count
}

export function perceiveBonds(
  atomicNumbers: ArrayLike<number>,
  positions: ArrayLike<number>,
  natoms: number,
  tolerance = DEFAULT_BOND_TOLERANCE,
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
): PerceivedBondGraph {
  const n = Math.max(0, Math.min(natoms, atomicNumbers.length, Math.floor(positions.length / 3)));
  if (n < 2) {
    return {
      count: 0,
      pairs: new Int32Array(0),
      kinds: new Uint8Array(0),
      micVectors: new Float32Array(0),
      crossed: new Uint8Array(0),
      coordination: new Uint16Array(n),
    };
  }

  if (n > MOLECULAR_RECIPE_MAX_ATOMS) {
    const rcov = new Float64Array(n);
    let maxR = 0;
    for (let a = 0; a < n; a++) {
      rcov[a] = covalentRadius(atomicNumbers[a]);
      if (rcov[a] > maxR) maxR = rcov[a];
    }
    const near = neighborPairs(positions, n, Math.max(CLASH_FLOOR_A, 2 * maxR + tolerance), cell, pbcMask);
    const keep: number[] = [];
    for (let k = 0; k < near.count; k++) {
      const cut = rcov[near.i[k]] + rcov[near.j[k]] + tolerance;
      if (near.d2[k] >= CLASH2 && near.d2[k] <= cut * cut) keep.push(k);
    }
    const cnt = keep.length;
    const pairs = new Int32Array(cnt * 2);
    const micVectors = new Float32Array(cnt * 3);
    const crossed = new Uint8Array(cnt);
    const coordination = new Uint16Array(n);
    for (let m = 0; m < cnt; m++) {
      const k = keep[m];
      const ia = near.i[k], ib = near.j[k];
      pairs[2 * m] = ia;
      pairs[2 * m + 1] = ib;
      micVectors[3 * m] = near.dx[k];
      micVectors[3 * m + 1] = near.dy[k];
      micVectors[3 * m + 2] = near.dz[k];
      crossed[m] = near.crossed[k];
      coordination[ia]++;
      coordination[ib]++;
    }
    return { count: cnt, pairs, kinds: new Uint8Array(cnt), micVectors, crossed, coordination };
  }

  const z = new Int32Array(n);
  const cls = new Uint8Array(n);
  const rcov = new Float64Array(n);
  const rmetal = new Float64Array(n);
  const rion = new Float64Array(n);
  const rdonor = new Float64Array(n).fill(NaN);

  let maxCovH = 0, maxCovNonH = 0, maxMetal = 0, maxIon = 0, maxDonor = 0;
  let hasH = false, hasCovNonH = false, hasMetal = false, hasIon = false, hasDonor = false;

  for (let a = 0; a < n; a++) {
    const za = atomicNumbers[a];
    z[a] = za;
    cls[a] = elementClass(za);
    rcov[a] = covalentRadius(za);
    if (cls[a] === CLS_H) {
      hasH = true;
      maxCovH = Math.max(maxCovH, rcov[a]);
    } else if (cls[a] === CLS_COV) {
      hasCovNonH = true;
      maxCovH = Math.max(maxCovH, rcov[a]);
      maxCovNonH = Math.max(maxCovNonH, rcov[a]);
    } else if (cls[a] === CLS_METAL) {
      hasMetal = true;
      rmetal[a] = metalRadius(za);
      maxMetal = Math.max(maxMetal, rmetal[a]);
    } else if (cls[a] === CLS_ION) {
      hasIon = true;
      rion[a] = ION_RADII[za] ?? rcov[a];
      maxIon = Math.max(maxIon, rion[a]);
    }
    const donor = DONOR_RADII[za];
    if (donor !== undefined) {
      rdonor[a] = donor;
      hasDonor = true;
      maxDonor = Math.max(maxDonor, donor);
    }
  }

  let reach = CLASH_FLOOR_A;
  if (hasH || hasCovNonH) reach = Math.max(reach, 2 * maxCovH + tolerance + 0.2);
  if (hasMetal) {
    reach = Math.max(reach, 2 * maxMetal + METAL_METAL_SLACK_A);
    if (hasCovNonH) reach = Math.max(reach, maxMetal + maxCovNonH + tolerance);
    if (hasH) reach = Math.max(reach, maxMetal + covalentRadius(1) + METAL_HYDRIDE_SLACK_A);
  }
  if (hasIon && hasDonor) reach = Math.max(reach, maxIon + maxDonor + ION_CONTACT_MARGIN_A);

  const near = neighborPairs(positions, n, reach, cell, pbcMask);
  const cap = near.count;
  const ci = new Int32Array(cap);
  const cj = new Int32Array(cap);
  const cd = new Float64Array(cap);
  const cdx = new Float64Array(cap);
  const cdy = new Float64Array(cap);
  const cdz = new Float64Array(cap);
  const ccr = new Uint8Array(cap);
  const cstretch = new Float64Array(cap);
  const ckind = new Uint8Array(cap);
  const alive = new Uint8Array(cap);
  const bridgingBond = new Uint8Array(cap);
  const KIND_METAL_H = 3;
  let m = 0;

  const add = (kIdx: number, kind: number) => {
    const a = near.i[kIdx], b = near.j[kIdx], d2 = near.d2[kIdx];
    const d = Math.sqrt(d2);
    ci[m] = a; cj[m] = b; cd[m] = d;
    cdx[m] = near.dx[kIdx]; cdy[m] = near.dy[kIdx]; cdz[m] = near.dz[kIdx];
    ccr[m] = near.crossed[kIdx];
    cstretch[m] = d / Math.max(1e-4, rcov[a] + rcov[b]);
    ckind[m] = kind;
    alive[m] = 1;
    m++;
  };

  for (let k = 0; k < near.count; k++) {
    const a = near.i[k], b = near.j[k], d2 = near.d2[k];
    if (d2 < CLASH2) continue;
    const ca = cls[a], cb = cls[b];
    if (ca === CLS_INERT || cb === CLS_INERT) continue;
    if ((ca === CLS_H || ca === CLS_COV) && (cb === CLS_H || cb === CLS_COV)) {
      const cut = rcov[a] + rcov[b] + tolerance;
      if (d2 <= cut * cut) add(k, BOND_KIND_COVALENT);
      continue;
    }
    if (ca === CLS_METAL || cb === CLS_METAL) {
      let cut = -1;
      let kind = BOND_KIND_COORDINATION;
      if (ca === CLS_METAL && cb === CLS_METAL) {
        cut = rmetal[a] + rmetal[b] + METAL_METAL_SLACK_A;
      } else {
        const metal = ca === CLS_METAL ? a : b;
        const ligand = ca === CLS_METAL ? b : a;
        if (cls[ligand] === CLS_COV) cut = rmetal[metal] + rcov[ligand] + tolerance;
        else if (cls[ligand] === CLS_H) {
          cut = rmetal[metal] + rcov[ligand] + METAL_HYDRIDE_SLACK_A;
          kind = KIND_METAL_H;
        }
      }
      if (cut > 0 && d2 <= cut * cut) add(k, kind);
      continue;
    }
    if (ca === CLS_ION || cb === CLS_ION) {
      if (ca === CLS_ION && cb === CLS_ION) continue;
      const ion = ca === CLS_ION ? a : b;
      const partner = ca === CLS_ION ? b : a;
      if (!Number.isNaN(rdonor[partner])) {
        const cut = rion[ion] + rdonor[partner] + ION_CONTACT_MARGIN_A;
        if (d2 <= cut * cut) add(k, BOND_KIND_IONIC);
      }
    }
  }

  const total = m;
  const start = new Int32Array(n + 1);
  for (let k = 0; k < total; k++) {
    start[ci[k] + 1]++;
    start[cj[k] + 1]++;
  }
  for (let a = 0; a < n; a++) start[a + 1] += start[a];
  const fill = start.slice(0, n);
  const incident = new Int32Array(2 * total);
  for (let k = 0; k < total; k++) {
    incident[fill[ci[k]]++] = k;
    incident[fill[cj[k]]++] = k;
  }
  const other = (k: number, a: number) => (ci[k] === a ? cj[k] : ci[k]);
  const aliveOfKind = (a: number, kind: number): number[] => {
    const out: number[] = [];
    for (let p = start[a]; p < start[a + 1]; p++) {
      const k = incident[p];
      if (alive[k] && ckind[k] === kind) out.push(k);
    }
    return out;
  };
  const byStretch = (p: number, q: number) => cstretch[p] - cstretch[q] || ci[p] - ci[q] || cj[p] - cj[q];

  // Step 2: H-H filter
  const covDegree = new Int32Array(n);
  for (let k = 0; k < total; k++) {
    if (ckind[k] === BOND_KIND_COVALENT) {
      covDegree[ci[k]]++;
      covDegree[cj[k]]++;
    }
  }
  for (let k = 0; k < total; k++) {
    if (ckind[k] === BOND_KIND_COVALENT && z[ci[k]] === 1 && z[cj[k]] === 1 && (covDegree[ci[k]] !== 1 || covDegree[cj[k]] !== 1)) {
      alive[k] = 0;
    }
  }

  // Step 3: one partner per H
  const bridgingAtom = new Uint8Array(n);
  for (let h = 0; h < n; h++) {
    if (cls[h] !== CLS_H) continue;
    const cov = aliveOfKind(h, BOND_KIND_COVALENT).sort(byStretch);
    let kept = Math.min(1, cov.length);
    if (cov.length >= 2 && z[other(cov[0], h)] === 5 && z[other(cov[1], h)] === 5) {
      kept = 2;
      bridgingAtom[h] = 1;
      bridgingBond[cov[0]] = 1;
      bridgingBond[cov[1]] = 1;
    }
    for (let p = kept; p < cov.length; p++) alive[cov[p]] = 0;

    const metalH = aliveOfKind(h, KIND_METAL_H);
    if (kept > 0) {
      const h2Unit = kept === 1 && z[other(cov[0], h)] === 1;
      for (const k of metalH) {
        if (h2Unit) ckind[k] = BOND_KIND_COORDINATION;
        else alive[k] = 0;
      }
    } else {
      metalH.sort(byStretch);
      metalH.forEach((k, p) => {
        if (p < 2) ckind[k] = BOND_KIND_COORDINATION;
        else alive[k] = 0;
      });
      if (metalH.length >= 2) bridgingAtom[h] = 1;
    }
  }

  // Step 5: acute angle at covalent centers using exact MIC vectors!
  for (let a = 0; a < n; a++) {
    if (cls[a] !== CLS_COV) continue;
    const bonds = aliveOfKind(a, BOND_KIND_COVALENT);
    if (bonds.length < 2) continue;
    bonds.sort(byStretch);
    const keptBonds: number[] = [];
    for (const k of bonds) {
      if (!bridgingBond[k]) {
        const sgnK = ci[k] === a ? 1 : -1;
        const ux = cdx[k] * sgnK, uy = cdy[k] * sgnK, uz = cdz[k] * sgnK;
        const uu = ux * ux + uy * uy + uz * uz;
        let acute = false;
        for (const q of keptBonds) {
          const sgnQ = ci[q] === a ? 1 : -1;
          const vx = cdx[q] * sgnQ, vy = cdy[q] * sgnQ, vz = cdz[q] * sgnQ;
          const dot = ux * vx + uy * vy + uz * vz;
          if (dot > 0 && dot * dot > ACUTE_ANGLE_COS2 * uu * (vx * vx + vy * vy + vz * vz)) {
            acute = true;
            break;
          }
        }
        if (acute) {
          alive[k] = 0;
          continue;
        }
      }
      keptBonds.push(k);
    }
  }

  // Step 6: valence caps
  const valence = new Int32Array(n);
  const restricted = new Int32Array(n);
  const isRestricted = (a: number, partner: number) => {
    const rule = PARTNER_RULES[z[a]];
    return rule !== undefined && !rule.allowed.has(z[partner]);
  };
  const covAlive: number[] = [];
  for (let k = 0; k < total; k++) {
    if (!alive[k] || ckind[k] !== BOND_KIND_COVALENT) continue;
    covAlive.push(k);
    valence[ci[k]]++;
    valence[cj[k]]++;
    if (isRestricted(ci[k], cj[k])) restricted[ci[k]]++;
    if (isRestricted(cj[k], ci[k])) restricted[cj[k]]++;
  }
  const capOf = (a: number) => (z[a] === 1 ? (bridgingAtom[a] ? 2 : 1) : (VALENCE_CAPS[z[a]] ?? Infinity));
  const overFor = (a: number, partner: number) =>
    valence[a] > capOf(a) || (isRestricted(a, partner) && restricted[a] > PARTNER_RULES[z[a]].limit);

  covAlive.sort((p, q) => cstretch[q] - cstretch[p] || ci[p] - ci[q] || cj[p] - cj[q]);
  for (const k of covAlive) {
    if (bridgingBond[k]) continue;
    const a = ci[k], b = cj[k];
    if (!overFor(a, b) && !overFor(b, a)) continue;
    alive[k] = 0;
    valence[a]--;
    valence[b]--;
    if (isRestricted(a, b)) restricted[a]--;
    if (isRestricted(b, a)) restricted[b]--;
  }

  // Step 7: metal haptic trim & coordination cap
  if (hasMetal) {
    const local = new Int32Array(n).fill(-1);
    for (let metal = 0; metal < n; metal++) {
      if (cls[metal] !== CLS_METAL) continue;
      const bonds = aliveOfKind(metal, BOND_KIND_COORDINATION);
      if (bonds.length >= 2) {
        const partners = bonds.map((k) => other(k, metal));
        partners.forEach((p, idx) => { local[p] = idx; });
        const parent = partners.map((_, idx) => idx);
        const find = (x: number): number => {
          while (parent[x] !== x) x = parent[x];
          return x;
        };
        partners.forEach((p, idx) => {
          for (const k of aliveOfKind(p, BOND_KIND_COVALENT)) {
            const q = local[other(k, p)];
            if (q < 0) continue;
            const ra = find(idx), rb = find(q);
            if (ra !== rb) parent[Math.max(ra, rb)] = Math.min(ra, rb);
          }
        });
        const shortest = new Float64Array(partners.length).fill(Infinity);
        const size = new Int32Array(partners.length);
        bonds.forEach((k, idx) => {
          const root = find(idx);
          size[root]++;
          if (cd[k] < shortest[root]) shortest[root] = cd[k];
        });
        bonds.forEach((k, idx) => {
          const root = find(idx);
          if (size[root] >= 2 && cd[k] > HAPTIC_TRIM_RATIO * shortest[root]) alive[k] = 0;
        });
        partners.forEach((p) => { local[p] = -1; });
      }
      const rem = aliveOfKind(metal, BOND_KIND_COORDINATION);
      if (rem.length > METAL_COORDINATION_CAP) {
        rem.sort(byStretch);
        for (let p = METAL_COORDINATION_CAP; p < rem.length; p++) alive[rem[p]] = 0;
      }
    }
  }

  // Step 8: ion donor precedence & coordination cap
  if (hasIon) {
    const contactDist = new Float64Array(n).fill(NaN);
    for (let ion = 0; ion < n; ion++) {
      if (cls[ion] !== CLS_ION) continue;
      const contacts = aliveOfKind(ion, BOND_KIND_IONIC);
      if (contacts.length === 0) continue;
      for (const k of contacts) contactDist[other(k, ion)] = cd[k];
      for (const k of contacts) {
        const donor = other(k, ion);
        for (const b of aliveOfKind(donor, BOND_KIND_COVALENT)) {
          const dY = contactDist[other(b, donor)];
          if (dY < cd[k] - ION_DONOR_PRECEDENCE_A) {
            alive[k] = 0;
            break;
          }
        }
      }
      for (const k of contacts) contactDist[other(k, ion)] = NaN;
      const rem = contacts.filter((k) => alive[k]);
      const limit = ION_COORDINATION_CAPS[z[ion]] ?? 8;
      if (rem.length > limit) {
        const slack = (k: number) => cd[k] - rion[ion] - rdonor[other(k, ion)];
        rem.sort((p, q) => slack(p) - slack(q) || ci[p] - ci[q] || cj[p] - cj[q]);
        for (let p = limit; p < rem.length; p++) alive[rem[p]] = 0;
      }
    }
  }

  let count = 0;
  for (let k = 0; k < total; k++) if (alive[k]) count++;
  const pairs = new Int32Array(count * 2);
  const kinds = new Uint8Array(count);
  const micVectors = new Float32Array(count * 3);
  const crossed = new Uint8Array(count);
  const coordination = new Uint16Array(n);
  let w = 0;
  for (let k = 0; k < total; k++) {
    if (!alive[k]) continue;
    const ia = ci[k], ib = cj[k];
    pairs[2 * w] = ia;
    pairs[2 * w + 1] = ib;
    kinds[w] = ckind[k];
    micVectors[3 * w] = cdx[k];
    micVectors[3 * w + 1] = cdy[k];
    micVectors[3 * w + 2] = cdz[k];
    crossed[w] = ccr[k];
    coordination[ia]++;
    coordination[ib]++;
    w++;
  }
  return { count, pairs, kinds, micVectors, crossed, coordination };
}

// ─── Periodic Supercell Expansion ('1x1x1', 'ghost_shell', '2x2x2') ──────

export interface GhostShellAtom {
  baseIndex: number;
  atomicNumber: number;
  x: number;
  y: number;
  z: number;
}

export interface Supercell2x2x2Data {
  nAtoms: number;
  positions: Float32Array;
  atomicNumbers: Uint8Array;
  baseIndices: Int32Array;
  superCell: Float32Array;
}

/** Collect periodic image atoms within `marginA` (default 3.2 Å) of cell faces for `ghost_shell` rendering. */
export function buildPeriodicGhostShell(
  positions: ArrayLike<number>,
  atomicNumbers: ArrayLike<number>,
  natoms: number,
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
  marginA = 3.2,
): GhostShellAtom[] {
  const tc = parseTriclinicCell(cell, pbcMask);
  if (!tc || !tc.hasPbc || !tc.inv || natoms <= 0) return [];
  const origin = inferCellOrigin(tc, positions, natoms);
  const inv = tc.inv;
  const h = tc.h;
  const pw = tc.perpWidths;
  const out: GhostShellAtom[] = [];
  const r0 = tc.pbc[0] ? 1 : 0;
  const r1 = tc.pbc[1] ? 1 : 0;
  const r2 = tc.pbc[2] ? 1 : 0;
  const cap = Math.min(24000, natoms * 6);

  for (let i = 0; i < natoms; i++) {
    const px = positions[3 * i], py = positions[3 * i + 1], pz = positions[3 * i + 2];
    if (!Number.isFinite(px + py + pz)) continue;
    const rx = px - origin[0], ry = py - origin[1], rz = pz - origin[2];
    const s0 = wrapMod(rx * inv[0] + ry * inv[3] + rz * inv[6], 1.0);
    const s1 = wrapMod(rx * inv[1] + ry * inv[4] + rz * inv[7], 1.0);
    const s2 = wrapMod(rx * inv[2] + ry * inv[5] + rz * inv[8], 1.0);
    const wx = origin[0] + s0 * h[0] + s1 * h[3] + s2 * h[6];
    const wy = origin[1] + s0 * h[1] + s1 * h[4] + s2 * h[7];
    const wz = origin[2] + s0 * h[2] + s1 * h[5] + s2 * h[8];

    for (let ia = -r0; ia <= r0; ia++) {
      const u0 = s0 + ia;
      const o0 = u0 < 0 ? -u0 * pw[0] : (u0 > 1 ? (u0 - 1) * pw[0] : 0);
      if (o0 > marginA) continue;
      for (let ib = -r1; ib <= r1; ib++) {
        const u1 = s1 + ib;
        const o1 = u1 < 0 ? -u1 * pw[1] : (u1 > 1 ? (u1 - 1) * pw[1] : 0);
        if (o1 > marginA) continue;
        for (let ic = -r2; ic <= r2; ic++) {
          if (ia === 0 && ib === 0 && ic === 0) continue;
          const u2 = s2 + ic;
          const o2 = u2 < 0 ? -u2 * pw[2] : (u2 > 1 ? (u2 - 1) * pw[2] : 0);
          if (o2 > marginA) continue;
          const distFace = Math.hypot(o0, o1, o2);
          if (distFace <= marginA && distFace > 1e-4) {
            out.push({
              baseIndex: i,
              atomicNumber: atomicNumbers[i],
              x: wx + ia * h[0] + ib * h[3] + ic * h[6],
              y: wy + ia * h[1] + ib * h[4] + ic * h[7],
              z: wz + ia * h[2] + ib * h[5] + ic * h[8],
            });
            if (out.length >= cap) return out;
          }
        }
      }
    }
  }
  return out;
}

/** Replicate primary periodic cell to a `2×2×2` Bravais supercell along enabled periodic axes. */
export function expandSupercell2x2x2(
  positions: ArrayLike<number>,
  atomicNumbers: ArrayLike<number>,
  natoms: number,
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
): Supercell2x2x2Data | null {
  const tc = parseTriclinicCell(cell, pbcMask);
  if (!tc || !tc.hasPbc || natoms <= 0 || natoms > 25000) return null;
  const h = tc.h;
  const m0 = tc.pbc[0] ? 2 : 1;
  const m1 = tc.pbc[1] ? 2 : 1;
  const m2 = tc.pbc[2] ? 2 : 1;
  const mult = m0 * m1 * m2;
  const total = natoms * mult;
  const outPos = new Float32Array(total * 3);
  const outZ = new Uint8Array(total);
  const baseIndices = new Int32Array(total);
  let w = 0;

  for (let ia = 0; ia < m0; ia++) {
    for (let ib = 0; ib < m1; ib++) {
      for (let ic = 0; ic < m2; ic++) {
        const sx = ia * h[0] + ib * h[3] + ic * h[6];
        const sy = ia * h[1] + ib * h[4] + ic * h[7];
        const sz = ia * h[2] + ib * h[5] + ic * h[8];
        for (let i = 0; i < natoms; i++) {
          outPos[3 * w] = positions[3 * i] + sx;
          outPos[3 * w + 1] = positions[3 * i + 1] + sy;
          outPos[3 * w + 2] = positions[3 * i + 2] + sz;
          outZ[w] = atomicNumbers[i];
          baseIndices[w] = i;
          w++;
        }
      }
    }
  }

  const superCell = new Float32Array([
    h[0] * m0, h[1] * m0, h[2] * m0,
    h[3] * m1, h[4] * m1, h[5] * m1,
    h[6] * m2, h[7] * m2, h[8] * m2,
  ]);

  return { nAtoms: total, positions: outPos, atomicNumbers: outZ, baseIndices, superCell };
}

export function expandPeriodicSupercell(
  positions: ArrayLike<number>,
  atomicNumbers: ArrayLike<number>,
  natoms: number,
  mode: SupercellMode,
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
): { ghosts: GhostShellAtom[]; rep2x2x2: Supercell2x2x2Data | null } {
  if (mode === 'ghost_shell') {
    return {
      ghosts: buildPeriodicGhostShell(positions, atomicNumbers, natoms, cell, pbcMask, 3.2),
      rep2x2x2: null,
    };
  }
  if (mode === '2x2x2') {
    return {
      ghosts: [],
      rep2x2x2: expandSupercell2x2x2(positions, atomicNumbers, natoms, cell, pbcMask),
    };
  }
  return { ghosts: [], rep2x2x2: null };
}

// ─── 8-Neighbor Contact Occlusion Bake (Periodic MIC Aware) ──────────────

export interface ContactTextureData {
  width: number;
  height: number;
  range: number;
  rgba: Uint8Array;
}

function snorm8(v: number): number {
  const q = Math.round(v * 127);
  return q > 127 ? 127 : q < -127 ? -127 : q;
}

export function buildContactOcclusionTexture(
  positions: Float32Array,
  atomicNumbers: ArrayLike<number>,
  natoms: number,
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
): ContactTextureData {
  let maxDispR = 0.5;
  for (let i = 0; i < natoms; i++) {
    const r = getElementSpec(atomicNumbers[i]).displayRadius;
    if (r > maxDispR) maxDispR = r;
  }
  const range = Math.min(8.0, Math.max(2.8, 4.0 * maxDispR));
  const rows = Math.max(1, Math.ceil((natoms * CONTACT_OCCLUSION_NEIGHBORS) / CONTACT_TEXTURE_WIDTH));
  const rgba = new Uint8Array(CONTACT_TEXTURE_WIDTH * rows * 4);
  for (let t = 0; t < rgba.length; t += 4) {
    rgba[t] = 128; rgba[t + 1] = 128; rgba[t + 2] = 128; rgba[t + 3] = 0;
  }
  if (natoms < 2 || natoms > 50000) {
    return { width: CONTACT_TEXTURE_WIDTH, height: rows, range, rgba };
  }

  const near = neighborPairs(positions, natoms, range, cell, pbcMask);
  const K = CONTACT_OCCLUSION_NEIGHBORS;
  const invRange = 1 / range;
  const counts = new Uint8Array(natoms);
  const bestD2 = new Float64Array(natoms * K).fill(Infinity);
  const bestJ = new Int32Array(natoms * K).fill(-1);
  const bestVec = new Float32Array(natoms * K * 3);

  const insertNeighbor = (a: number, b: number, d2: number, dx: number, dy: number, dz: number) => {
    if (d2 < 1e-12) return;
    const base = a * K;
    const found = counts[a];
    if (found === K && (d2 > bestD2[base + K - 1] || (d2 === bestD2[base + K - 1] && b > bestJ[base + K - 1]))) {
      return;
    }
    let slot = found < K ? found : K - 1;
    while (slot > 0 && (bestD2[base + slot - 1] > d2 || (bestD2[base + slot - 1] === d2 && bestJ[base + slot - 1] > b))) {
      bestD2[base + slot] = bestD2[base + slot - 1];
      bestJ[base + slot] = bestJ[base + slot - 1];
      const dst3 = (base + slot) * 3, src3 = (base + slot - 1) * 3;
      bestVec[dst3] = bestVec[src3];
      bestVec[dst3 + 1] = bestVec[src3 + 1];
      bestVec[dst3 + 2] = bestVec[src3 + 2];
      slot--;
    }
    bestD2[base + slot] = d2;
    bestJ[base + slot] = b;
    const v3 = (base + slot) * 3;
    bestVec[v3] = dx; bestVec[v3 + 1] = dy; bestVec[v3 + 2] = dz;
    if (found < K) counts[a] = found + 1;
  };

  for (let p = 0; p < near.count; p++) {
    const ia = near.i[p], ib = near.j[p], d2 = near.d2[p];
    const dx = near.dx[p], dy = near.dy[p], dz = near.dz[p];
    insertNeighbor(ia, ib, d2, dx, dy, dz);
    insertNeighbor(ib, ia, d2, -dx, -dy, -dz);
  }

  for (let i = 0; i < natoms; i++) {
    const found = counts[i];
    const base = i * K;
    for (let k = 0; k < found; k++) {
      const j = bestJ[base + k];
      const v3 = (base + k) * 3;
      const b = (base + k) * 4;
      rgba[b] = snorm8(bestVec[v3] * invRange) + 128;
      rgba[b + 1] = snorm8(bestVec[v3 + 1] * invRange) + 128;
      rgba[b + 2] = snorm8(bestVec[v3 + 2] * invRange) + 128;
      rgba[b + 3] = Math.max(0, Math.min(255, atomicNumbers[j] | 0));
    }
  }

  return { width: CONTACT_TEXTURE_WIDTH, height: rows, range, rgba };
}

// ─── Vector Field p95 Percentile & Periodic MIC Min-Pair Distance ────────

export function magnitudePercentile(mag: Float32Array, percentile = 0.95): number {
  const n = mag.length;
  if (n === 0) return 0;
  let max = 0;
  for (let i = 0; i < n; i++) if (mag[i] > max) max = mag[i];
  if (max <= 0) return 0;
  const BINS = 512;
  const hist = new Uint32Array(BINS);
  const scale = (BINS - 1) / max;
  for (let i = 0; i < n; i++) hist[(mag[i] * scale) | 0]++;
  const target = percentile * n;
  let acc = 0;
  for (let b = 0; b < BINS; b++) {
    acc += hist[b];
    if (acc >= target) return (b + 1) / scale;
  }
  return max;
}

export interface MinPairResult {
  i: number;
  j: number;
  distA: number;
  micVec: [number, number, number];
  crossed: boolean;
}

export function findMinPairDistance(
  positions: Float32Array,
  natoms: number,
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
): MinPairResult | null {
  if (natoms < 2) return null;
  const near = neighborPairs(positions, natoms, 4.2, cell, pbcMask);
  let bestD2 = Infinity;
  let bestK = -1;
  for (let k = 0; k < near.count; k++) {
    // Distinct atom indices can occupy the very same periodic position.
    if (near.d2[k] < bestD2 || (near.d2[k] === bestD2 && bestK >= 0 &&
        (near.i[k] < near.i[bestK] || (near.i[k] === near.i[bestK] && near.j[k] < near.j[bestK])))) {
      bestD2 = near.d2[k];
      bestK = k;
    }
  }
  if (bestK >= 0) {
    return {
      i: near.i[bestK],
      j: near.j[bestK],
      distA: Math.sqrt(bestD2),
      micVec: [near.dx[bestK], near.dy[bestK], near.dz[bestK]],
      crossed: near.crossed[bestK] !== 0,
    };
  }
  if (natoms <= 256) {
    const tc = parseTriclinicCell(cell, pbcMask);
    const buf = new Float64Array(7);
    let bi = -1, bj = -1, bx = 0, by = 0, bz = 0, bcr = false;
    for (let a = 0; a < natoms; a++) {
      for (let b = a + 1; b < natoms; b++) {
        const d2 = micDeltaInto(
          tc,
          positions[3 * a], positions[3 * a + 1], positions[3 * a + 2],
          positions[3 * b], positions[3 * b + 1], positions[3 * b + 2],
          buf,
        );
        if (d2 < bestD2) {
          bestD2 = d2;
          bi = a; bj = b;
          bx = buf[0]; by = buf[1]; bz = buf[2];
          bcr = buf[4] !== 0 || buf[5] !== 0 || buf[6] !== 0;
        }
      }
    }
    if (bi >= 0) {
      return { i: bi, j: bj, distA: Math.sqrt(bestD2), micVec: [bx, by, bz], crossed: bcr };
    }
  }
  return null;
}

// ─── PS4^(3-) & SiO4^(4-) Coordination Tetrahedra (MIC-Unwrapped) ────────

export interface CoordinationTetrahedron {
  kind: 'PS4' | 'SiO4';
  center: number;
  ligands: [number, number, number, number];
  vertices: [
    [number, number, number],
    [number, number, number],
    [number, number, number],
    [number, number, number],
  ];
}

export function detectCoordinationTetrahedra(
  positions: Float32Array,
  atomicNumbers: ArrayLike<number>,
  natoms: number,
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
): CoordinationTetrahedron[] {
  const tc = parseTriclinicCell(cell, pbcMask);
  const pIndices: number[] = [];
  const sIndices: number[] = [];
  const siIndices: number[] = [];
  const oIndices: number[] = [];

  for (let i = 0; i < natoms; i++) {
    const z = atomicNumbers[i];
    if (z === 15) pIndices.push(i);
    else if (z === 16) sIndices.push(i);
    else if (z === 14) siIndices.push(i);
    else if (z === 8) oIndices.push(i);
  }

  const out: CoordinationTetrahedron[] = [];
  const buf = new Float64Array(7);

  const scanGroup = (centers: number[], ligands: number[], maxR: number, kind: 'PS4' | 'SiO4') => {
    if (centers.length === 0 || ligands.length < 4) return;
    const maxR2 = maxR * maxR;
    for (const c of centers) {
      const cx = positions[3 * c], cy = positions[3 * c + 1], cz = positions[3 * c + 2];
      const cands: { l: number; d2: number; vx: number; vy: number; vz: number }[] = [];
      for (const l of ligands) {
        const d2 = micDeltaInto(
          tc,
          cx, cy, cz,
          positions[3 * l], positions[3 * l + 1], positions[3 * l + 2],
          buf,
        );
        if (d2 > 0.25 && d2 <= maxR2) {
          cands.push({ l, d2, vx: cx + buf[0], vy: cy + buf[1], vz: cz + buf[2] });
        }
      }
      if (cands.length >= 4) {
        cands.sort((a, b) => a.d2 - b.d2);
        out.push({
          kind,
          center: c,
          ligands: [cands[0].l, cands[1].l, cands[2].l, cands[3].l],
          vertices: [
            [cands[0].vx, cands[0].vy, cands[0].vz],
            [cands[1].vx, cands[1].vy, cands[1].vz],
            [cands[2].vx, cands[2].vy, cands[2].vz],
            [cands[3].vx, cands[3].vy, cands[3].vz],
          ],
        });
      }
    }
  };

  scanGroup(pIndices, sIndices, 2.68, 'PS4');
  scanGroup(siIndices, oIndices, 2.12, 'SiO4');
  return out;
}

export function detectPs4Tetrahedra(
  positions: Float32Array,
  atomicNumbers: ArrayLike<number>,
  natoms: number,
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
): number[][] {
  return detectCoordinationTetrahedra(positions, atomicNumbers, natoms, cell, pbcMask)
    .filter((t) => t.kind === 'PS4')
    .map((t) => [...t.ligands]);
}

// ─── Wigner–Seitz Vacancy / Interstitial Isolation (27-Image MIC) ────────

export const DEFECT_ROLE_BULK = 0;
export const DEFECT_ROLE_DISPLACED_SHELL = 1;
export const DEFECT_ROLE_INTERSTITIAL = 2;
export const DEFECT_ROLE_VACANCY = 3;

export interface VacancySite {
  siteIndex: number;
  position: [number, number, number];
  atomicNumber: number;
}

export interface WignerSeitzAnalysis {
  roles: Uint8Array;         // 0=Bulk, 1=DisplacedShell, 2=Interstitial (length = nCur)
  nearestSite: Int32Array;   // length = nCur
  siteDistA: Float32Array;   // length = nCur
  occupancy: Uint16Array;    // length = nRef
  vacancies: VacancySite[];  // sites with occupancy === 0
  interstitialIndices: number[];
  rNnA: number;
}

export function analyzeWignerSeitz(
  refPos: ArrayLike<number>,
  refZ: ArrayLike<number>,
  nRef: number,
  refCell: ArrayLike<number> | null | undefined,
  curPos: ArrayLike<number>,
  nCur: number,
  curCell: ArrayLike<number> | null | undefined,
  pbcMask?: [boolean, boolean, boolean] | null,
): WignerSeitzAnalysis {
  const roles = new Uint8Array(nCur);
  const nearestSite = new Int32Array(nCur).fill(-1);
  const siteDistA = new Float32Array(nCur);
  const occupancy = new Uint16Array(Math.max(0, nRef));
  if (nRef <= 0 || nCur <= 0) {
    return { roles, nearestSite, siteDistA, occupancy, vacancies: [], interstitialIndices: [], rNnA: 2.5 };
  }

  const tcRef = parseTriclinicCell(refCell, pbcMask);
  const tcCur = parseTriclinicCell(curCell ?? refCell, pbcMask);

  // Map reference sites into current cell frame if cell deformed homogeneously
  const mappedRef = new Float32Array(nRef * 3);
  if (tcRef && tcRef.inv && tcCur && tcCur.inv) {
    const invR = tcRef.inv;
    const hC = tcCur.h;
    for (let s = 0; s < nRef; s++) {
      const rx = refPos[3 * s], ry = refPos[3 * s + 1], rz = refPos[3 * s + 2];
      const f0 = rx * invR[0] + ry * invR[3] + rz * invR[6];
      const f1 = rx * invR[1] + ry * invR[4] + rz * invR[7];
      const f2 = rx * invR[2] + ry * invR[5] + rz * invR[8];
      mappedRef[3 * s] = f0 * hC[0] + f1 * hC[3] + f2 * hC[6];
      mappedRef[3 * s + 1] = f0 * hC[1] + f1 * hC[4] + f2 * hC[7];
      mappedRef[3 * s + 2] = f0 * hC[2] + f1 * hC[5] + f2 * hC[8];
    }
  } else {
    for (let s = 0; s < nRef * 3; s++) mappedRef[s] = refPos[s];
  }

  // Estimate nearest-neighbor spacing r_nn from up to 64 reference sites
  const buf = new Float64Array(7);
  const sampleStep = Math.max(1, Math.floor(nRef / 64));
  const nnDists: number[] = [];
  for (let s = 0; s < nRef; s += sampleStep) {
    let best2 = Infinity;
    const sx = mappedRef[3 * s], sy = mappedRef[3 * s + 1], sz = mappedRef[3 * s + 2];
    const lim = Math.min(nRef, 256);
    for (let t = 0; t < lim; t++) {
      if (t === s) continue;
      const d2 = micDeltaInto(tcCur, sx, sy, sz, mappedRef[3 * t], mappedRef[3 * t + 1], mappedRef[3 * t + 2], buf);
      if (d2 > 1e-8 && d2 < best2) best2 = d2;
    }
    if (best2 < Infinity) nnDists.push(Math.sqrt(best2));
  }
  nnDists.sort((a, b) => a - b);
  const rNnA = nnDists.length > 0 ? nnDists[Math.floor(nnDists.length * 0.5)] : 2.5;
  const dispCutoff = 0.35 * rNnA;

  // Build spatial hash over mappedRef for O(N) site assignment when nRef > 128
  if (
    nRef <= 128 ||
    !tcCur ||
    !tcCur.inv ||
    Math.min(tcCur.perpWidths[0], tcCur.perpWidths[1], tcCur.perpWidths[2]) <= 1e-6
  ) {
    for (let i = 0; i < nCur; i++) {
      const cx = curPos[3 * i], cy = curPos[3 * i + 1], cz = curPos[3 * i + 2];
      let bestS = 0;
      let best2 = Infinity;
      for (let s = 0; s < nRef; s++) {
        const d2 = micDeltaInto(tcCur, mappedRef[3 * s], mappedRef[3 * s + 1], mappedRef[3 * s + 2], cx, cy, cz, buf);
        if (d2 < best2) {
          best2 = d2;
          bestS = s;
        }
      }
      nearestSite[i] = bestS;
      siteDistA[i] = Math.sqrt(best2);
      occupancy[bestS]++;
    }
  } else {
    const inv = tcCur.inv;
    const binA = Math.max(1.8, rNnA * 1.15);
    const nb: [number, number, number] = [
      tcCur.pbc[0] ? Math.max(1, Math.floor(tcCur.perpWidths[0] / binA)) : 1,
      tcCur.pbc[1] ? Math.max(1, Math.floor(tcCur.perpWidths[1] / binA)) : 1,
      tcCur.pbc[2] ? Math.max(1, Math.floor(tcCur.perpWidths[2] / binA)) : 1,
    ];
    const head = new Map<string, number>();
    const next = new Int32Array(nRef).fill(-1);
    const binKey = (x: number, y: number, z: number): [number, number, number] => {
      const f = [
        x * inv[0] + y * inv[3] + z * inv[6],
        x * inv[1] + y * inv[4] + z * inv[7],
        x * inv[2] + y * inv[5] + z * inv[8],
      ];
      return [0, 1, 2].map((ax) =>
        tcCur.pbc[ax]
          ? Math.min(nb[ax] - 1, Math.max(0, Math.floor(wrapMod(f[ax], 1.0) * nb[ax])))
          : Math.floor((f[ax] * tcCur.perpWidths[ax]) / binA),
      ) as [number, number, number];
    };
    for (let s = 0; s < nRef; s++) {
      const k = binKey(mappedRef[3 * s], mappedRef[3 * s + 1], mappedRef[3 * s + 2]);
      const ks = `${k[0]},${k[1]},${k[2]}`;
      next[s] = head.get(ks) ?? -1;
      head.set(ks, s);
    }

    for (let i = 0; i < nCur; i++) {
      const cx = curPos[3 * i], cy = curPos[3 * i + 1], cz = curPos[3 * i + 2];
      const k = binKey(cx, cy, cz);
      let bestS = -1;
      let best2 = Infinity;
      for (let d0 = -1; d0 <= 1; d0++) {
        const k0 = tcCur.pbc[0] ? wrapMod(k[0] + d0, nb[0]) : k[0] + d0;
        for (let d1 = -1; d1 <= 1; d1++) {
          const k1 = tcCur.pbc[1] ? wrapMod(k[1] + d1, nb[1]) : k[1] + d1;
          for (let d2 = -1; d2 <= 1; d2++) {
            const k2 = tcCur.pbc[2] ? wrapMod(k[2] + d2, nb[2]) : k[2] + d2;
            for (let s = head.get(`${k0},${k1},${k2}`) ?? -1; s >= 0; s = next[s]) {
              const dist2 = micDeltaInto(tcCur, mappedRef[3 * s], mappedRef[3 * s + 1], mappedRef[3 * s + 2], cx, cy, cz, buf);
              if (dist2 < best2) {
                best2 = dist2;
                bestS = s;
              }
            }
          }
        }
      }
      if (bestS < 0) {
        bestS = 0;
        for (let s = 0; s < nRef; s++) {
          const dist2 = micDeltaInto(tcCur, mappedRef[3 * s], mappedRef[3 * s + 1], mappedRef[3 * s + 2], cx, cy, cz, buf);
          if (dist2 < best2) { best2 = dist2; bestS = s; }
        }
      }
      nearestSite[i] = bestS;
      siteDistA[i] = Math.sqrt(best2);
      occupancy[bestS]++;
    }
  }

  const interstitialIndices: number[] = [];
  for (let i = 0; i < nCur; i++) {
    const s = nearestSite[i];
    if (s >= 0 && occupancy[s] >= 2) {
      roles[i] = DEFECT_ROLE_INTERSTITIAL;
      interstitialIndices.push(i);
    } else if (siteDistA[i] > dispCutoff) {
      roles[i] = DEFECT_ROLE_DISPLACED_SHELL;
    } else {
      roles[i] = DEFECT_ROLE_BULK;
    }
  }

  const vacancies: VacancySite[] = [];
  for (let s = 0; s < nRef; s++) {
    if (occupancy[s] === 0) {
      vacancies.push({
        siteIndex: s,
        position: [mappedRef[3 * s], mappedRef[3 * s + 1], mappedRef[3 * s + 2]],
        atomicNumber: refZ[s] || 14,
      });
    }
  }

  return { roles, nearestSite, siteDistA, occupancy, vacancies, interstitialIndices, rNnA };
}

// ─── Adaptive CNA + Tetrahedral Local Crystal Phase Classifier ───────────
// 0 = FCC, 1 = HCP, 2 = BCC, 3 = ICO, 4 = Diamond, 5 = Disordered

export const PHASE_FCC = 0;
export const PHASE_HCP = 1;
export const PHASE_BCC = 2;
export const PHASE_ICO = 3;
export const PHASE_DIAMOND = 4;
export const PHASE_DISORDERED = 5;

export function classifyCrystalPhase(
  positions: ArrayLike<number>,
  natoms: number,
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
): Uint8Array {
  const phases = new Uint8Array(natoms).fill(PHASE_DISORDERED);
  if (natoms < 1) return phases;

  const tc = parseTriclinicCell(cell, pbcMask);
  const MAX_K = 16;

  // Per-atom top-16 sorted neighbor displacement vectors (dx, dy, dz, d)
  const nbCounts = new Uint8Array(natoms);
  const nbDist = new Float32Array(natoms * MAX_K).fill(Infinity);
  const nbVec = new Float32Array(natoms * MAX_K * 3);

  const pushNb = (a: number, dx: number, dy: number, dz: number, d: number) => {
    if (d < 0.4 || d > 5.6) return;
    const base = a * MAX_K;
    const c = nbCounts[a];
    if (c === MAX_K && d >= nbDist[base + MAX_K - 1]) return;
    let slot = c < MAX_K ? c : MAX_K - 1;
    while (slot > 0 && nbDist[base + slot - 1] > d) {
      nbDist[base + slot] = nbDist[base + slot - 1];
      const dst = (base + slot) * 3, src = (base + slot - 1) * 3;
      nbVec[dst] = nbVec[src]; nbVec[dst + 1] = nbVec[src + 1]; nbVec[dst + 2] = nbVec[src + 2];
      slot--;
    }
    nbDist[base + slot] = d;
    const v3 = (base + slot) * 3;
    nbVec[v3] = dx; nbVec[v3 + 1] = dy; nbVec[v3 + 2] = dz;
    if (c < MAX_K) nbCounts[a] = c + 1;
  };

  let minPeriodicWidth = Infinity;
  if (tc && tc.hasPbc) {
    for (let ax = 0; ax < 3; ax++) {
      if (tc.pbc[ax] && tc.perpWidths[ax] < minPeriodicWidth) minPeriodicWidth = tc.perpWidths[ax];
    }
  }

  if (tc && tc.hasPbc && minPeriodicWidth < 7.6 && natoms <= 256) {
    // Small periodic cell: wrap base pair into [-0.5, 0.5]^3 on active PBC axes, then enumerate lattice image shifts
    const h = tc.h;
    const inv = tc.inv;
    const r0 = tc.pbc[0] ? Math.min(6, Math.max(1, Math.floor(5.6 / Math.max(0.5, tc.perpWidths[0]) + 0.5001))) : 0;
    const r1 = tc.pbc[1] ? Math.min(6, Math.max(1, Math.floor(5.6 / Math.max(0.5, tc.perpWidths[1]) + 0.5001))) : 0;
    const r2 = tc.pbc[2] ? Math.min(6, Math.max(1, Math.floor(5.6 / Math.max(0.5, tc.perpWidths[2]) + 0.5001))) : 0;
    for (let a = 0; a < natoms; a++) {
      const ax = positions[3 * a], ay = positions[3 * a + 1], az = positions[3 * a + 2];
      for (let b = 0; b < natoms; b++) {
        const rx = positions[3 * b] - ax;
        const ry = positions[3 * b + 1] - ay;
        const rz = positions[3 * b + 2] - az;
        let bx0 = rx, by0 = ry, bz0 = rz;
        if (inv && a !== b) {
          const s0 = rx * inv[0] + ry * inv[3] + rz * inv[6];
          const s1 = rx * inv[1] + ry * inv[4] + rz * inv[7];
          const s2 = rx * inv[2] + ry * inv[5] + rz * inv[8];
          const m0 = tc.pbc[0] ? (-Math.round(s0) || 0) : 0;
          const m1 = tc.pbc[1] ? (-Math.round(s1) || 0) : 0;
          const m2 = tc.pbc[2] ? (-Math.round(s2) || 0) : 0;
          bx0 = rx + m0 * h[0] + m1 * h[3] + m2 * h[6];
          by0 = ry + m0 * h[1] + m1 * h[4] + m2 * h[7];
          bz0 = rz + m0 * h[2] + m1 * h[5] + m2 * h[8];
        }
        for (let ia = -r0; ia <= r0; ia++) {
          for (let ib = -r1; ib <= r1; ib++) {
            for (let ic = -r2; ic <= r2; ic++) {
              if (a === b && ia === 0 && ib === 0 && ic === 0) continue;
              const dx = bx0 + ia * h[0] + ib * h[3] + ic * h[6];
              const dy = by0 + ia * h[1] + ib * h[4] + ic * h[7];
              const dz = bz0 + ia * h[2] + ib * h[5] + ic * h[8];
              const d2 = dx * dx + dy * dy + dz * dz;
              if (d2 <= 5.6 * 5.6) pushNb(a, dx, dy, dz, Math.sqrt(d2));
            }
          }
        }
      }
    }
  } else {
    const near = neighborPairs(positions, natoms, 5.4, cell, pbcMask);
    for (let k = 0; k < near.count; k++) {
      const ia = near.i[k], ib = near.j[k], d = Math.sqrt(near.d2[k]);
      const dx = near.dx[k], dy = near.dy[k], dz = near.dz[k];
      pushNb(ia, dx, dy, dz, d);
      pushNb(ib, -dx, -dy, -dz, d);
    }
  }

  const cnIdx = new Int32Array(16);
  const cnDeg = new Uint8Array(16);

  for (let a = 0; a < natoms; a++) {
    const cnt = nbCounts[a];
    if (cnt < 4) continue;
    const base = a * MAX_K;
    const d1 = nbDist[base];

    // 1. Check 4-coordinated Diamond / Tetrahedral shell (gap after 4th neighbor + cos(theta) ~ -1/3)
    const d4 = nbDist[base + 3];
    const d5 = cnt >= 5 ? nbDist[base + 4] : Infinity;
    if (d4 < d1 * 1.24 && d5 > d4 * 1.28) {
      let errSum = 0;
      let tetGood = 0;
      for (let p = 0; p < 4; p++) {
        const vp = (base + p) * 3;
        const lp = nbDist[base + p];
        for (let q = p + 1; q < 4; q++) {
          const vq = (base + q) * 3;
          const cos = (nbVec[vp] * nbVec[vq] + nbVec[vp + 1] * nbVec[vq + 1] + nbVec[vp + 2] * nbVec[vq + 2]) / (lp * nbDist[base + q]);
          const diff = Math.abs(cos + 1 / 3);
          errSum += diff;
          if (cos >= -0.64 && cos <= -0.04) tetGood++;
        }
      }
      if (tetGood >= 5 && errSum / 6 < 0.20) {
        phases[a] = PHASE_DIAMOND;
        continue;
      }
    }

    if (cnt < 10) continue;

    // 2. Check 14-neighbor BCC shell (8 at r1 + 6 at ~1.155*r1, CNA: 8x(6,6) + 6x(4,4))
    if (cnt >= 14) {
      let r1Mean = 0;
      for (let k = 0; k < 8; k++) r1Mean += nbDist[base + k];
      r1Mean /= 8;
      const d14 = nbDist[base + 13];
      const d15 = cnt >= 15 ? nbDist[base + 14] : Infinity;
      if (d14 < r1Mean * 1.32 && d15 > r1Mean * 1.40) {
        let r2Mean = 0;
        for (let k = 8; k < 14; k++) r2Mean += nbDist[base + k];
        r2Mean /= 6;
        const rcBcc = 1.207 * 0.5 * ((2 / Math.sqrt(3)) * r1Mean + r2Mean);
        const rcBcc2 = rcBcc * rcBcc;
        let n66 = 0, n44 = 0;
        for (let p = 0; p < 14; p++) {
          const vp = (base + p) * 3;
          let nCn = 0;
          for (let q = 0; q < 14; q++) {
            if (q === p) continue;
            const vq = (base + q) * 3;
            const ex = nbVec[vq] - nbVec[vp], ey = nbVec[vq + 1] - nbVec[vp + 1], ez = nbVec[vq + 2] - nbVec[vp + 2];
            if (ex * ex + ey * ey + ez * ez <= rcBcc2) cnIdx[nCn++] = q;
          }
          if (nCn === 6 || nCn === 4) {
            let bonds = 0;
            for (let u = 0; u < nCn; u++) {
              const vu = (base + cnIdx[u]) * 3;
              for (let v = u + 1; v < nCn; v++) {
                const vv = (base + cnIdx[v]) * 3;
                const ex = nbVec[vv] - nbVec[vu], ey = nbVec[vv + 1] - nbVec[vu + 1], ez = nbVec[vv + 2] - nbVec[vu + 2];
                if (ex * ex + ey * ey + ez * ez <= rcBcc2) bonds++;
              }
            }
            if (nCn === 6 && bonds === 6) n66++;
            else if (nCn === 4 && bonds === 4) n44++;
          }
        }
        if (n66 >= 5 && n44 >= 4) {
          phases[a] = PHASE_BCC;
          continue;
        }
      }
    }

    // 3. Check 12-neighbor close-packed shell (FCC = 12x 421, HCP = 6x 421 + 6x 422, ICO = 12x 555)
    let r0Sq = 0;
    for (let k = 0; k < 6; k++) r0Sq += nbDist[base + k] * nbDist[base + k];
    const r0 = Math.sqrt(r0Sq / 6);
    const rc = 1.215 * r0;
    const rc2 = rc * rc;
    let mShell = 0;
    while (mShell < cnt && mShell < 13 && nbDist[base + mShell] <= rc) mShell++;
    if (mShell >= 11 && mShell <= 13) {
      const m = Math.min(12, mShell);
      let n421 = 0, n422 = 0, n555 = 0;
      for (let p = 0; p < m; p++) {
        const vp = (base + p) * 3;
        let nCn = 0;
        for (let q = 0; q < m; q++) {
          if (q === p) continue;
          const vq = (base + q) * 3;
          const ex = nbVec[vq] - nbVec[vp], ey = nbVec[vq + 1] - nbVec[vp + 1], ez = nbVec[vq + 2] - nbVec[vp + 2];
          if (ex * ex + ey * ey + ez * ez <= rc2) cnIdx[nCn++] = q;
        }
        if (nCn === 4 || nCn === 5) {
          for (let u = 0; u < nCn; u++) cnDeg[u] = 0;
          let bonds = 0;
          for (let u = 0; u < nCn; u++) {
            const vu = (base + cnIdx[u]) * 3;
            for (let v = u + 1; v < nCn; v++) {
              const vv = (base + cnIdx[v]) * 3;
              const ex = nbVec[vv] - nbVec[vu], ey = nbVec[vv + 1] - nbVec[vu + 1], ez = nbVec[vv + 2] - nbVec[vu + 2];
              if (ex * ex + ey * ey + ez * ez <= rc2) {
                bonds++;
                cnDeg[u]++;
                cnDeg[v]++;
              }
            }
          }
          if (nCn === 5 && bonds === 5) n555++;
          else if (nCn === 4 && bonds === 2) {
            let maxDeg = 0;
            for (let u = 0; u < 4; u++) if (cnDeg[u] > maxDeg) maxDeg = cnDeg[u];
            if (maxDeg <= 1) n421++;
            else n422++;
          }
        }
      }

      if (n555 >= 8) {
        phases[a] = PHASE_ICO;
      } else if (n421 + n422 >= 9) {
        phases[a] = n422 >= 3 ? PHASE_HCP : PHASE_FCC;
      }
    }
  }

  return phases;
}

// ─── 2/3/4-Atom Triclinic MIC Metrology & Radial Distribution Function ───

export interface PairMetrology {
  i: number;
  j: number;
  distanceA: number;
  micDelta: [number, number, number];
  crossed: boolean;
}

export interface AngleMetrology {
  a: number;
  vertexB: number;
  c: number;
  angleDeg: number;
  armBaA: number;
  armBcA: number;
  vecBa: [number, number, number];
  vecBc: [number, number, number];
}

export interface DihedralMetrology {
  a: number;
  b: number;
  c: number;
  d: number;
  dihedralDeg: number;
  vecBa: [number, number, number];
  vecBc: [number, number, number];
  vecCd: [number, number, number];
}

export interface TupleMetrologyResult {
  indices: number[];
  pair: PairMetrology | null;
  angle: AngleMetrology | null;
  dihedral: DihedralMetrology | null;
}

export function measurePairMic(
  positions: ArrayLike<number>,
  natoms: number,
  i: number,
  j: number,
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
): PairMetrology | null {
  if (i < 0 || j < 0 || i >= natoms || j >= natoms || i === j) return null;
  const tc = parseTriclinicCell(cell, pbcMask);
  const m = micDelta(
    tc,
    positions[3 * i], positions[3 * i + 1], positions[3 * i + 2],
    positions[3 * j], positions[3 * j + 1], positions[3 * j + 2],
  );
  return {
    i,
    j,
    distanceA: m.distA,
    micDelta: [m.dx, m.dy, m.dz],
    crossed: m.crossed,
  };
}

export function measureAngleMic(
  positions: ArrayLike<number>,
  natoms: number,
  a: number,
  vertexB: number,
  c: number,
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
): AngleMetrology | null {
  if (a < 0 || vertexB < 0 || c < 0 || a >= natoms || vertexB >= natoms || c >= natoms) return null;
  if (a === vertexB || c === vertexB) return null;
  const tc = parseTriclinicCell(cell, pbcMask);
  const bx = positions[3 * vertexB], by = positions[3 * vertexB + 1], bz = positions[3 * vertexB + 2];
  const ba = micDelta(tc, bx, by, bz, positions[3 * a], positions[3 * a + 1], positions[3 * a + 2]);
  const bc = micDelta(tc, bx, by, bz, positions[3 * c], positions[3 * c + 1], positions[3 * c + 2]);
  const denom = Math.max(1e-12, ba.distA * bc.distA);
  const cos = Math.max(-1, Math.min(1, (ba.dx * bc.dx + ba.dy * bc.dy + ba.dz * bc.dz) / denom));
  return {
    a,
    vertexB,
    c,
    angleDeg: (Math.acos(cos) * 180) / Math.PI,
    armBaA: ba.distA,
    armBcA: bc.distA,
    vecBa: [ba.dx, ba.dy, ba.dz],
    vecBc: [bc.dx, bc.dy, bc.dz],
  };
}

export function measureDihedralMic(
  positions: ArrayLike<number>,
  natoms: number,
  a: number,
  b: number,
  c: number,
  d: number,
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
): DihedralMetrology | null {
  if ([a, b, c, d].some((idx) => idx < 0 || idx >= natoms)) return null;
  if (a === b || b === c || c === d) return null;
  const tc = parseTriclinicCell(cell, pbcMask);
  const b1 = micDelta(
    tc,
    positions[3 * a], positions[3 * a + 1], positions[3 * a + 2],
    positions[3 * b], positions[3 * b + 1], positions[3 * b + 2],
  );
  const b2 = micDelta(
    tc,
    positions[3 * b], positions[3 * b + 1], positions[3 * b + 2],
    positions[3 * c], positions[3 * c + 1], positions[3 * c + 2],
  );
  const b3 = micDelta(
    tc,
    positions[3 * c], positions[3 * c + 1], positions[3 * c + 2],
    positions[3 * d], positions[3 * d + 1], positions[3 * d + 2],
  );

  const n1x = b1.dy * b2.dz - b1.dz * b2.dy;
  const n1y = b1.dz * b2.dx - b1.dx * b2.dz;
  const n1z = b1.dx * b2.dy - b1.dy * b2.dx;
  const n2x = b2.dy * b3.dz - b2.dz * b3.dy;
  const n2y = b2.dz * b3.dx - b2.dx * b3.dz;
  const n2z = b2.dx * b3.dy - b2.dy * b3.dx;

  const l1 = Math.hypot(n1x, n1y, n1z);
  const l2 = Math.hypot(n2x, n2y, n2z);
  let dihedralDeg = 0;
  if (l1 > 1e-10 && l2 > 1e-10 && b2.distA > 1e-10) {
    const u1x = n1x / l1, u1y = n1y / l1, u1z = n1z / l1;
    const u2x = n2x / l2, u2y = n2y / l2, u2z = n2z / l2;
    const e2x = b2.dx / b2.distA, e2y = b2.dy / b2.distA, e2z = b2.dz / b2.distA;
    const m1x = u1y * e2z - u1z * e2y;
    const m1y = u1z * e2x - u1x * e2z;
    const m1z = u1x * e2y - u1y * e2x;
    const x = u1x * u2x + u1y * u2y + u1z * u2z;
    const y = m1x * u2x + m1y * u2y + m1z * u2z;
    dihedralDeg = (Math.atan2(y, x) * 180) / Math.PI;
  }

  return {
    a,
    b,
    c,
    d,
    dihedralDeg,
    vecBa: [-b1.dx, -b1.dy, -b1.dz],
    vecBc: [b2.dx, b2.dy, b2.dz],
    vecCd: [b3.dx, b3.dy, b3.dz],
  };
}

export function evaluateTupleMetrology(
  positions: ArrayLike<number>,
  natoms: number,
  indices: readonly number[],
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
): TupleMetrologyResult {
  const valid = indices.filter((idx) => Number.isInteger(idx) && idx >= 0 && idx < natoms).slice(0, 4);
  const pair = valid.length >= 2 ? measurePairMic(positions, natoms, valid[0], valid[1], cell, pbcMask) : null;
  const angle = valid.length >= 3 ? measureAngleMic(positions, natoms, valid[0], valid[1], valid[2], cell, pbcMask) : null;
  const dihedral = valid.length >= 4
    ? measureDihedralMic(positions, natoms, valid[0], valid[1], valid[2], valid[3], cell, pbcMask)
    : null;
  return { indices: valid, pair, angle, dihedral };
}

export interface RdfResult {
  rCentersA: Float32Array;
  gTotal: Float32Array;
  runningCn: Float32Array;
  rMaxA: number;
  rMinA: number;
  zblFloorA: number;
  covalentShellA: number;
  firstPeakRA: number;
  maxG: number;
}

export function computeRdf(
  positions: Float32Array,
  atomicNumbers: ArrayLike<number>,
  natoms: number,
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
  rMaxA = 6.4,
  nBins = 48,
): RdfResult {
  const bins = Math.max(12, Math.trunc(nBins));
  const rCentersA = new Float32Array(bins);
  const gTotal = new Float32Array(bins);
  const runningCn = new Float32Array(bins);
  const dr = rMaxA / bins;
  for (let b = 0; b < bins; b++) rCentersA[b] = (b + 0.5) * dr;

  let covSum = 0;
  for (let i = 0; i < natoms; i++) covSum += covalentRadius(atomicNumbers[i]);
  const covalentShellA = natoms > 0 ? 2 * (covSum / natoms) : 2.4;
  const zblFloorA = 1.75;

  if (natoms < 1) {
    return { rCentersA, gTotal, runningCn, rMaxA, rMinA: 0, zblFloorA, covalentShellA, firstPeakRA: 0, maxG: 1 };
  }

  const tc = parseTriclinicCell(cell, pbcMask);
  const counts = new Float64Array(bins);
  let rMinA = Infinity;

  let minPerp = Infinity;
  if (tc && tc.hasPbc) {
    for (let ax = 0; ax < 3; ax++) if (tc.pbc[ax] && tc.perpWidths[ax] < minPerp) minPerp = tc.perpWidths[ax];
  }

  if (tc && tc.hasPbc && minPerp < 2 * rMaxA && natoms <= 256) {
    const h = tc.h;
    const inv = tc.inv;
    const r0 = tc.pbc[0] ? Math.min(6, Math.max(1, Math.floor(rMaxA / Math.max(0.5, tc.perpWidths[0]) + 0.5001))) : 0;
    const r1 = tc.pbc[1] ? Math.min(6, Math.max(1, Math.floor(rMaxA / Math.max(0.5, tc.perpWidths[1]) + 0.5001))) : 0;
    const r2 = tc.pbc[2] ? Math.min(6, Math.max(1, Math.floor(rMaxA / Math.max(0.5, tc.perpWidths[2]) + 0.5001))) : 0;
    for (let a = 0; a < natoms; a++) {
      const ax = positions[3 * a], ay = positions[3 * a + 1], az = positions[3 * a + 2];
      for (let b = 0; b < natoms; b++) {
        const rx = positions[3 * b] - ax, ry = positions[3 * b + 1] - ay, rz = positions[3 * b + 2] - az;
        let bx0 = rx, by0 = ry, bz0 = rz;
        if (inv && a !== b) {
          const s0 = rx * inv[0] + ry * inv[3] + rz * inv[6];
          const s1 = rx * inv[1] + ry * inv[4] + rz * inv[7];
          const s2 = rx * inv[2] + ry * inv[5] + rz * inv[8];
          const m0 = tc.pbc[0] ? (-Math.round(s0) || 0) : 0;
          const m1 = tc.pbc[1] ? (-Math.round(s1) || 0) : 0;
          const m2 = tc.pbc[2] ? (-Math.round(s2) || 0) : 0;
          bx0 = rx + m0 * h[0] + m1 * h[3] + m2 * h[6];
          by0 = ry + m0 * h[1] + m1 * h[4] + m2 * h[7];
          bz0 = rz + m0 * h[2] + m1 * h[5] + m2 * h[8];
        }
        for (let ia = -r0; ia <= r0; ia++) {
          for (let ib = -r1; ib <= r1; ib++) {
            for (let ic = -r2; ic <= r2; ic++) {
              if (a === b && ia === 0 && ib === 0 && ic === 0) continue;
              const dx = bx0 + ia * h[0] + ib * h[3] + ic * h[6];
              const dy = by0 + ia * h[1] + ib * h[4] + ic * h[7];
              const dz = bz0 + ia * h[2] + ib * h[5] + ic * h[8];
              const d = Math.hypot(dx, dy, dz);
              if (d > 1e-5 && d < rMinA) rMinA = d;
              if (d > 1e-5 && d < rMaxA) {
                counts[Math.min(bins - 1, Math.floor(d / dr))] += 1;
              }
            }
          }
        }
      }
    }
  } else {
    const near = neighborPairs(positions, natoms, rMaxA, cell, pbcMask);
    for (let k = 0; k < near.count; k++) {
      const d = Math.sqrt(near.d2[k]);
      if (d > 1e-5 && d < rMinA) rMinA = d;
      if (d > 1e-5 && d < rMaxA) {
        counts[Math.min(bins - 1, Math.floor(d / dr))] += 2;
      }
    }
  }

  let volume = tc && tc.hasPbc && tc.volume > 1e-3 ? tc.volume : 0;
  if (volume <= 0) {
    let minX = Infinity, minY = Infinity, minZ = Infinity;
    let maxX = -Infinity, maxY = -Infinity, maxZ = -Infinity;
    for (let i = 0; i < natoms; i++) {
      const x = positions[3 * i], y = positions[3 * i + 1], z = positions[3 * i + 2];
      if (x < minX) minX = x; if (x > maxX) maxX = x;
      if (y < minY) minY = y; if (y > maxY) maxY = y;
      if (z < minZ) minZ = z; if (z > maxZ) maxZ = z;
    }
    const spanR = Math.max(2.0, 0.5 * Math.hypot(maxX - minX, maxY - minY, maxZ - minZ) + 1.2);
    volume = (4 / 3) * Math.PI * spanR * spanR * spanR;
  }

  const rho = natoms / Math.max(1e-3, volume);
  let cum = 0;
  let maxG = 0;
  let firstPeakRA = 0;
  for (let b = 0; b < bins; b++) {
    const perAtom = counts[b] / natoms;
    cum += perAtom;
    runningCn[b] = cum;
    const r0 = b * dr, r1 = (b + 1) * dr;
    const shellVol = (4 / 3) * Math.PI * (r1 * r1 * r1 - r0 * r0 * r0);
    const g = perAtom / Math.max(1e-9, rho * shellVol);
    gTotal[b] = g;
    if (g > maxG) {
      maxG = g;
      firstPeakRA = rCentersA[b];
    }
  }

  return {
    rCentersA,
    gTotal,
    runningCn,
    rMaxA,
    rMinA: Number.isFinite(rMinA) ? rMinA : 0,
    zblFloorA,
    covalentShellA,
    firstPeakRA,
    maxG: Math.max(1, maxG),
  };
}

// ─── CPU Spatial-Hash Ray-Cast Atom Picker ──────────────────────────────

export interface SpatialAtomGrid {
  positions: Float32Array;
  radii: Float32Array;
  natoms: number;
  minX: number;
  minY: number;
  minZ: number;
  cellSize: number;
  dimX: number;
  dimY: number;
  dimZ: number;
  cellStart: Int32Array;
  cellItems: Int32Array;
  maxRadius: number;
}

export function buildSpatialAtomGrid(
  positions: Float32Array,
  atomicNumbers: ArrayLike<number>,
  natoms: number,
  radiusScale = 1.0,
): SpatialAtomGrid {
  const radii = new Float32Array(natoms);
  let maxRadius = 0.35;
  let minX = Infinity, minY = Infinity, minZ = Infinity;
  let maxX = -Infinity, maxY = -Infinity, maxZ = -Infinity;

  for (let i = 0; i < natoms; i++) {
    const r = getElementSpec(atomicNumbers[i]).displayRadius * radiusScale;
    radii[i] = r;
    if (r > maxRadius) maxRadius = r;
    const x = positions[3 * i], y = positions[3 * i + 1], z = positions[3 * i + 2];
    if (x < minX) minX = x; if (x > maxX) maxX = x;
    if (y < minY) minY = y; if (y > maxY) maxY = y;
    if (z < minZ) minZ = z; if (z > maxZ) maxZ = z;
  }
  if (natoms === 0 || !Number.isFinite(minX)) {
    return {
      positions, radii, natoms: 0,
      minX: 0, minY: 0, minZ: 0, cellSize: 1, dimX: 1, dimY: 1, dimZ: 1,
      cellStart: new Int32Array(2), cellItems: new Int32Array(0), maxRadius,
    };
  }

  const cellSize = Math.max(1.2, maxRadius * 2.5);
  const dimX = Math.max(1, Math.min(128, Math.floor((maxX - minX) / cellSize) + 1));
  const dimY = Math.max(1, Math.min(128, Math.floor((maxY - minY) / cellSize) + 1));
  const dimZ = Math.max(1, Math.min(128, Math.floor((maxZ - minZ) / cellSize) + 1));
  const numCells = dimX * dimY * dimZ;
  const cellStart = new Int32Array(numCells + 1);
  const cellOf = new Int32Array(natoms);
  const invCell = 1 / cellSize;

  for (let i = 0; i < natoms; i++) {
    const cx = Math.min(dimX - 1, Math.max(0, Math.floor((positions[3 * i] - minX) * invCell)));
    const cy = Math.min(dimY - 1, Math.max(0, Math.floor((positions[3 * i + 1] - minY) * invCell)));
    const cz = Math.min(dimZ - 1, Math.max(0, Math.floor((positions[3 * i + 2] - minZ) * invCell)));
    const c = cx + dimX * (cy + dimY * cz);
    cellOf[i] = c;
    cellStart[c + 1]++;
  }
  for (let c = 0; c < numCells; c++) cellStart[c + 1] += cellStart[c];
  const cursor = cellStart.slice(0, numCells);
  const cellItems = new Int32Array(natoms);
  for (let i = 0; i < natoms; i++) cellItems[cursor[cellOf[i]]++] = i;

  return {
    positions, radii, natoms,
    minX, minY, minZ, cellSize, dimX, dimY, dimZ, cellStart, cellItems, maxRadius,
  };
}

export function pickAtomWithRay(
  grid: SpatialAtomGrid,
  ro: readonly [number, number, number],
  rd: readonly [number, number, number],
  pixelsPerRad: number,
  softTolerancePx = 5.0,
): number {
  if (grid.natoms === 0) return -1;

  let bestExactAtom = -1;
  let bestExactT = Infinity;
  let bestSoftAtom = -1;
  let bestSoftGapPx = softTolerancePx;

  const testAtom = (i: number) => {
    const cx = grid.positions[3 * i] - ro[0];
    const cy = grid.positions[3 * i + 1] - ro[1];
    const cz = grid.positions[3 * i + 2] - ro[2];
    const proj = cx * rd[0] + cy * rd[1] + cz * rd[2];
    if (proj <= 0.05) return;
    const r = grid.radii[i];
    const perp2 = cx * cx + cy * cy + cz * cz - proj * proj;
    const r2 = r * r;
    if (perp2 <= r2) {
      const t = proj - Math.sqrt(Math.max(0, r2 - perp2));
      if (t > 0.01 && (t < bestExactT || (t === bestExactT && i < bestExactAtom))) {
        bestExactT = t;
        bestExactAtom = i;
      }
    } else if (bestExactAtom < 0) {
      const gapWorld = Math.sqrt(Math.max(0, perp2)) - r;
      const gapPx = (gapWorld / proj) * pixelsPerRad;
      if (gapPx <= bestSoftGapPx) {
        bestSoftGapPx = gapPx;
        bestSoftAtom = i;
      }
    }
  };

  if (grid.natoms <= 512) {
    for (let i = 0; i < grid.natoms; i++) testAtom(i);
    return bestExactAtom >= 0 ? bestExactAtom : bestSoftAtom;
  }

  const pad = grid.maxRadius * 1.6 + 0.5;
  const bMinX = grid.minX - pad;
  const bMinY = grid.minY - pad;
  const bMinZ = grid.minZ - pad;
  const bMaxX = grid.minX + grid.dimX * grid.cellSize + pad;
  const bMaxY = grid.minY + grid.dimY * grid.cellSize + pad;
  const bMaxZ = grid.minZ + grid.dimZ * grid.cellSize + pad;

  let tMin = 0.01;
  let tMax = 1e6;
  const bounds: [number, number, number, number][] = [
    [ro[0], rd[0], bMinX, bMaxX],
    [ro[1], rd[1], bMinY, bMaxY],
    [ro[2], rd[2], bMinZ, bMaxZ],
  ];
  for (const [o, d, lo, hi] of bounds) {
    if (Math.abs(d) < 1e-8) {
      if (o < lo || o > hi) return -1;
    } else {
      let t0 = (lo - o) / d;
      let t1 = (hi - o) / d;
      if (t0 > t1) { const tmp = t0; t0 = t1; t1 = tmp; }
      if (t0 > tMin) tMin = t0;
      if (t1 < tMax) tMax = t1;
      if (tMin > tMax) return -1;
    }
  }

  const visited = new Uint8Array(grid.natoms);
  const step = Math.max(0.5, grid.cellSize * 0.5);
  const invCell = 1 / grid.cellSize;

  for (let t = tMin; t <= tMax; t += step) {
    if (bestExactAtom >= 0 && t - grid.maxRadius > bestExactT) break;
    const px = ro[0] + rd[0] * t;
    const py = ro[1] + rd[1] * t;
    const pz = ro[2] + rd[2] * t;
    const gx = Math.floor((px - grid.minX) * invCell);
    const gy = Math.floor((py - grid.minY) * invCell);
    const gz = Math.floor((pz - grid.minZ) * invCell);

    for (let nz = Math.max(0, gz - 1); nz <= Math.min(grid.dimZ - 1, gz + 1); nz++) {
      for (let ny = Math.max(0, gy - 1); ny <= Math.min(grid.dimY - 1, gy + 1); ny++) {
        for (let nx = Math.max(0, gx - 1); nx <= Math.min(grid.dimX - 1, gx + 1); nx++) {
          const c = nx + grid.dimX * (ny + grid.dimY * nz);
          for (let m = grid.cellStart[c], mEnd = grid.cellStart[c + 1]; m < mEnd; m++) {
            const idx = grid.cellItems[m];
            if (visited[idx]) continue;
            visited[idx] = 1;
            testAtom(idx);
          }
        }
      }
    }
  }

  return bestExactAtom >= 0 ? bestExactAtom : bestSoftAtom;
}
