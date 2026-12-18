/**
 * Scene & Signature Scientific Overlay Builders for Lupi Stage:
 * 1. LPT1 trajectories (preset_lptraj, inline_lptraj_b64, promoted local .lptraj):
 *    - ghost_diff, split_lockstep, active_only
 *    - <SimulationCell /> periodic triclinic/orthorhombic wireframe
 *    - <AtomHalos /> CALM gamma corona halos + 3D crystalline octahedral lock cages (gamma >= 2.50)
 *    - <VectorGlyphs /> p95 auto-scaled 3D T4 force-error cylinder+cone glyphs
 *    - <AtomTrails /> PKA / hopping-ion trajectory ribbons + pulsing #a94714 r_min collision chord (< 1.85 Å)
 *    - Li6PS5Cl (neb_barrier) translucent TEAL PS4^(3-) tetrahedra + 3D Barrier-Elevation Arch Tubes
 *      (FP64 58.5 meV AQUA arch vs supercell_100k_scale 0.0 meV APRICOT plank + CHGNet -4.64 meV sunken RUST trough)
 * 2. metal_unit_cell (Error Geometry): 2x2x2 FCC/BCC/AFM-B2 crystal sheared live by diag(1+d, 1-d, 1/(1-d^2))
 *    with 3D FP64 / DFT-r2SCAN vs FP32 sign-flipped stiffness vectors
 * 3. dimer (Dynamics Lab): 3D Ar2 Lennard-Jones pair + potential well chord & 3D U(r) curve
 * 4. redacted_invariant (Tier C zero-coordinate cloud run): concentric 3D r_min spheres around 1.75 Å ZBL core,
 *    3D Born stability ellipsoid (or red hyperboloid when born_min_eigen_gpa <= 0), and equatorial CALM gamma ring
 */

import type { SceneBounds, Vec3 } from './camera.ts';
import { vec3Cross, vec3Norm } from './camera.ts';
import {
  BOND_KIND_RADIUS_SCALE,
  BOND_KIND_STYLE_CODE,
  buildContactOcclusionTexture,
   buildSpatialAtomGrid,
  detectPs4Tetrahedra,
  findMinPairDistance,
  magnitudePercentile,
  perceiveBonds,
  type PerceivedBondGraph,
  type SpatialAtomGrid,
} from './chemistry.ts';
import { getElementSpec, parseFormulaElements, srgbToLinear } from './elements.ts';
import { sampleLpt1AtStep, type Lpt1Trajectory } from './lpt1.ts';
import { emptyRenderLayer, type RenderLayerData } from './glRenderer.ts';
import {
  PALETTE,
  type DimerScene,
  type HudCallout,
  type LupiStateProp,
  type MetalUnitCellScene,
  type RedactedInvariantScene,
  type SelectAtomPayload,
} from './types.ts';

const AQUA_LIN = srgbToLinear(PALETTE.AQUA);
const APRICOT_LIN = srgbToLinear(PALETTE.APRICOT);
const RUST_LIN = srgbToLinear(PALETTE.RUST);
const LIME_LIN = srgbToLinear(PALETTE.LIME);

export interface BuiltStageScene {
  primary: RenderLayerData;
  secondary: RenderLayerData | null; // populated when state.mode === 'split_lockstep'
  bounds: SceneBounds;
  callouts: HudCallout[];
  pickGridPrimary: SpatialAtomGrid | null;
  pickGridSecondary: SpatialAtomGrid | null;
  getAtomMeta: ((index: number) => SelectAtomPayload | null) | null;
}

class LayerBuilder {
  private atomsOp: number[] = [];
  private atomsGh: number[] = [];
  private bondsOp: number[] = [];
  private bondsTr: number[] = [];
  private halos: number[] = [];
  private glyphs: number[] = [];
  private ribbons: number[] = [];
  private meshOp: number[] = [];
  private meshTr: number[] = [];

  contact: RenderLayerData['contact'] = null;
  bondStubRadius = 0.14;
  bondStubReach = 2.9;
  junctionRadius = 0.45;

  pushAtomOpaque(
    x: number, y: number, z: number, r: number,
    linRgb: readonly [number, number, number],
    metal: number, rough: number, sss: number, atomIndex: number,
    emRgb: readonly [number, number, number], emInt: number, flags = 0,
  ): void {
    this.atomsOp.push(
      x, y, z, r,
      linRgb[0], linRgb[1], linRgb[2], 1.0,
      metal, rough, sss, atomIndex,
      emRgb[0] * emInt, emRgb[1] * emInt, emRgb[2] * emInt, flags,
    );
  }

  pushAtomGhost(
    x: number, y: number, z: number, r: number,
    linRgb: readonly [number, number, number],
    opacity = 0.28,
  ): void {
    this.atomsGh.push(
      x, y, z, r,
      linRgb[0], linRgb[1], linRgb[2], opacity,
      0.08, 0.25, 0.45, -1,
      0, 0, 0, 1.0,
    );
  }

  pushBond(
    ax: number, ay: number, az: number, rA: number,
    bx: number, by: number, bz: number, rB: number,
    linA: readonly [number, number, number],
    style: number,
    linB: readonly [number, number, number],
    opacity = 1.0,
    translucent = false,
  ): void {
    const arr = translucent ? this.bondsTr : this.bondsOp;
    arr.push(
      ax, ay, az, rA,
      bx, by, bz, rB,
      linA[0], linA[1], linA[2], style,
      linB[0], linB[1], linB[2], opacity,
    );
  }

  pushHalo(x: number, y: number, z: number, r: number, gamma: number, pulsePhase: number): void {
    this.halos.push(x, y, z, r, gamma, pulsePhase);
  }

  pushGlyph(
    ox: number, oy: number, oz: number, width: number,
    vx: number, vy: number, vz: number, magNorm: number,
  ): void {
    this.glyphs.push(ox, oy, oz, width, vx, vy, vz, magNorm);
  }

  pushRibbon(
    a: readonly [number, number, number],
    b: readonly [number, number, number],
    widthPx: number,
    dashPeriod: number,
    colA: readonly [number, number, number, number],
    colB?: readonly [number, number, number, number],
  ): void {
    const cb = colB ?? colA;
    this.ribbons.push(
      a[0], a[1], a[2], widthPx,
      b[0], b[1], b[2], dashPeriod,
      colA[0], colA[1], colA[2], colA[3],
      cb[0], cb[1], cb[2], cb[3],
    );
  }

  pushTriangle(
    p0: Vec3, p1: Vec3, p2: Vec3,
    normal: Vec3,
    rgba: readonly [number, number, number, number],
    translucent: boolean,
  ): void {
    const arr = translucent ? this.meshTr : this.meshOp;
    for (const p of [p0, p1, p2]) {
      arr.push(p[0], p[1], p[2], normal[0], normal[1], normal[2], rgba[0], rgba[1], rgba[2], rgba[3]);
    }
  }

  pushQuad(
    p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3,
    n0: Vec3, n1: Vec3, n2: Vec3, n3: Vec3,
    rgba: readonly [number, number, number, number],
    translucent: boolean,
  ): void {
    const arr = translucent ? this.meshTr : this.meshOp;
    const emit = (p: Vec3, n: Vec3) => {
      arr.push(p[0], p[1], p[2], n[0], n[1], n[2], rgba[0], rgba[1], rgba[2], rgba[3]);
    };
    emit(p0, n0); emit(p1, n1); emit(p2, n2);
    emit(p0, n0); emit(p2, n2); emit(p3, n3);
  }

  finish(): RenderLayerData {
    const base = emptyRenderLayer();
    const raw = [
      this.atomsOp,
      this.atomsGh,
      this.bondsOp,
      this.bondsTr,
      this.halos,
      this.glyphs,
      this.ribbons,
      this.meshOp,
      this.meshTr,
    ];
    const strides = [16, 16, 16, 16, 6, 8, 16, 10, 10];
    base.buffers = raw.map((a) => new Float32Array(a));
    base.counts = raw.map((a, idx) => a.length / strides[idx]);
    base.contact = this.contact;
    base.bondStubRadius = this.bondStubRadius;
    base.bondStubReach = this.bondStubReach;
    base.junctionRadius = this.junctionRadius;
    return base;
  }
}

// ─── 3D Geometric Overlay Helpers ────────────────────────────────────────

