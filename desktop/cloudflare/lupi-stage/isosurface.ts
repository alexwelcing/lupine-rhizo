/**
 * 3D Volumetric Triclinic Scalar-Field Splatting & 6-Tetrahedra Kuhn Marching Tetrahedra (< 4 ms at 24³):
 * Generates smooth Fresnel-lit translucent 3D glass meshes for SLOT_MESH_TR (10 floats/vert):
 * - 'calm_envelope': CALM γ >= level OOD danger pockets (APRICOT / RUST glass)
 * - 't4_cloud': |ΔF_T4| numerical force-noise clouds
 * - 'ion_percolation': time-integrated 3D mobile-ion (Li/Na/H/F/K/Ag or high-mobility defect) percolation tubes
 */

import {
  inferCellOrigin,
  magnitudePercentile,
  parseTriclinicCell,
  pbcBitsToMask,
  type TriclinicCell,
} from './chemistry.ts';
import { sampleLpt1AtStep, type Lpt1Trajectory } from './lptraj.ts';
import type { IsosurfaceMode } from './types.ts';

export interface TriclinicVolumeGrid {
  nx: number; // voxel count along a (default 24; vertex array is (nx+1)*(ny+1)*(nz+1))
  ny: number;
  nz: number;
  origin: [number, number, number];
  aVec: [number, number, number];
  bVec: [number, number, number];
  cVec: [number, number, number];
  pbc: [boolean, boolean, boolean];
  values: Float32Array; // length (nx+1)*(ny+1)*(nz+1)
}

export interface ExtractedIsosurfaceMesh {
  /** Interleaved SLOT_MESH_TR buffer: 10 floats/vertex [x, y, z, nx, ny, nz, r, g, b, a]. */
  meshBuffer: Float32Array;
  vertexCount: number;
  triangleCount: number;
}

const MOBILE_ION_Z = new Set([1, 3, 9, 11, 19, 47]);

// 6-tetrahedra Kuhn decomposition of a unit cube [0..7] sharing main body diagonal (0 -> 6):
// v0=(0,0,0), v1=(1,0,0), v2=(1,1,0), v3=(0,1,0), v4=(0,0,1), v5=(1,0,1), v6=(1,1,1), v7=(0,1,1)
const KUHN_TETRAHEDRA: readonly [number, number, number, number][] = [
  [0, 5, 1, 6],
  [0, 1, 2, 6],
  [0, 2, 3, 6],
  [0, 3, 7, 6],
  [0, 7, 4, 6],
  [0, 4, 5, 6],
];

const CUBE_CORNER_OFFSETS: readonly [number, number, number][] = [
  [0, 0, 0],
  [1, 0, 0],
  [1, 1, 0],
  [0, 1, 0],
  [0, 0, 1],
  [1, 0, 1],
  [1, 1, 1],
  [0, 1, 1],
];

function wrapGridIdx(i: number, n: number): number {
  const r = i % n;
  return r < 0 ? r + n : r;
}

