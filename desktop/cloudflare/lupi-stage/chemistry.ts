/**
 * Chemistry kernels ported from Lupi:
 * - Molecular & distance bond perception (packages/core/src/bonds/{classes,grid,perceive}.ts)
 * - 8-nearest-neighbor Quilez analytic contact occlusion bake (packages/scene/src/atomContactOcclusion.ts)
 * - p95 vector field percentile scaling (packages/core/src/vectorFields.ts)
 * - Minimum-pair-distance r_min spatial search & PS4 tetrahedra detection
 * - CPU spatial-hash ray-cast atom picker (packages/scene/src/atomPick.ts)
 */

import { getElementSpec } from './elements.ts';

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

export interface NeighborPairs {
  count: number;
  i: Int32Array;
  j: Int32Array;
  d2: Float64Array;
}

export function neighborPairs(positions: ArrayLike<number>, natoms: number, reach: number): NeighborPairs {
  let capacity = Math.max(64, natoms * 16);
  let pi = new Int32Array(capacity);
  let pj = new Int32Array(capacity);
  let pd = new Float64Array(capacity);
  let count = 0;
  if (!(natoms >= 2) || !(reach > 0) || !Number.isFinite(reach)) {
    return { count: 0, i: pi.subarray(0, 0), j: pj.subarray(0, 0), d2: pd.subarray(0, 0) };
  }

  const cell = Math.min(reach, GRID_MAX_CELL_A);
  const span = Math.ceil(reach / cell);
  const reach2 = reach * reach;
  const cx = new Int32Array(natoms);
  const cy = new Int32Array(natoms);
  const cz = new Int32Array(natoms);
  const finite = new Uint8Array(natoms);
  let minX = Infinity, minY = Infinity, minZ = Infinity;
  let maxX = -Infinity, maxY = -Infinity, maxZ = -Infinity;

  for (let a = 0; a < natoms; a++) {
    const x = positions[3 * a];
    const y = positions[3 * a + 1];
    const z = positions[3 * a + 2];
    if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(z)) continue;
    finite[a] = 1;
    const gx = Math.floor(x / cell);
    const gy = Math.floor(y / cell);
    const gz = Math.floor(z / cell);
    cx[a] = gx; cy[a] = gy; cz[a] = gz;
    if (gx < minX) minX = gx;
    if (gx > maxX) maxX = gx;
    if (gy < minY) minY = gy;
    if (gy > maxY) maxY = gy;
    if (gz < minZ) minZ = gz;
    if (gz > maxZ) maxZ = gz;
  }
  if (minX === Infinity) {
    return { count: 0, i: pi.subarray(0, 0), j: pj.subarray(0, 0), d2: pd.subarray(0, 0) };
  }

  const nx = maxX - minX + 1;
  const ny = maxY - minY + 1;
  const nz = maxZ - minZ + 1;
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
            if (count === capacity) {
              capacity *= 2;
              const ni = new Int32Array(capacity); ni.set(pi); pi = ni;
              const nj = new Int32Array(capacity); nj.set(pj); pj = nj;
              const nd = new Float64Array(capacity); nd.set(pd); pd = nd;
            }
            pi[count] = a;
            pj[count] = b;
            pd[count] = d2;
            count++;
          }
        }
      }
    }
    for (let k = start + 1; k < count; k++) {
      const jk = pj[k];
      const dk = pd[k];
      let m = k - 1;
      while (m >= start && pj[m] > jk) {
        pj[m + 1] = pj[m];
        pd[m + 1] = pd[m];
        m--;
      }
      pj[m + 1] = jk;
      pd[m + 1] = dk;
    }
  }

  return { count, i: pi.subarray(0, count), j: pj.subarray(0, count), d2: pd.subarray(0, count) };
}

export interface PerceivedBondGraph {
  count: number;
  pairs: Int32Array; // [i0, j0, i1, j1, ...]
  kinds: Uint8Array; // 0 = covalent, 1 = coordination, 2 = ionicContact
}