function addTriclinicCellWireframe(
  lb: LayerBuilder,
  cell: Float32Array,
  positions: Float32Array | null,
  nAtoms: number,
  rgba: readonly [number, number, number, number],
  widthPx = 1.65,
  dashPeriod = 0,
): Vec3[] | null {
  const a: Vec3 = [cell[0], cell[1], cell[2]];
  const b: Vec3 = [cell[3], cell[4], cell[5]];
  const c: Vec3 = [cell[6], cell[7], cell[8]];
  const la = Math.hypot(a[0], a[1], a[2]);
  const lbLen = Math.hypot(b[0], b[1], b[2]);
  const lc = Math.hypot(c[0], c[1], c[2]);
  if (la < 0.2 || lbLen < 0.2 || lc < 0.2) return null;

  const halfSum: Vec3 = [
    (a[0] + b[0] + c[0]) * 0.5,
    (a[1] + b[1] + c[1]) * 0.5,
    (a[2] + b[2] + c[2]) * 0.5,
  ];
  let origin: Vec3 = [0, 0, 0];
  if (positions && nAtoms > 0) {
    let cx = 0, cy = 0, cz = 0;
    for (let i = 0; i < nAtoms; i++) {
      cx += positions[3 * i];
      cy += positions[3 * i + 1];
      cz += positions[3 * i + 2];
    }
    cx /= nAtoms; cy /= nAtoms; cz /= nAtoms;
    const distToZero = Math.hypot(cx, cy, cz);
    const distToHalf = Math.hypot(cx - halfSum[0], cy - halfSum[1], cz - halfSum[2]);
    if (distToZero < distToHalf * 0.65) {
      origin = [-halfSum[0], -halfSum[1], -halfSum[2]];
    }
  }

  const corner = (ia: number, ib: number, ic: number): Vec3 => [
    origin[0] + a[0] * ia + b[0] * ib + c[0] * ic,
    origin[1] + a[1] * ia + b[1] * ib + c[1] * ic,
    origin[2] + a[2] * ia + b[2] * ib + c[2] * ic,
  ];

  const c000 = corner(0, 0, 0);
  const c100 = corner(1, 0, 0);
  const c010 = corner(0, 1, 0);
  const c001 = corner(0, 0, 1);
  const c110 = corner(1, 1, 0);
  const c101 = corner(1, 0, 1);
  const c011 = corner(0, 1, 1);
  const c111 = corner(1, 1, 1);

  const edges: [Vec3, Vec3][] = [
    [c000, c100], [c000, c010], [c000, c001],
    [c100, c110], [c100, c101],
    [c010, c110], [c010, c011],
    [c001, c101], [c001, c011],
    [c110, c111], [c101, c111], [c011, c111],
  ];
  for (const [p, q] of edges) {
    lb.pushRibbon(p, q, widthPx, dashPeriod, rgba);
  }
  return [c000, c100, c010, c001, c110, c101, c011, c111];
}

/** 3D crystalline octahedral lock cage when CALM gamma >= 2.50. */
function addCrystallineLockCage(
  lb: LayerBuilder,
  cx: number, cy: number, cz: number,
  r: number,
): void {
  const s = r * 1.72;
  const px: Vec3 = [cx + s, cy, cz];
  const nx: Vec3 = [cx - s, cy, cz];
  const py: Vec3 = [cx, cy + s, cz];
  const ny: Vec3 = [cx, cy - s, cz];
  const pz: Vec3 = [cx, cy, cz + s];
  const nz: Vec3 = [cx, cy, cz - s];
  const col: [number, number, number, number] = [0.92, 0.36, 0.12, 0.92];
  const edges: [Vec3, Vec3][] = [
    [py, px], [py, nx], [py, pz], [py, nz],
    [ny, px], [ny, nx], [ny, pz], [ny, nz],
    [px, pz], [pz, nx], [nx, nz], [nz, px],
  ];
  for (const [a, b] of edges) lb.pushRibbon(a, b, 1.8, 0, col);
}

/** Translucent TEAL PS4^(3-) coordination tetrahedron + edges. */
function addTetrahedronOverlay(
  lb: LayerBuilder,
  pts: [Vec3, Vec3, Vec3, Vec3],
  faceRgba: readonly [number, number, number, number],
  edgeRgba: readonly [number, number, number, number],
): void {
  const cx = (pts[0][0] + pts[1][0] + pts[2][0] + pts[3][0]) * 0.25;
  const cy = (pts[0][1] + pts[1][1] + pts[2][1] + pts[3][1]) * 0.25;
  const cz = (pts[0][2] + pts[1][2] + pts[2][2] + pts[3][2]) * 0.25;

  const faces: [number, number, number][] = [
    [0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3],
  ];
  for (const [i0, i1, i2] of faces) {
    const p0 = pts[i0], p1 = pts[i1], p2 = pts[i2];
    const e1: Vec3 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
    const e2: Vec3 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
    let n = vec3Norm(vec3Cross(e1, e2));
    const mx = (p0[0] + p1[0] + p2[0]) / 3 - cx;
    const my = (p0[1] + p1[1] + p2[1]) / 3 - cy;
    const mz = (p0[2] + p1[2] + p2[2]) / 3 - cz;
    if (n[0] * mx + n[1] * my + n[2] * mz >= 0) {
      lb.pushTriangle(p0, p1, p2, n, faceRgba, true);
    } else {
      n = [-n[0], -n[1], -n[2]];
      lb.pushTriangle(p0, p2, p1, n, faceRgba, true);
    }
  }
  const edges: [number, number][] = [[0, 1], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]];
  for (const [a, b] of edges) {
    lb.pushRibbon(pts[a], pts[b], 1.5, 0, edgeRgba);
  }
}

/** Sweep a smooth 3D circular tube along a polyline. */
function addCurveTube(
  lb: LayerBuilder,
  pts: readonly Vec3[],
  radius: number,
  rgbaFn: (u: number) => readonly [number, number, number, number],
  translucent = false,
  closed = false,
  sides = 10,
): void {
  const m = pts.length;
  if (m < 2) return;

  const rings: { p: Vec3; n: Vec3 }[][] = [];
  let prevNormal: Vec3 = [0, 1, 0];

  for (let i = 0; i < m; i++) {
    const pPrev = pts[i === 0 ? (closed ? m - 1 : 0) : i - 1];
    const pNext = pts[i === m - 1 ? (closed ? 0 : m - 1) : i + 1];
    const tan = vec3Norm([pNext[0] - pPrev[0], pNext[1] - pPrev[1], pNext[2] - pPrev[2]]);
    let ref = prevNormal;
    if (Math.abs(tan[0] * ref[0] + tan[1] * ref[1] + tan[2] * ref[2]) > 0.94) {
      ref = Math.abs(tan[1]) < 0.9 ? [0, 1, 0] : [1, 0, 0];
    }
    const binorm = vec3Norm(vec3Cross(tan, ref));
    const norm = vec3Norm(vec3Cross(binorm, tan));
    prevNormal = norm;

    const ring: { p: Vec3; n: Vec3 }[] = [];
    for (let s = 0; s < sides; s++) {
      const ang = (s / sides) * Math.PI * 2;
      const ca = Math.cos(ang), sa = Math.sin(ang);
      const nx = norm[0] * ca + binorm[0] * sa;
      const ny = norm[1] * ca + binorm[1] * sa;
      const nz = norm[2] * ca + binorm[2] * sa;
      ring.push({
        p: [pts[i][0] + nx * radius, pts[i][1] + ny * radius, pts[i][2] + nz * radius],
        n: [nx, ny, nz],
      });
    }
    rings.push(ring);
  }

  const segCount = closed ? m : m - 1;
  for (let i = 0; i < segCount; i++) {
    const r0 = rings[i];
    const r1 = rings[(i + 1) % m];
    const rgba = rgbaFn(i / Math.max(1, segCount));
    for (let s = 0; s < sides; s++) {
      const sn = (s + 1) % sides;
      lb.pushQuad(
        r0[s].p, r0[sn].p, r1[sn].p, r1[s].p,
        r0[s].n, r0[sn].n, r1[sn].n, r1[s].n,
        rgba,
        translucent,
      );
    }
  }
}