/** Build a triclinic or padded bounding-box 24³ grid frame around `positions`. */
export function createTriclinicVolumeGrid(
  positions: ArrayLike<number>,
  natoms: number,
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
  dim = 24,
  padA = 2.4,
): { grid: TriclinicVolumeGrid; inv: Float64Array } {
  const nx = Math.max(8, Math.trunc(dim));
  const ny = nx;
  const nz = nx;
  const tc: TriclinicCell | null = parseTriclinicCell(cell, pbcMask);

  if (tc && tc.inv && tc.volume > 1.0) {
    const origin = inferCellOrigin(tc, positions, natoms);
    const h = tc.h;
    const grid: TriclinicVolumeGrid = {
      nx, ny, nz,
      origin,
      aVec: [h[0], h[1], h[2]],
      bVec: [h[3], h[4], h[5]],
      cVec: [h[6], h[7], h[8]],
      pbc: [...tc.pbc],
      values: new Float32Array((nx + 1) * (ny + 1) * (nz + 1)),
    };
    return { grid, inv: tc.inv };
  }

  let minX = Infinity, minY = Infinity, minZ = Infinity;
  let maxX = -Infinity, maxY = -Infinity, maxZ = -Infinity;
  for (let i = 0; i < natoms; i++) {
    const x = positions[3 * i], y = positions[3 * i + 1], z = positions[3 * i + 2];
    if (!Number.isFinite(x + y + z)) continue;
    if (x < minX) minX = x; if (x > maxX) maxX = x;
    if (y < minY) minY = y; if (y > maxY) maxY = y;
    if (z < minZ) minZ = z; if (z > maxZ) maxZ = z;
  }
  if (!Number.isFinite(minX)) {
    minX = -4; minY = -4; minZ = -4;
    maxX = 4; maxY = 4; maxZ = 4;
  }
  const lx = Math.max(4.0, maxX - minX + 2 * padA);
  const ly = Math.max(4.0, maxY - minY + 2 * padA);
  const lz = Math.max(4.0, maxZ - minZ + 2 * padA);
  const origin: [number, number, number] = [minX - padA, minY - padA, minZ - padA];
  const inv = new Float64Array([1 / lx, 0, 0, 0, 1 / ly, 0, 0, 0, 1 / lz]);
  const grid: TriclinicVolumeGrid = {
    nx, ny, nz,
    origin,
    aVec: [lx, 0, 0],
    bVec: [0, ly, 0],
    cVec: [0, 0, lz],
    pbc: [false, false, false],
    values: new Float32Array((nx + 1) * (ny + 1) * (nz + 1)),
  };
  return { grid, inv };
}

function syncPeriodicBoundaryPlanes(grid: TriclinicVolumeGrid): void {
  const { nx, ny, nz, pbc, values } = grid;
  const sx = 1;
  const sy = nx + 1;
  const sz = (nx + 1) * (ny + 1);

  if (pbc[0]) {
    for (let k = 0; k < nz; k++) {
      for (let j = 0; j < ny; j++) {
        values[nx * sx + j * sy + k * sz] = values[j * sy + k * sz];
      }
    }
  }
  if (pbc[1]) {
    const jMax = pbc[0] ? nx : nx - 1;
    for (let k = 0; k < nz; k++) {
      for (let i = 0; i <= jMax; i++) {
        values[i * sx + ny * sy + k * sz] = values[i * sx + k * sz];
      }
    }
  }
  if (pbc[2]) {
    const iMax = pbc[0] ? nx : nx - 1;
    const jMax = pbc[1] ? ny : ny - 1;
    for (let j = 0; j <= jMax; j++) {
      for (let i = 0; i <= iMax; i++) {
        values[i * sx + j * sy + nz * sz] = values[i * sx + j * sy];
      }
    }
  }
}

/**
 * Splat per-atom scalar weights onto a 24³ triclinic grid using periodic Gaussian kernels.
 * `combineMode = 'metaball'` prevents low-amplitude dense bulk from summing above threshold
 * while smoothly fusing adjacent hotspot atoms; `'accumulate'` integrates trajectory densities.
 */