export function perceiveBonds(
  atomicNumbers: ArrayLike<number>,
  positions: ArrayLike<number>,
  natoms: number,
  tolerance = DEFAULT_BOND_TOLERANCE,
): PerceivedBondGraph {
  const n = Math.max(0, Math.min(natoms, atomicNumbers.length, Math.floor(positions.length / 3)));
  if (n < 2) return { count: 0, pairs: new Int32Array(0), kinds: new Uint8Array(0) };

  if (n > MOLECULAR_RECIPE_MAX_ATOMS) {
    const rcov = new Float64Array(n);
    let maxR = 0;
    for (let a = 0; a < n; a++) {
      rcov[a] = covalentRadius(atomicNumbers[a]);
      if (rcov[a] > maxR) maxR = rcov[a];
    }
    const near = neighborPairs(positions, n, Math.max(CLASH_FLOOR_A, 2 * maxR + tolerance));
    const keep: number[] = [];
    for (let k = 0; k < near.count; k++) {
      const cut = rcov[near.i[k]] + rcov[near.j[k]] + tolerance;
      if (near.d2[k] >= CLASH2 && near.d2[k] <= cut * cut) keep.push(k);
    }
    const pairs = new Int32Array(keep.length * 2);
    for (let m = 0; m < keep.length; m++) {
      const k = keep[m];
      pairs[2 * m] = near.i[k];
      pairs[2 * m + 1] = near.j[k];
    }
    return { count: keep.length, pairs, kinds: new Uint8Array(keep.length) };
  }

  // Full Lupi molecular.v1 8-step recipe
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

  const near = neighborPairs(positions, n, reach);
  const cap = near.count;
  const ci = new Int32Array(cap);
  const cj = new Int32Array(cap);
  const cd = new Float64Array(cap);
  const cstretch = new Float64Array(cap);
  const ckind = new Uint8Array(cap);
  const alive = new Uint8Array(cap);
  const bridgingBond = new Uint8Array(cap);
  const KIND_METAL_H = 3;
  let m = 0;

  const add = (a: number, b: number, d2: number, kind: number) => {
    const d = Math.sqrt(d2);
    ci[m] = a; cj[m] = b; cd[m] = d;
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
      if (d2 <= cut * cut) add(a, b, d2, BOND_KIND_COVALENT);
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
      if (cut > 0 && d2 <= cut * cut) add(a, b, d2, kind);
      continue;
    }
    if (ca === CLS_ION || cb === CLS_ION) {
      if (ca === CLS_ION && cb === CLS_ION) continue;
      const ion = ca === CLS_ION ? a : b;
      const partner = ca === CLS_ION ? b : a;
      if (!Number.isNaN(rdonor[partner])) {
        const cut = rion[ion] + rdonor[partner] + ION_CONTACT_MARGIN_A;
        if (d2 <= cut * cut) add(a, b, d2, BOND_KIND_IONIC);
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

  // Step 5: acute angle at covalent centers
  for (let a = 0; a < n; a++) {
    if (cls[a] !== CLS_COV) continue;
    const bonds = aliveOfKind(a, BOND_KIND_COVALENT);
    if (bonds.length < 2) continue;
    bonds.sort(byStretch);
    const ax = positions[3 * a], ay = positions[3 * a + 1], az = positions[3 * a + 2];
    const keptBonds: number[] = [];
    for (const k of bonds) {
      if (!bridgingBond[k]) {
        const o = other(k, a);
        const ux = positions[3 * o] - ax, uy = positions[3 * o + 1] - ay, uz = positions[3 * o + 2] - az;
        const uu = ux * ux + uy * uy + uz * uz;
        let acute = false;
        for (const q of keptBonds) {
          const p = other(q, a);
          const vx = positions[3 * p] - ax, vy = positions[3 * p + 1] - ay, vz = positions[3 * p + 2] - az;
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
  let w = 0;
  for (let k = 0; k < total; k++) {
    if (!alive[k]) continue;
    pairs[2 * w] = ci[k];
    pairs[2 * w + 1] = cj[k];
    kinds[w] = ckind[k];
    w++;
  }
  return { count, pairs, kinds };
}

// ─── 8-Neighbor Contact Occlusion Bake ──────────────────────────────────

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
    rgba[t] = 128;
    rgba[t + 1] = 128;
    rgba[t + 2] = 128;
    rgba[t + 3] = 0;
  }
  if (natoms < 2 || natoms > 50000) {
    return { width: CONTACT_TEXTURE_WIDTH, height: rows, range, rgba };
  }

  let minX = Infinity, minY = Infinity, minZ = Infinity;
  let maxX = -Infinity, maxY = -Infinity, maxZ = -Infinity;
  for (let i = 0; i < natoms * 3; i += 3) {
    const x = positions[i], y = positions[i + 1], z = positions[i + 2];
    if (x < minX) minX = x; if (x > maxX) maxX = x;
    if (y < minY) minY = y; if (y > maxY) maxY = y;
    if (z < minZ) minZ = z; if (z > maxZ) maxZ = z;
  }
  if (!Number.isFinite(minX + maxX + minY + maxY + minZ + maxZ)) {
    return { width: CONTACT_TEXTURE_WIDTH, height: rows, range, rgba };
  }

  let cellSize = range;
  let dimX = 1, dimY = 1, dimZ = 1;
  for (let attempt = 0; attempt < 16; attempt++) {
    dimX = Math.floor((maxX - minX) / cellSize) + 1;
    dimY = Math.floor((maxY - minY) / cellSize) + 1;
    dimZ = Math.floor((maxZ - minZ) / cellSize) + 1;
    if (dimX * dimY * dimZ <= 500_000) break;
    cellSize *= 2;
  }
  const invCell = 1 / cellSize;
  const numCells = dimX * dimY * dimZ;
  const strideY = dimX;
  const strideZ = dimX * dimY;
  const cellStart = new Int32Array(numCells + 1);
  const cellOf = new Int32Array(natoms);

  for (let i = 0; i < natoms; i++) {
    const cx = Math.min(dimX - 1, Math.max(0, Math.floor((positions[3 * i] - minX) * invCell)));
    const cy = Math.min(dimY - 1, Math.max(0, Math.floor((positions[3 * i + 1] - minY) * invCell)));
    const cz = Math.min(dimZ - 1, Math.max(0, Math.floor((positions[3 * i + 2] - minZ) * invCell)));
    const c = cx + cy * strideY + cz * strideZ;
    cellOf[i] = c;
    cellStart[c + 1]++;
  }
  for (let c = 0; c < numCells; c++) cellStart[c + 1] += cellStart[c];
  const cursor = cellStart.slice(0, numCells);
  const cellItems = new Int32Array(natoms);
  for (let i = 0; i < natoms; i++) cellItems[cursor[cellOf[i]]++] = i;

  const K = CONTACT_OCCLUSION_NEIGHBORS;
  const r2 = range * range;
  const invRange = 1 / range;
  const bestD2 = new Float64Array(K);
  const bestJ = new Int32Array(K);

  for (let i = 0; i < natoms; i++) {
    const ix = positions[3 * i], iy = positions[3 * i + 1], iz = positions[3 * i + 2];
    const cell = cellOf[i];
    const cx = cell % dimX;
    const cy = Math.floor(cell / strideY) % dimY;
    const cz = Math.floor(cell / strideZ);
    let found = 0;

    for (let nz = Math.max(0, cz - 1); nz <= Math.min(dimZ - 1, cz + 1); nz++) {
      for (let ny = Math.max(0, cy - 1); ny <= Math.min(dimY - 1, cy + 1); ny++) {
        for (let nx = Math.max(0, cx - 1); nx <= Math.min(dimX - 1, cx + 1); nx++) {
          const nCell = nx + ny * strideY + nz * strideZ;
          for (let m = cellStart[nCell], mEnd = cellStart[nCell + 1]; m < mEnd; m++) {
            const j = cellItems[m];
            if (j === i) continue;
            const dx = positions[3 * j] - ix;
            const dy = positions[3 * j + 1] - iy;
            const dz = positions[3 * j + 2] - iz;
            const d2 = dx * dx + dy * dy + dz * dz;
            if (d2 >= r2 || d2 < 1e-12) continue;
            if (found === K && (d2 > bestD2[K - 1] || (d2 === bestD2[K - 1] && j > bestJ[K - 1]))) continue;
            let slot = found < K ? found : K - 1;
            while (slot > 0 && (bestD2[slot - 1] > d2 || (bestD2[slot - 1] === d2 && bestJ[slot - 1] > j))) {
              bestD2[slot] = bestD2[slot - 1];
              bestJ[slot] = bestJ[slot - 1];
              slot--;
            }
            bestD2[slot] = d2;
            bestJ[slot] = j;
            if (found < K) found++;
          }
        }
      }
    }

    const base = i * K;
    for (let k = 0; k < found; k++) {
      const j = bestJ[k];
      const b = (base + k) * 4;
      rgba[b] = snorm8((positions[3 * j] - ix) * invRange) + 128;
      rgba[b + 1] = snorm8((positions[3 * j + 1] - iy) * invRange) + 128;
      rgba[b + 2] = snorm8((positions[3 * j + 2] - iz) * invRange) + 128;
      rgba[b + 3] = Math.max(0, Math.min(255, atomicNumbers[j] | 0));
    }
  }

  return { width: CONTACT_TEXTURE_WIDTH, height: rows, range, rgba };
}

// ─── Vector Field p95 Percentile & Min-Pair Distance ────────────────────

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
}

export function findMinPairDistance(positions: Float32Array, natoms: number): MinPairResult | null {
  if (natoms < 2) return null;
  const near = neighborPairs(positions, natoms, 4.2);
  let bestD2 = Infinity;
  let bestI = -1;
  let bestJ = -1;
  for (let k = 0; k < near.count; k++) {
    if (near.d2[k] > 1e-10 && near.d2[k] < bestD2) {
      bestD2 = near.d2[k];
      bestI = near.i[k];
      bestJ = near.j[k];
    }
  }
  if (bestI < 0 && natoms <= 256) {
    for (let a = 0; a < natoms; a++) {
      for (let b = a + 1; b < natoms; b++) {
        const dx = positions[3 * b] - positions[3 * a];
        const dy = positions[3 * b + 1] - positions[3 * a + 1];
        const dz = positions[3 * b + 2] - positions[3 * a + 2];
        const d2 = dx * dx + dy * dy + dz * dz;
        if (d2 > 1e-10 && d2 < bestD2) {
          bestD2 = d2;
          bestI = a;
          bestJ = b;
        }
      }
    }
  }
  if (bestI < 0) return null;
  return { i: bestI, j: bestJ, distA: Math.sqrt(bestD2) };
}

/** Detect PS4^(3-) coordination tetrahedra (P = 15 surrounded by 4 S = 16 within 2.65 Å). */
export function detectPs4Tetrahedra(
  positions: Float32Array,
  atomicNumbers: ArrayLike<number>,
  natoms: number,
): number[][] {
  const pIndices: number[] = [];
  const sIndices: number[] = [];
  for (let i = 0; i < natoms; i++) {
    if (atomicNumbers[i] === 15) pIndices.push(i);
    else if (atomicNumbers[i] === 16) sIndices.push(i);
  }
  if (pIndices.length === 0 || sIndices.length < 4) return [];

  const out: number[][] = [];
  for (const p of pIndices) {
    const px = positions[3 * p], py = positions[3 * p + 1], pz = positions[3 * p + 2];
    const cands: { s: number; d2: number }[] = [];
    for (const s of sIndices) {
      const dx = positions[3 * s] - px;
      const dy = positions[3 * s + 1] - py;
      const dz = positions[3 * s + 2] - pz;
      const d2 = dx * dx + dy * dy + dz * dz;
      if (d2 > 0.25 && d2 <= 2.68 * 2.68) cands.push({ s, d2 });
    }
    if (cands.length >= 4) {
      cands.sort((a, b) => a.d2 - b.d2);
      out.push([cands[0].s, cands[1].s, cands[2].s, cands[3].s]);
    }
  }
  return out;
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
    positions,
    radii,
    natoms,
    minX,
    minY,
    minZ,
    cellSize,
    dimX,
    dimY,
    dimZ,
    cellStart,
    cellItems,
    maxRadius,
  };
}

/**
 * Spatial-hash ray-cast atom pick with exact ray-sphere intersection and
 * 5 CSS-px soft silhouette fallback.
 */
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

  // March ray through spatial hash bounding box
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