/** Smooth 3D sphere or ellipsoid (translucent glass surface + optional wireframe rings). */
function addEllipsoidShell(
  lb: LayerBuilder,
  center: Vec3,
  rx: number, ry: number, rz: number,
  surfaceRgba: readonly [number, number, number, number] | null,
  wireRgba: readonly [number, number, number, number] | null,
  latSegs = 18,
  lonSegs = 28,
  wireWidthPx = 1.4,
  wireDash = 0,
): void {
  if (surfaceRgba) {
    const grid: { p: Vec3; n: Vec3 }[][] = [];
    for (let i = 0; i <= latSegs; i++) {
      const theta = (i / latSegs) * Math.PI;
      const st = Math.sin(theta), ct = Math.cos(theta);
      const row: { p: Vec3; n: Vec3 }[] = [];
      for (let j = 0; j <= lonSegs; j++) {
        const phi = (j / lonSegs) * Math.PI * 2;
        const cp = Math.cos(phi), sp = Math.sin(phi);
        const ux = st * cp, uy = ct, uz = st * sp;
        const n = vec3Norm([ux / Math.max(1e-3, rx), uy / Math.max(1e-3, ry), uz / Math.max(1e-3, rz)]);
        row.push({
          p: [center[0] + ux * rx, center[1] + uy * ry, center[2] + uz * rz],
          n,
        });
      }
      grid.push(row);
    }
    for (let i = 0; i < latSegs; i++) {
      for (let j = 0; j < lonSegs; j++) {
        const a = grid[i][j], b = grid[i + 1][j], c = grid[i + 1][j + 1], d = grid[i][j + 1];
        lb.pushQuad(a.p, b.p, c.p, d.p, a.n, b.n, c.n, d.n, surfaceRgba, surfaceRgba[3] < 0.99);
      }
    }
  }

  if (wireRgba) {
    // 5 latitude rings + 8 longitude meridians for clean scientific geodesic read
    const latAngles = [-0.66, -0.33, 0, 0.33, 0.66];
    for (const latFrac of latAngles) {
      const theta = (0.5 + latFrac * 0.5) * Math.PI;
      const st = Math.sin(theta), ct = Math.cos(theta);
      let prev: Vec3 | null = null;
      for (let j = 0; j <= lonSegs; j++) {
        const phi = (j / lonSegs) * Math.PI * 2;
        const cur: Vec3 = [
          center[0] + st * Math.cos(phi) * rx,
          center[1] + ct * ry,
          center[2] + st * Math.sin(phi) * rz,
        ];
        if (prev) lb.pushRibbon(prev, cur, wireWidthPx, wireDash, wireRgba);
        prev = cur;
      }
    }
    const meridians = 8;
    for (let m = 0; m < meridians; m++) {
      const phi = (m / meridians) * Math.PI * 2;
      const cp = Math.cos(phi), sp = Math.sin(phi);
      let prev: Vec3 | null = null;
      for (let i = 0; i <= latSegs; i++) {
        const theta = (i / latSegs) * Math.PI;
        const st = Math.sin(theta), ct = Math.cos(theta);
        const cur: Vec3 = [center[0] + st * cp * rx, center[1] + ct * ry, center[2] + st * sp * rz];
        if (prev) lb.pushRibbon(prev, cur, wireWidthPx, wireDash, wireRgba);
        prev = cur;
      }
    }
  }
}

/** 3D single-sheeted red hyperboloid of Born mechanical instability (born_min_eigen_gpa <= 0). */
function addBornInstabilityHyperboloid(
  lb: LayerBuilder,
  center: Vec3,
  throatR: number,
  halfHeight: number,
): void {
  const zSegs = 16;
  const rSegs = 28;
  const flare = 0.85;
  const surfCol: [number, number, number, number] = [0.78, 0.24, 0.08, 0.28];
  const wireCol: [number, number, number, number] = [1.0, 0.52, 0.26, 0.82];

  const grid: { p: Vec3; n: Vec3 }[][] = [];
  for (let i = 0; i <= zSegs; i++) {
    const v = (i / zSegs) * 2 - 1; // [-1, 1]
    const y = v * halfHeight;
    const rad = Math.sqrt(throatR * throatR + (y * flare) * (y * flare));
    const row: { p: Vec3; n: Vec3 }[] = [];
    for (let j = 0; j <= rSegs; j++) {
      const phi = (j / rSegs) * Math.PI * 2;
      const cp = Math.cos(phi), sp = Math.sin(phi);
      const x = rad * cp;
      const z = rad * sp;
      const n = vec3Norm([x, -y * flare * flare, z]);
      row.push({ p: [center[0] + x, center[1] + y, center[2] + z], n });
    }
    grid.push(row);
  }
  for (let i = 0; i < zSegs; i++) {
    for (let j = 0; j < rSegs; j++) {
      const a = grid[i][j], b = grid[i + 1][j], c = grid[i + 1][j + 1], d = grid[i][j + 1];
      lb.pushQuad(a.p, b.p, c.p, d.p, a.n, b.n, c.n, d.n, surfCol, true);
    }
  }
  // Straight doubly-ruled generator lines on the hyperboloid!
  for (let k = 0; k < 12; k++) {
    const phi0 = (k / 12) * Math.PI * 2;
    const twist = Math.atan((halfHeight * flare) / throatR) * 2;
    const pTop: Vec3 = [
      center[0] + Math.sqrt(throatR * throatR + (halfHeight * flare) ** 2) * Math.cos(phi0 + twist * 0.5),
      center[1] + halfHeight,
      center[2] + Math.sqrt(throatR * throatR + (halfHeight * flare) ** 2) * Math.sin(phi0 + twist * 0.5),
    ];
    const pBot: Vec3 = [
      center[0] + Math.sqrt(throatR * throatR + (halfHeight * flare) ** 2) * Math.cos(phi0 - twist * 0.5),
      center[1] - halfHeight,
      center[2] + Math.sqrt(throatR * throatR + (halfHeight * flare) ** 2) * Math.sin(phi0 - twist * 0.5),
    ];
    lb.pushRibbon(pBot, pTop, 1.5, 0, wireCol);
  }
}

function computePositionsBounds(
  positionsList: Float32Array[],
  extraPoints: Vec3[],
  atomPadRadius = 0.65,
): SceneBounds {
  let minX = Infinity, minY = Infinity, minZ = Infinity;
  let maxX = -Infinity, maxY = -Infinity, maxZ = -Infinity;
  for (const pos of positionsList) {
    for (let i = 0; i < pos.length; i += 3) {
      const x = pos[i], y = pos[i + 1], z = pos[i + 2];
      if (!Number.isFinite(x + y + z)) continue;
      if (x < minX) minX = x; if (x > maxX) maxX = x;
      if (y < minY) minY = y; if (y > maxY) maxY = y;
      if (z < minZ) minZ = z; if (z > maxZ) maxZ = z;
    }
  }
  for (const p of extraPoints) {
    if (p[0] < minX) minX = p[0]; if (p[0] > maxX) maxX = p[0];
    if (p[1] < minY) minY = p[1]; if (p[1] > maxY) maxY = p[1];
    if (p[2] < minZ) minZ = p[2]; if (p[2] > maxZ) maxZ = p[2];
  }
  if (!Number.isFinite(minX)) {
    return { min: [-3, -3, -3], max: [3, 3, 3], atomPadRadius };
  }
  return {
    min: [minX, minY, minZ],
    max: [maxX, maxY, maxZ],
    atomPadRadius,
  };
}

// ─── 1. LPT1 Trajectory Builder (preset_lptraj, inline_lptraj_b64, dropped .lptraj) ───

function findTopMovingAtoms(traj: Lpt1Trajectory, maxTracked = 6): number[] {
  const branch = traj.active.length > 1 ? traj.active : traj.passive;
  if (branch.length < 2 || traj.nAtoms === 0) return [];
  const first = branch[0].pos;
  const travel = new Float32Array(traj.nAtoms);
  for (let k = 1; k < branch.length; k++) {
    const pos = branch[k].pos;
    for (let i = 0; i < traj.nAtoms; i++) {
      const d = Math.hypot(
        pos[3 * i] - first[3 * i],
        pos[3 * i + 1] - first[3 * i + 1],
        pos[3 * i + 2] - first[3 * i + 2],
      );
      if (d > travel[i]) travel[i] = d;
    }
  }
  const scored: { i: number; d: number }[] = [];
  for (let i = 0; i < traj.nAtoms; i++) {
    if (travel[i] > 0.12) scored.push({ i, d: travel[i] });
  }
  scored.sort((a, b) => b.d - a.d);
  return scored.slice(0, maxTracked).map((s) => s.i);
}

function addBranchBonds(
  lb: LayerBuilder,
  positions: Float32Array,
  atomicNumbers: Uint8Array,
  bonds: PerceivedBondGraph,
  baseRadius = 0.135,
): void {
  for (let k = 0; k < bonds.count; k++) {
    const a = bonds.pairs[2 * k];
    const b = bonds.pairs[2 * k + 1];
    const kind = bonds.kinds[k];
    const r = baseRadius * (BOND_KIND_RADIUS_SCALE[kind] ?? 1.0);
    const style = BOND_KIND_STYLE_CODE[kind] ?? 3.0;
    const specA = getElementSpec(atomicNumbers[a]);
    const specB = getElementSpec(atomicNumbers[b]);
    lb.pushBond(
      positions[3 * a], positions[3 * a + 1], positions[3 * a + 2], r,
      positions[3 * b], positions[3 * b + 1], positions[3 * b + 2], r,
      specA.linear, style, specB.linear, 1.0, false,
    );
  }
}

function addAtomTrailsForBranch(
  lb: LayerBuilder,
  branch: Lpt1Trajectory['active'],
  atomicNumbers: Uint8Array,
  trackedIndices: number[],
  currentPos: Float32Array,
  step: number,
): void {
  if (branch.length < 2 || trackedIndices.length === 0) return;
  for (const idx of trackedIndices) {
    const spec = getElementSpec(atomicNumbers[idx]);
    const pts: Vec3[] = [];
    for (const kf of branch) {
      if (kf.step <= step) {
        pts.push([kf.pos[3 * idx], kf.pos[3 * idx + 1], kf.pos[3 * idx + 2]]);
      }
    }
    pts.push([currentPos[3 * idx], currentPos[3 * idx + 1], currentPos[3 * idx + 2]]);
    if (pts.length < 2) continue;

    for (let s = 0; s < pts.length - 1; s++) {
      const p0 = pts[s], p1 = pts[s + 1];
      const segLen = Math.hypot(p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]);
      if (segLen < 1e-4 || segLen > 6.5) continue; // skip PBC jump discontinuities
      const t0 = s / Math.max(1, pts.length - 1);
      const t1 = (s + 1) / Math.max(1, pts.length - 1);
      const col0: [number, number, number, number] = [spec.srgb[0], spec.srgb[1], spec.srgb[2], 0.14 + 0.78 * t0];
      const col1: [number, number, number, number] = [spec.srgb[0], spec.srgb[1], spec.srgb[2], 0.14 + 0.78 * t1];
      lb.pushRibbon(p0, p1, 2.6, 0, col0, col1);
    }
  }
}