export function splatAtomScalarGrid(
  positions: ArrayLike<number>,
  weights: ArrayLike<number>,
  natoms: number,
  cell?: ArrayLike<number> | null,
  pbcMask?: [boolean, boolean, boolean] | null,
  dim = 24,
  sigmaA = 0.96,
  combineMode: 'metaball' | 'accumulate' = 'metaball',
  targetGrid?: { grid: TriclinicVolumeGrid; inv: Float64Array },
): TriclinicVolumeGrid {
  const { grid, inv } = targetGrid ?? createTriclinicVolumeGrid(positions, natoms, cell, pbcMask, dim);
  const { nx, ny, nz, origin, aVec, bVec, cVec, pbc, values } = grid;
  const sy = nx + 1;
  const sz = (nx + 1) * (ny + 1);

  const la = Math.max(1.0, Math.hypot(aVec[0], aVec[1], aVec[2]));
  const lb = Math.max(1.0, Math.hypot(bVec[0], bVec[1], bVec[2]));
  const lc = Math.max(1.0, Math.hypot(cVec[0], cVec[1], cVec[2]));
  const cutA = sigmaA * 2.65;
  const cut2 = cutA * cutA;
  const inv2Sig2 = 1.0 / Math.max(1e-4, 2 * sigmaA * sigmaA);

  const radX = Math.min(Math.floor(nx / 2), Math.max(2, Math.ceil((cutA / la) * nx) + 1));
  const radY = Math.min(Math.floor(ny / 2), Math.max(2, Math.ceil((cutA / lb) * ny) + 1));
  const radZ = Math.min(Math.floor(nz / 2), Math.max(2, Math.ceil((cutA / lc) * nz) + 1));

  const maxField = combineMode === 'metaball' ? new Float32Array(values.length) : null;
  const sumField = combineMode === 'metaball' ? new Float32Array(values.length) : null;

  for (let a = 0; a < natoms; a++) {
    const w = weights[a];
    if (!(w > 1e-4)) continue;
    const px = positions[3 * a], py = positions[3 * a + 1], pz = positions[3 * a + 2];
    if (!Number.isFinite(px + py + pz)) continue;

    const rx = px - origin[0], ry = py - origin[1], rz = pz - origin[2];
    let u0 = rx * inv[0] + ry * inv[3] + rz * inv[6];
    let u1 = rx * inv[1] + ry * inv[4] + rz * inv[7];
    let u2 = rx * inv[2] + ry * inv[5] + rz * inv[8];
    if (pbc[0]) u0 = u0 - Math.floor(u0);
    if (pbc[1]) u1 = u1 - Math.floor(u1);
    if (pbc[2]) u2 = u2 - Math.floor(u2);

    // Wrapped Cartesian atom center inside the grid cell
    const wx = origin[0] + u0 * aVec[0] + u1 * bVec[0] + u2 * cVec[0];
    const wy = origin[1] + u0 * aVec[1] + u1 * bVec[1] + u2 * cVec[1];
    const wz = origin[2] + u0 * aVec[2] + u1 * bVec[2] + u2 * cVec[2];

    const ci = Math.round(u0 * nx);
    const cj = Math.round(u1 * ny);
    const ck = Math.round(u2 * nz);

    const dax = aVec[0] / nx, day = aVec[1] / nx, daz = aVec[2] / nx;
    for (let dk = -radZ; dk <= radZ; dk++) {
      const rawK = ck + dk;
      let gk: number;
      let shiftC = 0;
      if (pbc[2]) {
        gk = wrapGridIdx(rawK, nz);
        shiftC = Math.floor(rawK / nz);
      } else {
        if (rawK < 0 || rawK > nz) continue;
        gk = rawK;
      }
      const fk = (gk + shiftC * nz) / nz;
      const kx = origin[0] + fk * cVec[0] - wx;
      const ky = origin[1] + fk * cVec[1] - wy;
      const kz = origin[2] + fk * cVec[2] - wz;
      const kOff = gk * sz;

      for (let dj = -radY; dj <= radY; dj++) {
        const rawJ = cj + dj;
        let gj: number;
        let shiftB = 0;
        if (pbc[1]) {
          gj = wrapGridIdx(rawJ, ny);
          shiftB = Math.floor(rawJ / ny);
        } else {
          if (rawJ < 0 || rawJ > ny) continue;
          gj = rawJ;
        }
        const fj = (gj + shiftB * ny) / ny;
        const jkx = kx + fj * bVec[0];
        const jky = ky + fj * bVec[1];
        const jkz = kz + fj * bVec[2];
        const jkOff = kOff + gj * sy;

        for (let di = -radX; di <= radX; di++) {
          const rawI = ci + di;
          let gi: number;
          let shiftA = 0;
          if (pbc[0]) {
            gi = wrapGridIdx(rawI, nx);
            shiftA = Math.floor(rawI / nx);
          } else {
            if (rawI < 0 || rawI > nx) continue;
            gi = rawI;
          }
          const fiSteps = gi + shiftA * nx;
          const dx = jkx + fiSteps * dax;
          const dy = jky + fiSteps * day;
          const dz = jkz + fiSteps * daz;
          const d2 = dx * dx + dy * dy + dz * dz;
          if (d2 > cut2) continue;

          const contrib = w * Math.exp(-d2 * inv2Sig2);
          const idx = gi + jkOff;
          if (maxField && sumField) {
            if (contrib > maxField[idx]) maxField[idx] = contrib;
            sumField[idx] += contrib;
          } else {
            values[idx] += contrib;
          }
        }
      }
    }
  }

  if (maxField && sumField) {
    for (let i = 0; i < values.length; i++) {
      // Smooth metaball union: preserves exact single-atom peak height while bridging adjacent OOD atoms
      const mx = maxField[i];
      const extra = Math.max(0, sumField[i] - mx);
      values[i] = mx + 0.22 * Math.min(mx, extra);
    }
  }

  syncPeriodicBoundaryPlanes(grid);
  return grid;
}