function addNebBarrierArchOverlays(
  lb: LayerBuilder,
  traj: Lpt1Trajectory,
  activePos: Float32Array,
  state: LupiStateProp,
  callouts: HudCallout[],
  pane: 'both' | 'left' | 'right',
  drawActiveArch: boolean,
  drawFailureCurves: boolean,
  extraBoundsPts: Vec3[],
): void {
  // 1. Translucent TEAL PS4^(3-) coordination tetrahedra
  const tetras = detectPs4Tetrahedra(activePos, traj.atomicNumbers, traj.nAtoms);
  for (const [s0, s1, s2, s3] of tetras) {
    const pt = (idx: number): Vec3 => [activePos[3 * idx], activePos[3 * idx + 1], activePos[3 * idx + 2]];
    addTetrahedronOverlay(
      lb,
      [pt(s0), pt(s1), pt(s2), pt(s3)],
      [0.035, 0.416, 0.369, 0.24], // TEAL #096a5e translucent
      [0.475, 0.902, 0.761, 0.62], // AQUA #79e6c2 edges
    );
  }

  // 2. Identify Li+ saddle migration endpoints (either highest-travel Li atom across active keyframes or central span)
  const branch = traj.active.length >= 2 ? traj.active : traj.passive;
  let startPt: Vec3 = [-1.8, 0, 0];
  let endPt: Vec3 = [1.8, 0, 0];
  let foundHop = false;

  if (branch.length >= 2) {
    let bestLi = -1;
    let bestDist = 0;
    const kfStart = branch[0].pos;
    const kfEnd = branch[branch.length - 1].pos;
    for (let i = 0; i < traj.nAtoms; i++) {
      const isLi = traj.atomicNumbers[i] === 3;
      const d = Math.hypot(
        kfEnd[3 * i] - kfStart[3 * i],
        kfEnd[3 * i + 1] - kfStart[3 * i + 1],
        kfEnd[3 * i + 2] - kfStart[3 * i + 2],
      );
      const score = isLi ? d * 2.5 : d;
      if (score > bestDist && d > 0.2 && d < 8.5) {
        bestDist = score;
        bestLi = i;
      }
    }
    if (bestLi >= 0) {
      startPt = [kfStart[3 * bestLi], kfStart[3 * bestLi + 1], kfStart[3 * bestLi + 2]];
      endPt = [kfEnd[3 * bestLi], kfEnd[3 * bestLi + 1], kfEnd[3 * bestLi + 2]];
      foundHop = true;
    }
  }

  if (!foundHop && traj.nAtoms > 0) {
    let cx = 0, cy = 0, cz = 0;
    for (let i = 0; i < traj.nAtoms; i++) {
      cx += activePos[3 * i]; cy += activePos[3 * i + 1]; cz += activePos[3 * i + 2];
    }
    cx /= traj.nAtoms; cy /= traj.nAtoms; cz /= traj.nAtoms;
    startPt = [cx - 1.85, cy + 0.4, cz];
    endPt = [cx + 1.85, cy + 0.4, cz];
  }

  // Build local arch vertical direction (+Y or orthogonal to hop chord)
  const chord: Vec3 = [endPt[0] - startPt[0], endPt[1] - startPt[1], endPt[2] - startPt[2]];
  const chordLen = Math.max(1.2, Math.hypot(chord[0], chord[1], chord[2]));
  const chordDir = vec3Norm(chord);
  const rawUp: Vec3 = Math.abs(chordDir[1]) < 0.88 ? [0, 1, 0] : [0, 0, 1];
  const side = vec3Norm(vec3Cross(chordDir, rawUp));
  const archUp = vec3Norm(vec3Cross(side, chordDir));

  // Offset the barrier arch slightly above the hopping channel so both atoms & arch read cleanly
  const baseLift = 0.65;
  const archPeakA = Math.min(2.4, Math.max(1.15, chordLen * 0.46)); // +58.5 meV visual elevation
  const sinkTroughA = -archPeakA * (4.64 / 58.5) * 2.4; // -4.64 meV visibly sunken CHGNet trough
  const samples = 24;

  const buildArchCurve = (peakHeight: number, lateralShift: number): Vec3[] => {
    const pts: Vec3[] = [];
    for (let s = 0; s <= samples; s++) {
      const u = s / samples;
      const bell = Math.pow(Math.sin(Math.PI * u), 2);
      const elev = baseLift + peakHeight * bell;
      const p: Vec3 = [
        startPt[0] + chord[0] * u + archUp[0] * elev + side[0] * lateralShift,
        startPt[1] + chord[1] * u + archUp[1] * elev + side[1] * lateralShift,
        startPt[2] + chord[2] * u + archUp[2] * elev + side[2] * lateralShift,
      ];
      pts.push(p);
    }
    return pts;
  };

  // Endpoint anchor posts
  const baseStart: Vec3 = [
    startPt[0] + archUp[0] * baseLift,
    startPt[1] + archUp[1] * baseLift,
    startPt[2] + archUp[2] * baseLift,
  ];
  const baseEnd: Vec3 = [
    endPt[0] + archUp[0] * baseLift,
    endPt[1] + archUp[1] * baseLift,
    endPt[2] + archUp[2] * baseLift,
  ];
  lb.pushRibbon(startPt, baseStart, 1.5, 0.18, [0.475, 0.902, 0.761, 0.55]);
  lb.pushRibbon(endPt, baseEnd, 1.5, 0.18, [0.475, 0.902, 0.761, 0.55]);

  if (drawActiveArch) {
    const fp64Curve = buildArchCurve(archPeakA, 0);
    addCurveTube(lb, fp64Curve, 0.085, () => [0.475, 0.902, 0.761, 1.0], false);
    const apex = fp64Curve[Math.floor(samples / 2)];
    extraBoundsPts.push(apex);
    callouts.push({
      world: apex,
      text: 'FP64 Saddle +58.5 meV',
      tone: 'aqua',
      pane,
    });
  }

  if (drawFailureCurves) {
    if (state.supercell_100k_scale) {
      // Dead-flat 0.0 meV APRICOT plank (100k-atom FP32 totalizer erasure!)
      const plankCurve = buildArchCurve(0.0, 0.14);
      addCurveTube(lb, plankCurve, 0.082, () => [1.0, 0.694, 0.435, 1.0], false);
      const midPlank = plankCurve[Math.floor(samples / 2)];
      extraBoundsPts.push(midPlank);
      callouts.push({
        world: midPlank,
        text: '100k FP32 0.0 meV (Erased)',
        tone: 'apricot',
        pane,
      });
    }
    // CHGNet -4.64 meV sunken RUST trough
    const chgnetCurve = buildArchCurve(sinkTroughA, -0.14);
    addCurveTube(lb, chgnetCurve, 0.072, () => [0.78, 0.28, 0.09, 1.0], false);
    const trough = chgnetCurve[Math.floor(samples / 2)];
    extraBoundsPts.push(trough);
    callouts.push({
      world: trough,
      text: 'CHGNet −4.64 meV',
      tone: 'rust',
      pane,
    });
  }
}

export function buildLpt1StageScene(
  traj: Lpt1Trajectory,
  problemProfile: string | undefined,
  state: LupiStateProp,
): BuiltStageScene {
  const sample = sampleLpt1AtStep(traj, state.step);
  const n = sample.nAtoms;
  const callouts: HudCallout[] = [];
  const extraBoundsPts: Vec3[] = [];
  const prof = (problemProfile || '').toLowerCase();
  const isNebBarrier =
    prof.includes('neb') ||
    prof.includes('barrier') ||
    prof.includes('argyrodite') ||
    prof.includes('li6ps5cl');

  const activeBonds = perceiveBonds(sample.atomicNumbers, sample.activePos, n);
  const activeContact = buildContactOcclusionTexture(sample.activePos, sample.atomicNumbers, n);

  const trackedTrails = state.show_trails ? findTopMovingAtoms(traj, 6) : [];
  if (state.show_trails && state.selected_atom !== null && state.selected_atom >= 0 && state.selected_atom < n) {
    if (!trackedTrails.includes(state.selected_atom)) trackedTrails.push(state.selected_atom);
  }

  const ptxFlag = state.ptx_spotlight ? 2.0 : 0.0;
  const pulsePhase = (state.step % 20) / 20;

  const populateActiveLayer = (lb: LayerBuilder, includeGhostDiff: boolean, paneTag: 'both' | 'right') => {
    lb.contact = activeContact;
    for (let i = 0; i < n; i++) {
      const z = sample.atomicNumbers[i];
      const spec = getElementSpec(z);
      const ax = sample.activePos[3 * i];
      const ay = sample.activePos[3 * i + 1];
      const az = sample.activePos[3 * i + 2];
      lb.pushAtomOpaque(
        ax, ay, az, spec.displayRadius,
        spec.linear,
        spec.metalness, spec.roughness, spec.subsurface, i,
        spec.emission, spec.emissionIntensity, ptxFlag,
      );

      if (includeGhostDiff && sample.hasPassive) {
        const px = sample.passivePos[3 * i];
        const py = sample.passivePos[3 * i + 1];
        const pz = sample.passivePos[3 * i + 2];
        lb.pushAtomGhost(px, py, pz, spec.displayRadius * 0.96, APRICOT_LIN, 0.28);

        if (sample.dispMag[i] > 0.025 && sample.dispMag[i] < 9.0) {
          // Tapered AQUA -> APRICOT -> RUST displacement filament (style = 4.0)
          lb.pushBond(
            px, py, pz, 0.042,
            ax, ay, az, 0.105,
            AQUA_LIN, 4.0, RUST_LIN, 0.92, true,
          );
        }
      }

      if (state.show_calm_halos) {
        const gamma = sample.hasCalm ? sample.calmGamma[i] : 0;
        if (gamma > 0.02) {
          lb.pushHalo(ax, ay, az, spec.displayRadius, gamma, pulsePhase);
          if (gamma >= 2.50) {
            addCrystallineLockCage(lb, ax, ay, az, spec.displayRadius);
          }
        }
      }
    }

    addBranchBonds(lb, sample.activePos, sample.atomicNumbers, activeBonds);

    if (state.show_unit_cell) {
      const cellCorners = addTriclinicCellWireframe(
        lb,
        sample.activeCell,
        sample.activePos,
        n,
        [0.475, 0.902, 0.761, 0.48], // #79e6c2 / #538080
        1.55,
      );
      if (cellCorners) extraBoundsPts.push(...cellCorners);
    }

    if (state.show_t4_vectors && sample.hasT4) {
      const p95 = magnitudePercentile(sample.t4Mag, 0.95);
      if (p95 > 1e-7) {
        const targetLen = 1.45;
        const scale = targetLen / p95;
        const maxLen = targetLen * 2.8;
        for (let i = 0; i < n; i++) {
          const mag = sample.t4Mag[i];
          if (mag <= p95 * 0.06) continue;
          const drawLen = Math.min(mag * scale, maxLen);
          const inv = drawLen / mag;
          const rAtom = getElementSpec(sample.atomicNumbers[i]).displayRadius;
          const dirX = sample.t4Df[3 * i] / mag;
          const dirY = sample.t4Df[3 * i + 1] / mag;
          const dirZ = sample.t4Df[3 * i + 2] / mag;
          lb.pushGlyph(
            sample.activePos[3 * i] + dirX * (rAtom * 0.55),
            sample.activePos[3 * i + 1] + dirY * (rAtom * 0.55),
            sample.activePos[3 * i + 2] + dirZ * (rAtom * 0.55),
            0.14,
            sample.t4Df[3 * i] * inv,
            sample.t4Df[3 * i + 1] * inv,
            sample.t4Df[3 * i + 2] * inv,
            Math.min(1.0, mag / p95),
          );
        }
      }
    }

    if (state.show_trails && trackedTrails.length > 0) {
      const activeBranch = traj.active.length > 0 ? traj.active : traj.passive;
      addAtomTrailsForBranch(lb, activeBranch, sample.atomicNumbers, trackedTrails, sample.activePos, state.step);
    }

    // Check minimum pair distance r_min (< 1.85 Å collision chord!)
    const checkPos = includeGhostDiff && sample.hasPassive ? sample.passivePos : sample.activePos;
    const minActive = findMinPairDistance(sample.activePos, n);
    const minCheck = includeGhostDiff && sample.hasPassive ? findMinPairDistance(checkPos, n) : minActive;
    const chosen =
      minCheck && minActive
        ? (minCheck.distA <= minActive.distA ? { res: minCheck, pos: checkPos } : { res: minActive, pos: sample.activePos })
        : minCheck
          ? { res: minCheck, pos: checkPos }
          : minActive
            ? { res: minActive, pos: sample.activePos }
            : null;

    if (chosen && chosen.res.distA < 1.85) {
      const { i, j, distA } = chosen.res;
      const pA: Vec3 = [chosen.pos[3 * i], chosen.pos[3 * i + 1], chosen.pos[3 * i + 2]];
      const pB: Vec3 = [chosen.pos[3 * j], chosen.pos[3 * j + 1], chosen.pos[3 * j + 2]];
      lb.pushRibbon(pA, pB, 3.6, 0, [0.92, 0.30, 0.09, 0.96]); // pulsing #a94714 collision chord
      callouts.push({
        world: [(pA[0] + pB[0]) * 0.5, (pA[1] + pB[1]) * 0.5, (pA[2] + pB[2]) * 0.5],
        text: `r_min = ${distA.toFixed(2)} Å`,
        tone: 'rust',
        pane: paneTag,
      });
    }

    if (isNebBarrier) {
      addNebBarrierArchOverlays(
        lb,
        traj,
        sample.activePos,
        state,
        callouts,
        paneTag,
        true,
        paneTag === 'both',
        extraBoundsPts,
      );
    }
  };

  const primaryBuilder = new LayerBuilder();
  let secondaryData: RenderLayerData | null = null;
  let pickGridSecondary: SpatialAtomGrid | null = null;

  if (state.mode === 'split_lockstep') {
    // Right viewport: WITH LUPINE (ACTIVE)
    populateActiveLayer(primaryBuilder, false, 'right');

    // Left viewport: BASELINE (PASSIVE)
    const passiveBuilder = new LayerBuilder();
    const passiveBonds = perceiveBonds(sample.atomicNumbers, sample.passivePos, n);
    passiveBuilder.contact = buildContactOcclusionTexture(sample.passivePos, sample.atomicNumbers, n);

    for (let i = 0; i < n; i++) {
      const spec = getElementSpec(sample.atomicNumbers[i]);
      passiveBuilder.pushAtomOpaque(
        sample.passivePos[3 * i],
        sample.passivePos[3 * i + 1],
        sample.passivePos[3 * i + 2],
        spec.displayRadius,
        spec.linear,
        spec.metalness, spec.roughness, spec.subsurface, i,
        spec.emission, spec.emissionIntensity, 0,
      );
    }
    addBranchBonds(passiveBuilder, sample.passivePos, sample.atomicNumbers, passiveBonds);

    if (state.show_unit_cell) {
      addTriclinicCellWireframe(
        passiveBuilder,
        sample.passiveCell,
        sample.passivePos,
        n,
        [0.325, 0.502, 0.502, 0.52], // #538080
        1.55,
      );
    }

    if (state.show_trails && trackedTrails.length > 0) {
      const passiveBranch = traj.passive.length > 0 ? traj.passive : traj.active;
      addAtomTrailsForBranch(passiveBuilder, passiveBranch, sample.atomicNumbers, trackedTrails, sample.passivePos, state.step);
    }

    const minPassive = findMinPairDistance(sample.passivePos, n);
    if (minPassive && minPassive.distA < 1.85) {
      const { i, j, distA } = minPassive;
      const pA: Vec3 = [sample.passivePos[3 * i], sample.passivePos[3 * i + 1], sample.passivePos[3 * i + 2]];
      const pB: Vec3 = [sample.passivePos[3 * j], sample.passivePos[3 * j + 1], sample.passivePos[3 * j + 2]];
      passiveBuilder.pushRibbon(pA, pB, 3.6, 0, [0.92, 0.30, 0.09, 0.96]);
      callouts.push({
        world: [(pA[0] + pB[0]) * 0.5, (pA[1] + pB[1]) * 0.5, (pA[2] + pB[2]) * 0.5],
        text: `r_min = ${distA.toFixed(2)} Å`,
        tone: 'rust',
        pane: 'left',
      });
    }

    if (isNebBarrier) {
      addNebBarrierArchOverlays(
        passiveBuilder,
        traj,
        sample.passivePos,
        state,
        callouts,
        'left',
        false,
        true,
        extraBoundsPts,
      );
    }

    secondaryData = passiveBuilder.finish();
    pickGridSecondary = buildSpatialAtomGrid(sample.passivePos, sample.atomicNumbers, n);
  } else {
    populateActiveLayer(primaryBuilder, state.mode === 'ghost_diff', 'both');
  }

  // Bounds computed from anchor pos0 + extra overlay apexes so camera never jitters during playback
  const bounds = computePositionsBounds([traj.pos0], extraBoundsPts, 0.72);
  const pickGridPrimary = buildSpatialAtomGrid(sample.activePos, sample.atomicNumbers, n);

  const getAtomMeta = (index: number): SelectAtomPayload | null => {
    if (index < 0 || index >= n) return null;
    const z = sample.atomicNumbers[index];
    const spec = getElementSpec(z);
    return {
      index,
      atomic_number: z,
      symbol: spec.symbol,
      disp_a: Number(sample.dispMag[index].toFixed(5)),
      t4_df_ev_a: Number(sample.t4Mag[index].toFixed(6)),
      calm_gamma: Number((sample.hasCalm ? sample.calmGamma[index] : state.calm_gamma).toFixed(4)),
    };
  };

  return {
    primary: primaryBuilder.finish(),
    secondary: secondaryData,
    bounds,
    callouts,
    pickGridPrimary,
    pickGridSecondary,
    getAtomMeta,
  };
}