/**
 * Time-integrated 3D mobile-ion (`Li`/`Na`/`H`/`F`/`K`/`Ag`, or top migrating cascade atoms)
 * percolation density splatted across the trajectory's frames.
 */
export function splatTrajectoryPercolationGrid(
  traj: Lpt1Trajectory,
  dim = 24,
  sigmaA = 0.82,
): TriclinicVolumeGrid {
  const n = traj.nAtoms;
  const pbcMask = pbcBitsToMask(traj.pbc);
  const branch = traj.active.length > 0 ? traj.active : traj.passive;
  const refPos = branch.length > 0 ? branch[0].pos : traj.pos0;
  const refCell = branch.length > 0 ? branch[0].cell : traj.cell0;

  const target = createTriclinicVolumeGrid(refPos, n, refCell, pbcMask, dim, 2.2);
  if (n === 0) return target.grid;

  const mobileWeights = new Float32Array(n);
  let mobileCount = 0;
  for (let i = 0; i < n; i++) {
    if (MOBILE_ION_Z.has(traj.atomicNumbers[i])) {
      mobileWeights[i] = 1.0;
      mobileCount++;
    }
  }

  // Fallback for non-ionic crystals (e.g. Fe/Cu/Si cascade): track high-mobility displaced/migrating atoms
  if (mobileCount === 0 && branch.length >= 2) {
    const first = branch[0].pos;
    const travel = new Float32Array(n);
    for (let k = 1; k < branch.length; k++) {
      const p = branch[k].pos;
      for (let i = 0; i < n; i++) {
        const d = Math.hypot(p[3 * i] - first[3 * i], p[3 * i + 1] - first[3 * i + 1], p[3 * i + 2] - first[3 * i + 2]);
        if (d > travel[i]) travel[i] = d;
      }
    }
    const p85 = Math.max(0.28, magnitudePercentile(travel, 0.85));
    for (let i = 0; i < n; i++) {
      if (travel[i] >= p85 * 0.65 && travel[i] > 0.20) {
        mobileWeights[i] = Math.min(1.5, travel[i] / p85);
        mobileCount++;
      }
    }
  }
  if (mobileCount === 0) {
    mobileWeights.fill(1.0);
  }

  // Integrate up to 28 evenly spaced samples across [minStep, maxStep] for continuous percolation tubes
  const nSamples = branch.length <= 1 ? 1 : Math.min(28, Math.max(branch.length, 16));
  const minS = traj.minStep;
  const spanS = Math.max(1, traj.maxStep - minS);

  for (let s = 0; s < nSamples; s++) {
    const stepVal = nSamples === 1 ? minS : minS + (spanS * s) / (nSamples - 1);
    const frame = sampleLpt1AtStep(traj, stepVal);
    splatAtomScalarGrid(frame.activePos, mobileWeights, n, refCell, pbcMask, dim, sigmaA, 'accumulate', target);
  }

  // Normalize peak channel density to ~2.8 so default isosurface_level = 1.2 reveals crisp percolation tubes
  const vals = target.grid.values;
  const nonZero: number[] = [];
  for (let i = 0; i < vals.length; i++) {
    if (vals[i] > 1e-4) nonZero.push(vals[i]);
  }
  if (nonZero.length > 0) {
    const p97 = magnitudePercentile(new Float32Array(nonZero), 0.97);
    const scale = p97 > 1e-5 ? 2.75 / p97 : 1.0;
    for (let i = 0; i < vals.length; i++) vals[i] *= scale;
  }
  syncPeriodicBoundaryPlanes(target.grid);
  return target.grid;
}