// ─── 2. Metal Unit Cell Builder (Error Geometry 2x2x2 Sheared Crystal) ──────

export function buildMetalUnitCellScene(
  scene: MetalUnitCellScene,
  state: LupiStateProp,
): BuiltStageScene {
  const a0 = Number.isFinite(scene.a0_angstrom) && scene.a0_angstrom > 1.2 ? scene.a0_angstrom : 3.60;
  const struct = (scene.structure || 'fcc').toLowerCase();
  const species = parseFormulaElements(scene.symbol, scene.atomic_number || 26);

  // Fractional basis sites in one unit cell
  let basis: { fx: number; fy: number; fz: number; sub: number }[];
  if (struct.includes('bcc') || struct.includes('b2') || scene.is_afm_b2) {
    basis = [
      { fx: 0, fy: 0, fz: 0, sub: 0 },
      { fx: 0.5, fy: 0.5, fz: 0.5, sub: 1 },
    ];
  } else if (struct.includes('dia')) {
    basis = [
      { fx: 0, fy: 0, fz: 0, sub: 0 },
      { fx: 0, fy: 0.5, fz: 0.5, sub: 0 },
      { fx: 0.5, fy: 0, fz: 0.5, sub: 0 },
      { fx: 0.5, fy: 0.5, fz: 0, sub: 0 },
      { fx: 0.25, fy: 0.25, fz: 0.25, sub: 1 },
      { fx: 0.25, fy: 0.75, fz: 0.75, sub: 1 },
      { fx: 0.75, fy: 0.25, fz: 0.75, sub: 1 },
      { fx: 0.75, fy: 0.75, fz: 0.25, sub: 1 },
    ];
  } else {
    // FCC / rocksalt / L1_0
    basis = [
      { fx: 0, fy: 0, fz: 0, sub: 0 },
      { fx: 0, fy: 0.5, fz: 0.5, sub: 1 },
      { fx: 0.5, fy: 0, fz: 0.5, sub: 1 },
      { fx: 0.5, fy: 0.5, fz: 0, sub: 0 },
    ];
  }

  // Build deduplicated symmetric 2x2x2 supercell (including boundary faces u,v,w in [0..2])
  const rawSites: { x: number; y: number; z: number; zElem: number; sub: number }[] = [];
  const halfBox = a0; // 2 * a0 * 0.5 = a0, so crystal spans [-a0, +a0]^3
  for (let ix = 0; ix <= 2; ix++) {
    for (let iy = 0; iy <= 2; iy++) {
      for (let iz = 0; iz <= 2; iz++) {
        for (const site of basis) {
          const gx = ix + site.fx;
          const gy = iy + site.fy;
          const gz = iz + site.fz;
          if (gx > 2.001 || gy > 2.001 || gz > 2.001) continue;
          const x = gx * a0 - halfBox;
          const y = gy * a0 - halfBox;
          const z = gz * a0 - halfBox;
          const dup = rawSites.some((s) => Math.hypot(s.x - x, s.y - y, s.z - z) < 0.05);
          if (!dup) {
            const zElem = species[(site.sub + ix + iy + iz) % species.length];
            rawSites.push({ x, y, z, zElem, sub: site.sub });
          }
        }
      }
    }
  }

  const n = rawSites.length;
  const atomicNumbers = new Uint8Array(n);
  const restPos = new Float32Array(3 * n);
  const shearedPos = new Float32Array(3 * n);

  const dRaw = (Number.isFinite(state.shear_delta) ? state.shear_delta : 0.003) *
               (Number.isFinite(state.shear_magnify) ? state.shear_magnify : 40);
  const d = Math.max(-0.42, Math.min(0.42, dRaw));
  const sx = 1.0 + d;
  const sy = 1.0 - d;
  const sz = 1.0 / Math.max(0.25, 1.0 - d * d);

  for (let i = 0; i < n; i++) {
    atomicNumbers[i] = rawSites[i].zElem;
    restPos[3 * i] = rawSites[i].x;
    restPos[3 * i + 1] = rawSites[i].y;
    restPos[3 * i + 2] = rawSites[i].z;
    shearedPos[3 * i] = rawSites[i].x * sx;
    shearedPos[3 * i + 1] = rawSites[i].y * sy;
    shearedPos[3 * i + 2] = rawSites[i].z * sz;
  }

  // Perceive metallic coordination bonds on the undeformed crystal so topology stays stable during live shear
  const bonds = perceiveBonds(atomicNumbers, restPos, n);
  const contact = buildContactOcclusionTexture(shearedPos, atomicNumbers, n);
  const callouts: HudCallout[] = [];
  const extraPts: Vec3[] = [];

  const buildCrystalPane = (
    lb: LayerBuilder,
    showFp64Vectors: boolean,
    showFp32Vectors: boolean,
    showGhostRest: boolean,
    pane: 'both' | 'left' | 'right',
  ) => {
    lb.contact = contact;
    for (let i = 0; i < n; i++) {
      const spec = getElementSpec(atomicNumbers[i]);
      const isAfmSubB = Boolean(scene.is_afm_b2 && rawSites[i].sub === 1);
      const linCol: [number, number, number] = isAfmSubB
        ? [Math.min(1, spec.linear[0] * 0.72 + 0.25), spec.linear[1] * 0.85, Math.min(1, spec.linear[2] * 1.18 + 0.12)]
        : spec.linear;

      lb.pushAtomOpaque(
        shearedPos[3 * i], shearedPos[3 * i + 1], shearedPos[3 * i + 2],
        spec.displayRadius * 0.92,
        linCol,
        spec.metalness, spec.roughness, spec.subsurface, i,
        spec.emission, spec.emissionIntensity, 0,
      );

      if (showGhostRest && Math.abs(d) > 0.012) {
        lb.pushAtomGhost(
          restPos[3 * i], restPos[3 * i + 1], restPos[3 * i + 2],
          spec.displayRadius * 0.84, APRICOT_LIN, 0.22,
        );
      }

      // AFM-B2 spin sublattice magnetic moment arrows on interior sites
      if (scene.is_afm_b2 && Math.abs(rawSites[i].x) < halfBox * 0.6 && Math.abs(rawSites[i].z) < halfBox * 0.6) {
        const spinSign = rawSites[i].sub === 0 ? 1 : -1;
        lb.pushRibbon(
          [shearedPos[3 * i], shearedPos[3 * i + 1] - 0.55 * spinSign, shearedPos[3 * i + 2]],
          [shearedPos[3 * i], shearedPos[3 * i + 1] + 0.65 * spinSign, shearedPos[3 * i + 2]],
          2.2, 0,
          spinSign > 0 ? [0.475, 0.902, 0.761, 0.85] : [1.0, 0.694, 0.435, 0.85],
        );
      }
    }

    addBranchBonds(lb, shearedPos, atomicNumbers, bonds, 0.11);

    if (state.show_unit_cell) {
      // Undeformed reference 2x2x2 cube (dashed slate #538080)
      const restCell = new Float32Array([2 * a0, 0, 0, 0, 2 * a0, 0, 0, 0, 2 * a0]);
      addTriclinicCellWireframe(lb, restCell, restPos, n, [0.325, 0.502, 0.502, 0.42], 1.3, 0.28);

      // Sheared 2x2x2 orthorhombic box
      const shearedCell = new Float32Array([2 * a0 * sx, 0, 0, 0, 2 * a0 * sy, 0, 0, 0, 2 * a0 * sz]);
      const stable = showFp32Vectors && !showFp64Vectors ? scene.born_stable_fp32 : scene.born_stable_fp64;
      const boxCol: [number, number, number, number] = stable
        ? [0.475, 0.902, 0.761, 0.72]
        : [0.88, 0.31, 0.11, 0.86];
      const corners = addTriclinicCellWireframe(lb, shearedCell, shearedPos, n, boxCol, 2.0, 0);
      if (corners) extraPts.push(...corners);
    }

    // 3D C' Tetragonal Shear Stiffness Response Vectors on +X/-X and +Y/-Y faces
    const cp64 = Number.isFinite(scene.cprime_fp64_gpa) ? scene.cprime_fp64_gpa : 40;
    const cp32 = Number.isFinite(scene.cprime_fp32_gpa) ? scene.cprime_fp32_gpa : cp64;
    const cpDft = scene.cprime_dft_r2scan_gpa;
    const refScale = Math.max(25, Math.abs(cp64), Math.abs(cp32), cpDft ? Math.abs(cpDft) : 0);
    const arrowSpan = Math.max(1.1, a0 * 0.52);
    const strainSign = d >= 0 ? 1 : -1;

    const emitStiffnessPair = (
      valGpa: number,
      yOffset: number,
      rgba: [number, number, number, number],
      labelPrefix: string,
      tone: HudCallout['tone'],
      addLabel: boolean,
    ) => {
      // Restoring stiffness opposes elongation (+X faces pull inward when C' > 0, or push outward if C' < 0!)
      const signedLen = Math.max(-arrowSpan * 1.35, Math.min(arrowSpan * 1.35, (valGpa / refScale) * arrowSpan)) * strainSign;
      const faceX = halfBox * sx + 0.32;
      const originPos: Vec3 = [faceX, yOffset, 0];
      const tipPos: Vec3 = [faceX - signedLen, yOffset, 0];
      // Draw crisp 3D shaft + arrowhead ribbon/glyph
      const dirX = -signedLen;
      if (Math.abs(dirX) > 0.08) {
        lb.pushRibbon(originPos, tipPos, 3.4, 0, rgba);
        // Symmetric -X face vector
        lb.pushRibbon([-faceX, yOffset, 0], [-faceX + signedLen, yOffset, 0], 3.4, 0, rgba);
        // Orthogonal +Y face vector
        const faceY = halfBox * sy + 0.32;
        lb.pushRibbon([yOffset, faceY, 0], [yOffset, faceY + signedLen, 0], 3.0, 0, rgba);
      }
      const labelAnchor: Vec3 = [Math.max(faceX, tipPos[0]) + 0.25, yOffset, 0];
      extraPts.push(labelAnchor);
      if (addLabel) {
        callouts.push({
          world: labelAnchor,
          text: `${labelPrefix}: ${valGpa.toFixed(1)} GPa`,
          tone,
          pane,
        });
      }
    };

    if (showFp64Vectors) {
      emitStiffnessPair(cp64, 0.48, [0.475, 0.902, 0.761, 0.96], "C′ FP64", 'aqua', true);
      if (cpDft !== null && cpDft !== undefined && Number.isFinite(cpDft)) {
        emitStiffnessPair(cpDft, 0.0, [0.867, 0.965, 0.655, 0.92], "C′ r²SCAN", 'lime', true);
      }
    }
    if (showFp32Vectors) {
      const flipped = (cp32 < 0 && cp64 > 0) || !scene.born_stable_fp32;
      emitStiffnessPair(
        cp32,
        -0.48,
        flipped ? [0.88, 0.30, 0.10, 0.98] : [1.0, 0.694, 0.435, 0.94],
        flipped ? "C′ FP32 (Sign-Flipped)" : "C′ FP32",
        flipped ? 'rust' : 'apricot',
        true,
      );
    }
  };

  const primaryBuilder = new LayerBuilder();
  let secondaryData: RenderLayerData | null = null;

  if (state.mode === 'split_lockstep') {
    buildCrystalPane(primaryBuilder, true, false, false, 'right');
    const secBuilder = new LayerBuilder();
    buildCrystalPane(secBuilder, false, true, false, 'left');
    secondaryData = secBuilder.finish();
  } else {
    buildCrystalPane(primaryBuilder, true, true, state.mode === 'ghost_diff', 'both');
  }

  const bounds = computePositionsBounds([restPos, shearedPos], extraPts, a0 * 0.55);
  const pickGrid = buildSpatialAtomGrid(shearedPos, atomicNumbers, n, 0.92);

  return {
    primary: primaryBuilder.finish(),
    secondary: secondaryData,
    bounds,
    callouts,
    pickGridPrimary: pickGrid,
    pickGridSecondary: state.mode === 'split_lockstep' ? pickGrid : null,
    getAtomMeta: (index: number) => {
      if (index < 0 || index >= n) return null;
      const z = atomicNumbers[index];
      const spec = getElementSpec(z);
      const disp = Math.hypot(
        shearedPos[3 * index] - restPos[3 * index],
        shearedPos[3 * index + 1] - restPos[3 * index + 1],
        shearedPos[3 * index + 2] - restPos[3 * index + 2],
      );
      return {
        index,
        atomic_number: z,
        symbol: spec.symbol,
        disp_a: Number(disp.toFixed(5)),
        t4_df_ev_a: 0,
        calm_gamma: Number(state.calm_gamma.toFixed(4)),
      };
    },
  };
}

// ─── 3. Dimer Scene Builder (Dynamics Lab Ar2 Lennard-Jones Pair) ────────────

export function buildDimerStageScene(
  scene: DimerScene,
  state: LupiStateProp,
): BuiltStageScene {
  const z = scene.atomic_number > 0 ? scene.atomic_number : 18; // Argon default
  const spec = getElementSpec(z);
  const sigma = Number.isFinite(scene.sigma_angstrom) && scene.sigma_angstrom > 0.4 ? scene.sigma_angstrom : 3.405;
  const seps = Array.isArray(scene.separations_sigma) && scene.separations_sigma.length > 0
    ? scene.separations_sigma
    : [0.92, 0.98, 1.05, 1.122, 1.25, 1.45, 1.75, 2.1];
  const enes = Array.isArray(scene.energies_epsilon) && scene.energies_epsilon.length === seps.length
    ? scene.energies_epsilon
    : seps.map((s) => 4 * (Math.pow(1 / s, 12) - Math.pow(1 / s, 6)));

  const frac = state.max_steps > 0
    ? Math.max(0, Math.min(1, state.step / state.max_steps)) * (seps.length - 1)
    : 0;
  const i0 = Math.min(seps.length - 1, Math.max(0, Math.floor(frac)));
  const i1 = Math.min(seps.length - 1, i0 + 1);
  const alpha = frac - i0;

  const rSigma = seps[i0] * (1 - alpha) + seps[i1] * alpha;
  const uEps = enes[i0] * (1 - alpha) + enes[i1] * alpha;
  const rA = Math.max(0.7, rSigma * sigma);

  const pos = new Float32Array([-rA * 0.5, 0, 0, rA * 0.5, 0, 0]);
  const zArr = new Uint8Array([z, z]);
  const lb = new LayerBuilder();
  lb.contact = buildContactOcclusionTexture(pos, zArr, 2);

  const dispRadius = Math.max(0.62, spec.displayRadius * 1.25);
  lb.pushAtomOpaque(-rA * 0.5, 0, 0, dispRadius, spec.linear, spec.metalness, spec.roughness, spec.subsurface, 0, spec.emission, spec.emissionIntensity, 0);
  lb.pushAtomOpaque(rA * 0.5, 0, 0, dispRadius, spec.linear, spec.metalness, spec.roughness, spec.subsurface, 1, spec.emission, spec.emissionIntensity, 0);

  // Potential-well chord colored by LJ regime (repulsive wall < 1.06 sigma, well ~ 1.122 sigma, attractive tail)
  const isRepulsive = rSigma < 1.06;
  const isEq = Math.abs(rSigma - 1.12246) < 0.08;
  const chordLin = isRepulsive ? RUST_LIN : (isEq ? AQUA_LIN : APRICOT_LIN);
  lb.pushBond(-rA * 0.5, 0, 0, 0.095, rA * 0.5, 0, 0, 0.095, chordLin, 2.0, chordLin, 0.95, false);

  // Restoring / repulsive LJ force arrows on the pair: F = 24/sigma * (2*(1/s)^13 - (1/s)^7)
  const fStar = 24 * (2 * Math.pow(1 / Math.max(0.75, rSigma), 13) - Math.pow(1 / Math.max(0.75, rSigma), 7));
  const arrowLen = Math.max(-1.8, Math.min(1.8, Math.sign(fStar) * Math.log1p(Math.abs(fStar)) * 0.55));
  if (Math.abs(arrowLen) > 0.06) {
    lb.pushGlyph(-rA * 0.5 - Math.sign(arrowLen) * dispRadius * 0.6, 0, 0, 0.16, -arrowLen, 0, 0, Math.min(1, Math.abs(arrowLen) / 1.8));
    lb.pushGlyph(rA * 0.5 + Math.sign(arrowLen) * dispRadius * 0.6, 0, 0, 0.16, arrowLen, 0, 0, Math.min(1, Math.abs(arrowLen) / 1.8));
  }

  // 3D Lennard-Jones Potential Well Curve U(r) suspended underneath y = -2.1 Å
  const wellBaseY = -2.2;
  const wellPts: Vec3[] = [];
  const sMin = 0.93;
  const sMax = 2.25;
  for (let k = 0; k <= 36; k++) {
    const s = sMin + (sMax - sMin) * (k / 36);
    const u = Math.min(1.6, Math.max(-1.0, 4 * (Math.pow(1 / s, 12) - Math.pow(1 / s, 6))));
    const x = (s - 1.45) * sigma * 0.95;
    wellPts.push([x, wellBaseY + u * 1.15, 0]);
  }
  addCurveTube(
    lb,
    wellPts,
    0.055,
    (u) => (u < 0.2 ? [0.85, 0.30, 0.10, 0.95] : (u < 0.45 ? [0.475, 0.902, 0.761, 0.95] : [1.0, 0.694, 0.435, 0.9])),
    false,
  );
  // Zero-energy reference horizon line
  lb.pushRibbon([wellPts[0][0], wellBaseY, 0], [wellPts[wellPts.length - 1][0], wellBaseY, 0], 1.2, 0.22, [0.325, 0.502, 0.502, 0.65]);

  // Glowing marker bead at current (rSigma, uEps) on the 3D well curve
  const markerS = Math.max(sMin, Math.min(sMax, rSigma));
  const markerU = Math.min(1.6, Math.max(-1.0, uEps));
  const markerX = (markerS - 1.45) * sigma * 0.95;
  const markerY = wellBaseY + markerU * 1.15;
  lb.pushAtomOpaque(markerX, markerY, 0, 0.22, AQUA_LIN, 0.2, 0.15, 0.4, -1, AQUA_LIN, 0.45, 0);

  const callouts: HudCallout[] = [
    {
      world: [0, dispRadius + 0.55, 0],
      text: `${spec.symbol}₂  r = ${rA.toFixed(2)} Å (${rSigma.toFixed(2)}σ) · U = ${uEps.toFixed(3)}ε`,
      tone: isRepulsive ? 'rust' : 'aqua',
      pane: 'both',
    },
  ];

  const bounds = computePositionsBounds([pos], [...wellPts, [0, 1.8, 0]], dispRadius + 0.5);
  const pickGrid = buildSpatialAtomGrid(pos, zArr, 2, 1.25);

  return {
    primary: lb.finish(),
    secondary: state.mode === 'split_lockstep' ? lb.finish() : null,
    bounds,
    callouts,
    pickGridPrimary: pickGrid,
    pickGridSecondary: state.mode === 'split_lockstep' ? pickGrid : null,
    getAtomMeta: (index: number) => {
      if (index < 0 || index >= 2) return null;
      return {
        index,
        atomic_number: z,
        symbol: spec.symbol,
        disp_a: Number((rA - 1.12246 * sigma).toFixed(4)),
        t4_df_ev_a: 0,
        calm_gamma: 0,
      };
    },
  };
}