/**
 * 6-Tetrahedra Kuhn Marching Tetrahedra surface extractor with smooth world-space
 * central-difference gradient normals (-∇φ) and canonical edge interpolation.
 */
export function extractMarchingTetrahedra(
  grid: TriclinicVolumeGrid,
  isoLevel: number,
  rgba: readonly [number, number, number, number],
): ExtractedIsosurfaceMesh {
  const { nx, ny, nz, origin, aVec, bVec, cVec, pbc, values } = grid;
  const vxCount = nx + 1;
  const vyCount = ny + 1;
  const vzCount = nz + 1;
  const totalVerts = vxCount * vyCount * vzCount;
  const sy = vxCount;
  const sz = vxCount * vyCount;

  // Lazily compute grid world positions & smooth outward gradient normals (-∇φ) ONLY on active surface vertices!
  const posGrid = new Float32Array(totalVerts * 3);
  const nrmGrid = new Float32Array(totalVerts * 3);
  const vertReady = new Uint8Array(totalVerts);

  const tc = parseTriclinicCell([
    aVec[0], aVec[1], aVec[2],
    bVec[0], bVec[1], bVec[2],
    cVec[0], cVec[1], cVec[2],
  ], pbc);
  const inv = tc?.inv;
  const invNx = 1 / nx, invNy = 1 / ny, invNz = 1 / nz;

  const ensureVert = (idx: number) => {
    if (vertReady[idx]) return;
    vertReady[idx] = 1;
    const i = idx % vxCount;
    const rem = (idx - i) / vxCount;
    const j = rem % vyCount;
    const k = (rem - j) / vyCount;

    const fi = i * invNx, fj = j * invNy, fk = k * invNz;
    const p3 = idx * 3;
    posGrid[p3] = origin[0] + fi * aVec[0] + fj * bVec[0] + fk * cVec[0];
    posGrid[p3 + 1] = origin[1] + fi * aVec[1] + fj * bVec[1] + fk * cVec[1];
    posGrid[p3 + 2] = origin[2] + fi * aVec[2] + fj * bVec[2] + fk * cVec[2];

    const im = pbc[0] ? wrapGridIdx(i - 1, nx) : (i > 0 ? i - 1 : 0);
    const ip = pbc[0] ? wrapGridIdx(i + 1, nx) : (i < nx ? i + 1 : nx);
    const jm = pbc[1] ? wrapGridIdx(j - 1, ny) : (j > 0 ? j - 1 : 0);
    const jp = pbc[1] ? wrapGridIdx(j + 1, ny) : (j < ny ? j + 1 : ny);
    const km = pbc[2] ? wrapGridIdx(k - 1, nz) : (k > 0 ? k - 1 : 0);
    const kp = pbc[2] ? wrapGridIdx(k + 1, nz) : (k < nz ? k + 1 : nz);

    const scaleI = (pbc[0] || (i > 0 && i < nx)) ? 0.5 * nx : nx;
    const scaleJ = (pbc[1] || (j > 0 && j < ny)) ? 0.5 * ny : ny;
    const scaleK = (pbc[2] || (k > 0 && k < nz)) ? 0.5 * nz : nz;

    const du0 = -(values[ip + j * sy + k * sz] - values[im + j * sy + k * sz]) * scaleI;
    const du1 = -(values[i + jp * sy + k * sz] - values[i + jm * sy + k * sz]) * scaleJ;
    const du2 = -(values[i + j * sy + kp * sz] - values[i + j * sy + km * sz]) * scaleK;

    let gx = du0, gy = du1, gz = du2;
    if (inv) {
      gx = du0 * inv[0] + du1 * inv[1] + du2 * inv[2];
      gy = du0 * inv[3] + du1 * inv[4] + du2 * inv[5];
      gz = du0 * inv[6] + du1 * inv[7] + du2 * inv[8];
    }
    const glen = Math.hypot(gx, gy, gz);
    if (glen > 1e-9) {
      nrmGrid[p3] = gx / glen;
      nrmGrid[p3 + 1] = gy / glen;
      nrmGrid[p3 + 2] = gz / glen;
    }
  };

  let capFloats = 12000;
  let out = new Float32Array(capFloats);
  let floatLen = 0;

  const rCol = rgba[0], gCol = rgba[1], bCol = rgba[2], aCol = rgba[3];

  const interpEdge = (idxA: number, idxB: number, dst: Float32Array, off: number) => {
    const lo = idxA < idxB ? idxA : idxB;
    const hi = idxA < idxB ? idxB : idxA;
    ensureVert(lo);
    ensureVert(hi);
    const fLo = values[lo];
    const fHi = values[hi];
    const denom = fHi - fLo;
    const t = Math.abs(denom) > 1e-12 ? Math.max(0, Math.min(1, (isoLevel - fLo) / denom)) : 0.5;
    const omt = 1 - t;
    const pLo = lo * 3, pHi = hi * 3;
    dst[off] = posGrid[pLo] * omt + posGrid[pHi] * t;
    dst[off + 1] = posGrid[pLo + 1] * omt + posGrid[pHi + 1] * t;
    dst[off + 2] = posGrid[pLo + 2] * omt + posGrid[pHi + 2] * t;
    dst[off + 3] = nrmGrid[pLo] * omt + nrmGrid[pHi] * t;
    dst[off + 4] = nrmGrid[pLo + 1] * omt + nrmGrid[pHi + 1] * t;
    dst[off + 5] = nrmGrid[pLo + 2] * omt + nrmGrid[pHi + 2] * t;
  };

  const writeOutVert = (e: Float32Array, vo: number, sfx: number, sfy: number, sfz: number) => {
    let nxv = e[vo + 3], nyv = e[vo + 4], nzv = e[vo + 5];
    const nl = Math.hypot(nxv, nyv, nzv);
    if (nl > 1e-6) {
      const inl = 1 / nl;
      nxv *= inl; nyv *= inl; nzv *= inl;
    } else {
      nxv = sfx; nyv = sfy; nzv = sfz;
    }
    out[floatLen++] = e[vo];
    out[floatLen++] = e[vo + 1];
    out[floatLen++] = e[vo + 2];
    out[floatLen++] = nxv;
    out[floatLen++] = nyv;
    out[floatLen++] = nzv;
    out[floatLen++] = rCol;
    out[floatLen++] = gCol;
    out[floatLen++] = bCol;
    out[floatLen++] = aCol;
  };

  const emitTri = (e: Float32Array, aOff: number, bOff: number, cOff: number) => {
    const abx = e[bOff] - e[aOff], aby = e[bOff + 1] - e[aOff + 1], abz = e[bOff + 2] - e[aOff + 2];
    const acx = e[cOff] - e[aOff], acy = e[cOff + 1] - e[aOff + 1], acz = e[cOff + 2] - e[aOff + 2];
    let fnx = aby * acz - abz * acy;
    let fny = abz * acx - abx * acz;
    let fnz = abx * acy - aby * acx;
    const flen = Math.hypot(fnx, fny, fnz);
    if (flen < 1e-11) return;
    const ifl = 1 / flen;
    fnx *= ifl; fny *= ifl; fnz *= ifl;

    const gnx = e[aOff + 3] + e[bOff + 3] + e[cOff + 3];
    const gny = e[aOff + 4] + e[bOff + 4] + e[cOff + 4];
    const gnz = e[aOff + 5] + e[bOff + 5] + e[cOff + 5];
    const flip = gnx * fnx + gny * fny + gnz * fnz < 0;
    const o1 = flip ? cOff : bOff;
    const o2 = flip ? bOff : cOff;
    const sfx = flip ? -fnx : fnx, sfy = flip ? -fny : fny, sfz = flip ? -fnz : fnz;

    if (floatLen + 30 > capFloats) {
      capFloats *= 2;
      const grown = new Float32Array(capFloats);
      grown.set(out);
      out = grown;
    }

    writeOutVert(e, aOff, sfx, sfy, sfz);
    writeOutVert(e, o1, sfx, sfy, sfz);
    writeOutVert(e, o2, sfx, sfy, sfz);
  };

  const cIdx = new Int32Array(8);
  const cVal = new Float32Array(8);
  const inVerts = new Int32Array(4);
  const outVerts = new Int32Array(4);
  const edgeScratch = new Float32Array(24);

  for (let k = 0; k < nz; k++) {
    const kOff = k * sz;
    for (let j = 0; j < ny; j++) {
      const jkOff = kOff + j * sy;
      for (let i = 0; i < nx; i++) {
        const b0 = jkOff + i;
        const b1 = b0 + 1;
        const b3 = b0 + sy;
        const b2 = b3 + 1;
        const b4 = b0 + sz;
        const b5 = b4 + 1;
        const b7 = b4 + sy;
        const b6 = b7 + 1;

        const v0 = values[b0], v1 = values[b1], v2 = values[b2], v3 = values[b3];
        const v4 = values[b4], v5 = values[b5], v6 = values[b6], v7 = values[b7];
        const m8 =
          (v0 >= isoLevel ? 1 : 0) |
          (v1 >= isoLevel ? 2 : 0) |
          (v2 >= isoLevel ? 4 : 0) |
          (v3 >= isoLevel ? 8 : 0) |
          (v4 >= isoLevel ? 16 : 0) |
          (v5 >= isoLevel ? 32 : 0) |
          (v6 >= isoLevel ? 64 : 0) |
          (v7 >= isoLevel ? 128 : 0);
        if (m8 === 0 || m8 === 255) continue;

        cIdx[0] = b0; cIdx[1] = b1; cIdx[2] = b2; cIdx[3] = b3;
        cIdx[4] = b4; cIdx[5] = b5; cIdx[6] = b6; cIdx[7] = b7;
        cVal[0] = v0; cVal[1] = v1; cVal[2] = v2; cVal[3] = v3;
        cVal[4] = v4; cVal[5] = v5; cVal[6] = v6; cVal[7] = v7;

        for (let t = 0; t < 6; t++) {
          const tet = KUHN_TETRAHEDRA[t];
          let nIn = 0;
          let nOut = 0;
          for (let v = 0; v < 4; v++) {
            const ci = tet[v];
            if (cVal[ci] >= isoLevel) inVerts[nIn++] = cIdx[ci];
            else outVerts[nOut++] = cIdx[ci];
          }
          if (nIn === 0 || nIn === 4) continue;

          if (nIn === 1) {
            interpEdge(inVerts[0], outVerts[0], edgeScratch, 0);
            interpEdge(inVerts[0], outVerts[1], edgeScratch, 6);
            interpEdge(inVerts[0], outVerts[2], edgeScratch, 12);
            emitTri(edgeScratch, 0, 6, 12);
          } else if (nIn === 3) {
            interpEdge(outVerts[0], inVerts[0], edgeScratch, 0);
            interpEdge(outVerts[0], inVerts[1], edgeScratch, 6);
            interpEdge(outVerts[0], inVerts[2], edgeScratch, 12);
            emitTri(edgeScratch, 0, 6, 12);
          } else {
            interpEdge(inVerts[0], outVerts[0], edgeScratch, 0);
            interpEdge(inVerts[0], outVerts[1], edgeScratch, 6);
            interpEdge(inVerts[1], outVerts[1], edgeScratch, 12);
            interpEdge(inVerts[1], outVerts[0], edgeScratch, 18);
            emitTri(edgeScratch, 0, 6, 12);
            emitTri(edgeScratch, 0, 12, 18);
          }
        }
      }
    }
  }

  const meshBuffer = out.subarray(0, floatLen);
  const vertexCount = floatLen / 10;
  return {
    meshBuffer,
    vertexCount,
    triangleCount: vertexCount / 3,
  };
}

// ─── LRU Cached Stage Volumetric Isosurface Builder ──────────────────────

const PERCOLATION_GRID_CACHE = new Map<string, TriclinicVolumeGrid>();
const ISOSURFACE_MESH_CACHE = new Map<string, ExtractedIsosurfaceMesh>();

export function isosurfaceModeRgba(mode: IsosurfaceMode, level: number): [number, number, number, number] {
  if (mode === 'calm_envelope') {
    return level >= 2.2 ? [0.93, 0.31, 0.11, 0.40] : [1.0, 0.62, 0.30, 0.35];
  }
  if (mode === 't4_cloud') {
    return [0.95, 0.38, 0.60, 0.34];
  }
  // 'ion_percolation'
  return [0.44, 0.92, 0.76, 0.35];
}

export function buildCachedTrajectoryIsosurface(
  traj: Lpt1Trajectory,
  positions: Float32Array,
  calmGamma: Float32Array,
  t4Mag: Float32Array,
  cell: Float32Array,
  step: number,
  mode: IsosurfaceMode,
  level: number,
): ExtractedIsosurfaceMesh | null {
  if (mode === 'off' || traj.nAtoms <= 0) return null;
  const cleanLevel = Math.max(0.15, Number.isFinite(level) ? level : 1.2);
  const trajId = `${traj.initShaHex24}:${traj.nAtoms}:${traj.nActive}:${traj.nPassive}`;
  const stepKey = mode === 'ion_percolation' ? 'all' : step.toFixed(2);
  const cacheKey = `${trajId}:${mode}:${stepKey}:${cleanLevel.toFixed(3)}`;

  const hit = ISOSURFACE_MESH_CACHE.get(cacheKey);
  if (hit) return hit;

  let grid: TriclinicVolumeGrid;
  const pbcMask = pbcBitsToMask(traj.pbc);

  if (mode === 'ion_percolation') {
    let percGrid = PERCOLATION_GRID_CACHE.get(trajId);
    if (!percGrid) {
      percGrid = splatTrajectoryPercolationGrid(traj, 24, 0.82);
      if (PERCOLATION_GRID_CACHE.size >= 8) {
        const oldest = PERCOLATION_GRID_CACHE.keys().next().value;
        if (oldest !== undefined) PERCOLATION_GRID_CACHE.delete(oldest);
      }
      PERCOLATION_GRID_CACHE.set(trajId, percGrid);
    }
    grid = percGrid;
  } else if (mode === 'calm_envelope') {
    grid = splatAtomScalarGrid(positions, calmGamma, traj.nAtoms, cell, pbcMask, 24, 0.98, 'metaball');
  } else {
    // 't4_cloud': scale |ΔF_T4| relative to p70 baseline so level = 1.2 isolates force-noise clouds
    const n = traj.nAtoms;
    const weights = new Float32Array(n);
    const p70 = Math.max(1e-4, magnitudePercentile(t4Mag, 0.70));
    const maxT4 = magnitudePercentile(t4Mag, 0.999);
    const scale = maxT4 > cleanLevel * 1.35 ? 1.0 : 1.0 / p70;
    for (let i = 0; i < n; i++) weights[i] = t4Mag[i] * scale;
    grid = splatAtomScalarGrid(positions, weights, n, cell, pbcMask, 24, 0.96, 'metaball');
  }

  const mesh = extractMarchingTetrahedra(grid, cleanLevel, isosurfaceModeRgba(mode, cleanLevel));
  if (ISOSURFACE_MESH_CACHE.size >= 24) {
    const oldest = ISOSURFACE_MESH_CACHE.keys().next().value;
    if (oldest !== undefined) ISOSURFACE_MESH_CACHE.delete(oldest);
  }
  ISOSURFACE_MESH_CACHE.set(cacheKey, mesh);
  return mesh;
}