// ─── 4. Redacted Invariant Builder (Tier C Zero-Coordinate Cloud Stage) ─────

export function buildRedactedInvariantScene(
  _scene: RedactedInvariantScene,
  state: LupiStateProp,
): BuiltStageScene {
  const zblR = 1.75;
  const passiveR = Math.max(0.55, Math.min(5.5, Number.isFinite(state.passive_r_min_a) && state.passive_r_min_a > 0 ? state.passive_r_min_a : 1.52));
  const activeR = Math.max(0.65, Math.min(5.8, Number.isFinite(state.active_r_min_a) && state.active_r_min_a > 0 ? state.active_r_min_a : 2.18));
  const bornMin = Number.isFinite(state.born_min_eigen_gpa) ? state.born_min_eigen_gpa : 42.0;
  const gamma = Math.max(0, Number.isFinite(state.calm_gamma) ? state.calm_gamma : 0.45);

  const callouts: HudCallout[] = [];
  const outerR = Math.max(zblR, passiveR, activeR, 2.4);
  const ringR = outerR + 1.05;

  const populateInvariant = (
    lb: LayerBuilder,
    showPassiveShell: boolean,
    showActiveShell: boolean,
    pane: 'both' | 'left' | 'right',
  ) => {
    // 1. 1.75 Å ZBL nuclear-repulsion core sphere
    addEllipsoidShell(
      lb,
      [0, 0, 0],
      zblR, zblR, zblR,
      [0.58, 0.18, 0.08, 0.20],
      [0.82, 0.34, 0.14, 0.55],
      14, 24, 1.2, 0.20,
    );

    // 2. Passive r_min amber/rust geodesic wireframe sphere
    if (showPassiveShell) {
      const breached = passiveR < zblR;
      addEllipsoidShell(
        lb,
        [0, 0, 0],
        passiveR, passiveR, passiveR,
        null,
        breached ? [0.94, 0.32, 0.10, 0.92] : [1.0, 0.694, 0.435, 0.82],
        14, 24, 1.85, 0.24,
      );
      callouts.push({
        world: [-passiveR, passiveR * 0.45, 0],
        text: `Passive r_min ${passiveR.toFixed(2)} Å${breached ? ' (< 1.75 Å ZBL)' : ''}`,
        tone: breached ? 'rust' : 'apricot',
        pane,
      });
    }

    // 3. Active r_min smooth AQUA glass contact sphere
    if (showActiveShell) {
      addEllipsoidShell(
        lb,
        [0, 0, 0],
        activeR, activeR, activeR,
        [0.32, 0.86, 0.69, 0.22],
        [0.475, 0.902, 0.761, 0.62],
        18, 28, 1.35, 0,
      );
      callouts.push({
        world: [activeR, activeR * 0.45, 0],
        text: `Active r_min ${activeR.toFixed(2)} Å`,
        tone: 'aqua',
        pane,
      });
    }

    // 4. 3D Born stability ellipsoid (born_min_eigen_gpa > 0) OR red hyperboloid (<= 0)
    const bornBase = outerR + 0.48;
    if (bornMin > 0) {
      const aniso = Math.min(1.28, 0.88 + Math.log1p(bornMin) * 0.075);
      addEllipsoidShell(
        lb,
        [0, 0, 0],
        bornBase * aniso,
        bornBase * 0.76,
        bornBase * (2.0 - aniso * 0.75),
        [0.62, 0.92, 0.58, 0.11],
        [0.867, 0.965, 0.655, 0.46],
        14, 24, 1.2, 0,
      );
      callouts.push({
        world: [0, bornBase * 0.82 + 0.35, 0],
        text: `Born Stable λ_min = +${bornMin.toFixed(1)} GPa`,
        tone: 'lime',
        pane,
      });
    } else {
      addBornInstabilityHyperboloid(lb, [0, 0, 0], outerR * 0.62, outerR * 0.95);
      callouts.push({
        world: [0, outerR + 0.35, 0],
        text: `Born Unstable λ_min = ${bornMin.toFixed(1)} GPa`,
        tone: 'rust',
        pane,
      });
    }

    // 5. Equatorial CALM gamma 3D torus ring + graduated tick marks
    const ringPts: Vec3[] = [];
    const ringSegs = 48;
    for (let k = 0; k < ringSegs; k++) {
      const a = (k / ringSegs) * Math.PI * 2;
      ringPts.push([Math.cos(a) * ringR, 0, Math.sin(a) * ringR]);
    }
    const gammaCol: [number, number, number, number] =
      gamma >= 2.5
        ? [0.88, 0.30, 0.10, 1.0]
        : gamma >= 1.0
          ? [1.0, 0.694, 0.435, 1.0]
          : [0.475, 0.902, 0.761, 1.0];

    addCurveTube(lb, ringPts, 0.075, () => gammaCol, false, true, 10);

    for (let t = 0; t < 24; t++) {
      const a = (t / 24) * Math.PI * 2;
      const rIn = ringR + 0.11;
      const rOut = ringR + (t % 6 === 0 ? 0.34 : 0.21);
      lb.pushRibbon(
        [Math.cos(a) * rIn, 0, Math.sin(a) * rIn],
        [Math.cos(a) * rOut, 0, Math.sin(a) * rOut],
        t % 6 === 0 ? 2.0 : 1.2,
        0,
        [gammaCol[0], gammaCol[1], gammaCol[2], 0.75],
      );
    }
    callouts.push({
      world: [0, -0.25, ringR + 0.25],
      text: `CALM γ = ${gamma.toFixed(2)}`,
      tone: gamma >= 2.5 ? 'rust' : (gamma >= 1.0 ? 'apricot' : 'aqua'),
      pane,
    });
  };

  const primaryBuilder = new LayerBuilder();
  let secondaryData: RenderLayerData | null = null;

  if (state.mode === 'split_lockstep') {
    populateInvariant(primaryBuilder, false, true, 'right');
    const secBuilder = new LayerBuilder();
    populateInvariant(secBuilder, true, false, 'left');
    secondaryData = secBuilder.finish();
  } else {
    populateInvariant(primaryBuilder, state.mode !== 'active_only', true, 'both');
  }

  const boundSpan = ringR + 0.6;
  const bounds: SceneBounds = {
    min: [-boundSpan, -boundSpan * 0.78, -boundSpan],
    max: [boundSpan, boundSpan * 0.78, boundSpan],
    atomPadRadius: 0.4,
  };

  return {
    primary: primaryBuilder.finish(),
    secondary: secondaryData,
    bounds,
    callouts,
    pickGridPrimary: null,
    pickGridSecondary: null,
    getAtomMeta: null,
  };
}
