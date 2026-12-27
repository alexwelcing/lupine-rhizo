/**
 * 4D Atomistic Observatory Scene & Scientific Overlay Builders for Lupi Stage:
 * - MIC-unwrapped Catmull–Rom / cubic Hermite 120 Hz fractional-step trajectory interpolator
 * - Exact 27-image triclinic MIC periodic bonds (half-bond boundary stubs), r_min collision chords,
 *   and MIC-unwrapped PS4 / SiO4 coordination tetrahedra
 * - Periodic supercells ('1x1x1', 'ghost_shell' within 3.2 Å, '2x2x2')
 * - Wigner–Seitz empty-site AQUA wireframe vacancy cubes, split-interstitial highlights,
 *   CNA crystal phase classification, and X-Ray Bulk (0.09 opacity) / Defect-Pocket filtering
 * - All 8 scientific colormaps + 16-bin histogram colorbar metadata
 * - 3D Marching-Tetrahedra volumetric isosurfaces ('calm_envelope', 't4_cloud', 'ion_percolation')
 * - 2/3/4-atom 3D MIC distance chord, shaded bond-angle arc sector, & dihedral torsion planes + g(r) RDF
 * - All 30 TensorLean PTX kernel domain spotlights (verified sm_90/sm_80 vs refuted counterexamples)
 */

import type { SceneBounds, Vec3 } from './camera.ts';
import { vec3Cross, vec3Dot, vec3Norm } from './camera.ts';
import {
  BOND_KIND_RADIUS_SCALE,
  BOND_KIND_STYLE_CODE,
  DEFECT_ROLE_BULK,
  DEFECT_ROLE_INTERSTITIAL,
  analyzeWignerSeitz,
  buildContactOcclusionTexture,
  buildSpatialAtomGrid,
  classifyCrystalPhase,
  computeRdf,
  detectCoordinationTetrahedra,
  evaluateTupleMetrology,
  expandPeriodicSupercell,
  findMinPairDistance,
  inferCellOrigin,
  magnitudePercentile,
  measurePairMic,
  micDeltaInto,
  parseTriclinicCell,
  pbcBitsToMask,
  perceiveBonds,
  type PerceivedBondGraph,
  type RdfResult,
  type SpatialAtomGrid,
  type TriclinicCell,
  type TupleMetrologyResult,
  type WignerSeitzAnalysis,
} from './chemistry.ts';
import {
  defectRoleToRgb,
  mapScalarToRgb,
  phaseIndexToRgb,
  type ColormapMode,
} from './colormaps.ts';
import { getElementSpec, parseFormulaElements, srgbToLinear } from './elements.ts';
import { emptyRenderLayer, type RenderLayerData } from './glRenderer.ts';
import { buildCachedTrajectoryIsosurface } from './isosurface.ts';
import {
  LPT1_FLAG_CALM,
  LPT1_FLAG_T4,
  type Lpt1Keyframe,
  type Lpt1Trajectory,
  type SampledLpt1Frame,
} from './lptraj.ts';
import {
  PALETTE,
  type BulkFilterMode,
  type ColorbarSpec,
  type DimerScene,
  type HudCallout,
  type IsosurfaceMode,
  type LupiStateProp,
  type MetalUnitCellScene,
  type RedactedInvariantScene,
  type SelectAtomPayload,
  type SupercellMode,
} from './types.ts';

const AQUA_LIN = srgbToLinear(PALETTE.AQUA);
const APRICOT_LIN = srgbToLinear(PALETTE.APRICOT);
const RUST_LIN = srgbToLinear(PALETTE.RUST);
const LIME_LIN = srgbToLinear(PALETTE.LIME);

export interface PairTrajectorySeries {
  i: number;
  j: number;
  steps: Float32Array;
  values: Float32Array;
  minA: number;
  maxA: number;
}

export interface FrameExportSnapshot {
  atomicNumbers: Uint8Array;
  positions: Float32Array;
  cell: Float32Array | null;
  pbc: [boolean, boolean, boolean];
  step: number;
  defectPocketIndices: number[];
}

export interface BuiltStageScene {
  primary: RenderLayerData;
  secondary: RenderLayerData | null;
  bounds: SceneBounds;
  callouts: HudCallout[];
  pickGridPrimary: SpatialAtomGrid | null;
  pickGridSecondary: SpatialAtomGrid | null;
  mapPickedAtom?: ((rawPicked: number) => number) | null;
  getAtomMeta: ((index: number) => SelectAtomPayload | null) | null;
  colorbar?: ColorbarSpec | null;
  rdf?: RdfResult | null;
  metrology?: TupleMetrologyResult | null;
  pairSeries?: PairTrajectorySeries | null;
  frameExport?: FrameExportSnapshot | null;
  triclinicCell?: TriclinicCell | null;
  ptxBadge?: { text: string; tone: HudCallout['tone'] } | null;
}

// ─── 30-Kernel TensorLean PTX Domain Spotlight Catalog ───────────────────

export type PtxDomainKind =
  | 'supercell_barrier'
  | 'calm_refusal'
  | 'spline_tensorcore_force'
  | 'jepa_ternary'
  | 'hermite_csr_gather'
  | 'halide_electrolyte'
  | 'volcano_catalyst'
  | 'mof_selectivity'
  | 'voigt_born_strain';

export interface PtxSpotlightSpec {
  kernelId: string;
  domain: PtxDomainKind;
  verdict: 'verified' | 'refuted';
  target: 'sm_90' | 'sm_80';
  badgeText: string;
}

export const TENSORLEAN_PTX_30_CATALOG: Readonly<Record<string, { d: PtxDomainKind; v: 'verified' | 'refuted'; t: 'sm_90' | 'sm_80' }>> = {
  mlip_supercell_tree_readout_fp64: { d: 'supercell_barrier', v: 'verified', t: 'sm_90' },
  mlip_supercell_tree_readout_buggy_fp32: { d: 'supercell_barrier', v: 'refuted', t: 'sm_90' },
  calm_prewhitened_refusal_fp64: { d: 'calm_refusal', v: 'verified', t: 'sm_90' },
  calm_prewhitened_refusal_buggy_fp32: { d: 'calm_refusal', v: 'refuted', t: 'sm_90' },
  cubic_spline_conservative_force_fp64: { d: 'spline_tensorcore_force', v: 'verified', t: 'sm_90' },
  cubic_spline_nonconservative_buggy_fp32: { d: 'spline_tensorcore_force', v: 'refuted', t: 'sm_90' },
  jepa_m1_ternary_energy_int64: { d: 'jepa_ternary', v: 'verified', t: 'sm_90' },
  jepa_m1_ternary_buggy_int8_wrap: { d: 'jepa_ternary', v: 'refuted', t: 'sm_90' },
  tf32x3_multisplit_force_dot4_fp32: { d: 'spline_tensorcore_force', v: 'verified', t: 'sm_90' },
  tf32_onepass_trunc_buggy_fp32: { d: 'spline_tensorcore_force', v: 'refuted', t: 'sm_90' },
  jet_hermite_receiver_gather_fp64: { d: 'hermite_csr_gather', v: 'verified', t: 'sm_90' },
  jet_hermite_int32_stride_buggy_fp64: { d: 'hermite_csr_gather', v: 'refuted', t: 'sm_90' },
  halide_barrier_readout_fp64: { d: 'halide_electrolyte', v: 'verified', t: 'sm_90' },
  halide_barrier_readout_buggy_fp32: { d: 'halide_electrolyte', v: 'refuted', t: 'sm_90' },
  theta_mlp_halide_gate_fp64: { d: 'halide_electrolyte', v: 'verified', t: 'sm_90' },
  adsorption_readout_fp64: { d: 'volcano_catalyst', v: 'verified', t: 'sm_90' },
  adsorption_readout_buggy_fp32: { d: 'volcano_catalyst', v: 'refuted', t: 'sm_90' },
  platonic_jepa_volcano_gate_fp64: { d: 'volcano_catalyst', v: 'verified', t: 'sm_90' },
  mof_porous_selectivity_fp64: { d: 'mof_selectivity', v: 'verified', t: 'sm_90' },
  mof_porous_selectivity_buggy_fp32: { d: 'mof_selectivity', v: 'refuted', t: 'sm_90' },
  platonic_jepa_mof_dac_gate_fp64: { d: 'mof_selectivity', v: 'verified', t: 'sm_90' },
  voigt_finite_strain_fp64: { d: 'voigt_born_strain', v: 'verified', t: 'sm_90' },
  voigt_finite_strain_buggy_fp32: { d: 'voigt_born_strain', v: 'refuted', t: 'sm_90' },
  theta_born_elastic_vector_gate_fp64: { d: 'voigt_born_strain', v: 'verified', t: 'sm_90' },
  worker_halide_rounding_audit_v2_fp64: { d: 'halide_electrolyte', v: 'verified', t: 'sm_80' },
  worker_mlip_refusal_audit_v2_fp64: { d: 'calm_refusal', v: 'verified', t: 'sm_80' },
  worker_error_geometry_audit_v2_fp64: { d: 'voigt_born_strain', v: 'verified', t: 'sm_80' },
  csr_neighbor_gather_loop_int64_fp64: { d: 'hermite_csr_gather', v: 'verified', t: 'sm_90' },
  shared_tree_reduce_barsync_fp64: { d: 'supercell_barrier', v: 'verified', t: 'sm_90' },
  tensorcore_bf16_multisplit_m16n8k16_fp32: { d: 'spline_tensorcore_force', v: 'verified', t: 'sm_90' },
};

const HALIDE_ELECTROLYTE_Z = new Set([3, 11, 19, 9, 17, 35, 53, 15, 16]);
const CATALYST_VOLCANO_Z = new Set([1, 7, 26, 27, 28, 29, 42, 44, 45, 46, 78]);
const MOF_DAC_Z = new Set([1, 6, 7, 8, 12, 24, 26, 28, 29, 30, 40]);

export function resolvePtxSpotlightSpec(raw: unknown): PtxSpotlightSpec | null {
  if (!raw) return null;
  let id = '';
  if (typeof raw === 'string') id = raw.trim();
  else if (typeof raw === 'object' && raw !== null) {
    const r = raw as Record<string, unknown>;
    id = typeof r.kernel_id === 'string' ? r.kernel_id.trim() : (typeof r.id === 'string' ? r.id.trim() : 'ptx_verified');
  } else if (raw === true) {
    id = 'mlip_supercell_tree_readout_fp64';
  }
  if (!id) return null;

  const exact = TENSORLEAN_PTX_30_CATALOG[id];
  if (exact) {
    const tag = exact.v === 'verified' ? `${exact.t} VERIFIED` : `${exact.t} REFUTED WITNESS`;
    return {
      kernelId: id,
      domain: exact.d,
      verdict: exact.v,
      target: exact.t,
      badgeText: `PTX ${id} · ${tag}`,
    };
  }

  const low = id.toLowerCase();
  const verdict: 'verified' | 'refuted' = low.includes('buggy') || low.includes('refut') ? 'refuted' : 'verified';
  const target: 'sm_90' | 'sm_80' = low.includes('worker_') || low.includes('sm80') ? 'sm_80' : 'sm_90';
  let domain: PtxDomainKind = 'supercell_barrier';
  if (low.includes('calm') || low.includes('refusal')) domain = 'calm_refusal';
  else if (low.includes('spline') || low.includes('tf32') || low.includes('tensorcore') || low.includes('force')) domain = 'spline_tensorcore_force';
  else if (low.includes('jepa_m1') || low.includes('ternary')) domain = 'jepa_ternary';
  else if (low.includes('hermite') || low.includes('csr') || low.includes('gather')) domain = 'hermite_csr_gather';
  else if (low.includes('halide') || low.includes('barrier')) domain = 'halide_electrolyte';
  else if (low.includes('adsorption') || low.includes('volcano')) domain = 'volcano_catalyst';
  else if (low.includes('mof') || low.includes('dac') || low.includes('porous')) domain = 'mof_selectivity';
  else if (low.includes('voigt') || low.includes('born') || low.includes('geometry')) domain = 'voigt_born_strain';

  return {
    kernelId: id,
    domain,
    verdict,
    target,
    badgeText: `PTX ${id} · ${target} ${verdict === 'verified' ? 'VERIFIED' : 'REFUTED'}`,
  };
}

// ─── MIC-Unwrapped Cubic Hermite 120 Hz Sub-Step Trajectory Sampler ──────

function wrapFrac01(v: number): number {
  return v - Math.floor(v);
}

function interpolateBranchHermiteMic(
  keyframes: readonly Lpt1Keyframe[],
  traj: Lpt1Trajectory,
  step: number,
  outPos: Float32Array,
  outCell: Float32Array,
  outT4: Float32Array | null,
  outCalm: Float32Array | null,
): void {
  const n = traj.nAtoms;
  if (keyframes.length === 0) {
    outPos.set(traj.pos0);
    outCell.set(traj.cell0);
    if (outT4) outT4.fill(0);
    if (outCalm) outCalm.fill(0);
    return;
  }

  let i0 = 0;
  let i1 = 0;
  let u = 0;

  if (step <= keyframes[0].step || keyframes.length === 1) {
    i0 = 0; i1 = 0;
  } else if (step >= keyframes[keyframes.length - 1].step) {
    i0 = keyframes.length - 1; i1 = i0;
  } else {
    let lo = 0;
    let hi = keyframes.length - 1;
    while (lo + 1 < hi) {
      const mid = Math.floor((lo + hi) * 0.5);
      if (keyframes[mid].step <= step) lo = mid;
      else hi = mid;
    }
    i0 = lo;
    i1 = hi;
    const span = keyframes[i1].step - keyframes[i0].step;
    u = span > 0 ? Math.max(0, Math.min(1, (step - keyframes[i0].step) / span)) : 0;
  }

  const k0 = keyframes[i0];
  const k1 = keyframes[i1];

  if (u <= 0 || i0 === i1) {
    outPos.set(k0.pos);
    outCell.set(k0.cell);
    if (outT4) {
      if (k0.t4Df) outT4.set(k0.t4Df);
      else outT4.fill(0);
    }
    if (outCalm) {
      if (k0.calmGamma) outCalm.set(k0.calmGamma);
      else outCalm.fill(0);
    }
    return;
  }

  const omu = 1 - u;
  for (let c = 0; c < 9; c++) outCell[c] = k0.cell[c] * omu + k1.cell[c] * u;

  const km1 = keyframes[Math.max(0, i0 - 1)];
  const kp2 = keyframes[Math.min(keyframes.length - 1, i1 + 1)];
  const dt01 = Math.max(1e-6, k1.step - k0.step);
  const dtM11 = Math.max(dt01, k1.step - km1.step);
  const dt02 = Math.max(dt01, kp2.step - k0.step);
  const wM0 = dt01 / dtM11;
  const wM1 = dt01 / dt02;

  const u2 = u * u;
  const u3 = u2 * u;
  const h00 = 2 * u3 - 3 * u2 + 1;
  const h10 = u3 - 2 * u2 + u;
  const h01 = -2 * u3 + 3 * u2;
  const h11 = u3 - u2;

  const pbcMask = pbcBitsToMask(traj.pbc);
  const tc = parseTriclinicCell(outCell, pbcMask);
  const origin = tc && tc.hasPbc ? inferCellOrigin(tc, k0.pos, n) : [0, 0, 0];
  const buf = new Float64Array(7);

  for (let i = 0; i < n; i++) {
    const b = 3 * i;
    const p0x = k0.pos[b], p0y = k0.pos[b + 1], p0z = k0.pos[b + 2];

    // Unwrap k-1, k+1, k+2 continuously around k0 via 27-image triclinic MIC
    micDeltaInto(tc, p0x, p0y, p0z, km1.pos[b], km1.pos[b + 1], km1.pos[b + 2], buf);
    const pmx = p0x + buf[0], pmy = p0y + buf[1], pmz = p0z + buf[2];

    micDeltaInto(tc, p0x, p0y, p0z, k1.pos[b], k1.pos[b + 1], k1.pos[b + 2], buf);
    const crossed01 = buf[4] !== 0 || buf[5] !== 0 || buf[6] !== 0;
    const p1x = p0x + buf[0], p1y = p0y + buf[1], p1z = p0z + buf[2];

    micDeltaInto(tc, p1x, p1y, p1z, kp2.pos[b], kp2.pos[b + 1], kp2.pos[b + 2], buf);
    const p2x = p1x + buf[0], p2y = p1y + buf[1], p2z = p1z + buf[2];

    const m0x = (p1x - pmx) * wM0, m0y = (p1y - pmy) * wM0, m0z = (p1z - pmz) * wM0;
    const m1x = (p2x - p0x) * wM1, m1y = (p2y - p0y) * wM1, m1z = (p2z - p0z) * wM1;

    let rx = h00 * p0x + h10 * m0x + h01 * p1x + h11 * m1x;
    let ry = h00 * p0y + h10 * m0y + h01 * p1y + h11 * m1y;
    let rz = h00 * p0z + h10 * m0z + h01 * p1z + h11 * m1z;

    if (crossed01 && tc && tc.hasPbc && tc.inv) {
      const inv = tc.inv;
      const h = tc.h;
      const dx = rx - origin[0], dy = ry - origin[1], dz = rz - origin[2];
      let s0 = dx * inv[0] + dy * inv[3] + dz * inv[6];
      let s1 = dx * inv[1] + dy * inv[4] + dz * inv[7];
      let s2 = dx * inv[2] + dy * inv[5] + dz * inv[8];
      if (tc.pbc[0]) s0 = wrapFrac01(s0);
      if (tc.pbc[1]) s1 = wrapFrac01(s1);
      if (tc.pbc[2]) s2 = wrapFrac01(s2);
      rx = origin[0] + s0 * h[0] + s1 * h[3] + s2 * h[6];
      ry = origin[1] + s0 * h[1] + s1 * h[4] + s2 * h[7];
      rz = origin[2] + s0 * h[2] + s1 * h[5] + s2 * h[8];
    }

    outPos[b] = rx;
    outPos[b + 1] = ry;
    outPos[b + 2] = rz;
  }

  if (outT4) {
    if (k0.t4Df && k1.t4Df) {
      const tm = km1.t4Df ?? k0.t4Df;
      const tp = kp2.t4Df ?? k1.t4Df;
      for (let j = 0; j < 3 * n; j++) {
        const v0 = k0.t4Df[j], v1 = k1.t4Df[j];
        const m0 = (v1 - tm[j]) * wM0;
        const m1 = (tp[j] - v0) * wM1;
        outT4[j] = h00 * v0 + h10 * m0 + h01 * v1 + h11 * m1;
      }
    } else if (k0.t4Df) outT4.set(k0.t4Df);
    else outT4.fill(0);
  }

  if (outCalm) {
    if (k0.calmGamma && k1.calmGamma) {
      const gm = km1.calmGamma ?? k0.calmGamma;
      const gp = kp2.calmGamma ?? k1.calmGamma;
      for (let i = 0; i < n; i++) {
        const g0 = k0.calmGamma[i], g1 = k1.calmGamma[i];
        const m0 = (g1 - gm[i]) * wM0;
        const m1 = (gp[i] - g0) * wM1;
        outCalm[i] = Math.max(0, h00 * g0 + h10 * m0 + h01 * g1 + h11 * m1);
      }
    } else if (k0.calmGamma) outCalm.set(k0.calmGamma);
    else outCalm.fill(0);
  }
}

export function sampleLpt1HermiteAtStep(traj: Lpt1Trajectory, step: number): SampledLpt1Frame {
  const n = traj.nAtoms;
  const aPos = new Float32Array(3 * n);
  const pPos = new Float32Array(3 * n);
  const aCell = new Float32Array(9);
  const pCell = new Float32Array(9);
  const df = new Float32Array(3 * n);
  const dfMag = new Float32Array(n);
  const cg = new Float32Array(n);
  const dMag = new Float32Array(n);

  const actBr = traj.active.length > 0 ? traj.active : traj.passive;
  const pasBr = traj.passive.length > 0 ? traj.passive : actBr;

  interpolateBranchHermiteMic(actBr, traj, step, aPos, aCell, df, cg);
  const aHasT4 = actBr.length > 0 && actBr[0].t4Df !== null;
  const aHasCalm = actBr.length > 0 && actBr[0].calmGamma !== null;
  interpolateBranchHermiteMic(pasBr, traj, step, pPos, pCell, aHasT4 ? null : df, aHasCalm ? null : cg);

  const tc = parseTriclinicCell(aCell, pbcBitsToMask(traj.pbc));
  const buf = new Float64Array(7);
  for (let i = 0; i < n; i++) {
    const b = 3 * i;
    dMag[i] = Math.sqrt(
      micDeltaInto(tc, pPos[b], pPos[b + 1], pPos[b + 2], aPos[b], aPos[b + 1], aPos[b + 2], buf),
    );
    dfMag[i] = Math.hypot(df[b], df[b + 1], df[b + 2]);
  }

  return {
    step,
    nAtoms: n,
    atomicNumbers: traj.atomicNumbers,
    pbc: traj.pbc,
    activePos: aPos,
    passivePos: pPos,
    activeCell: aCell,
    passiveCell: pCell,
    t4Df: df,
    t4Mag: dfMag,
    calmGamma: cg,
    dispMag: dMag,
    hasPassive: traj.passive.length > 0,
    hasT4: (traj.flags & LPT1_FLAG_T4) !== 0,
    hasCalm: (traj.flags & LPT1_FLAG_CALM) !== 0,
  };
}

// ─── LayerBuilder ────────────────────────────────────────────────────────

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

  appendTranslucentMeshBuffer(buf: Float32Array): void {
    for (let i = 0; i < buf.length; i++) this.meshTr.push(buf[i]);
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

// ─── 3D Geometric & Crystallographic Overlay Helpers ─────────────────────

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
  if (Math.hypot(...a) < 0.2 || Math.hypot(...b) < 0.2 || Math.hypot(...c) < 0.2) return null;

  const tc = parseTriclinicCell(cell);
  const origin: Vec3 = tc ? inferCellOrigin(tc, positions, nAtoms) : [0, 0, 0];

  const corner = (ia: number, ib: number, ic: number): Vec3 => [
    origin[0] + a[0] * ia + b[0] * ib + c[0] * ic,
    origin[1] + a[1] * ia + b[1] * ib + c[1] * ic,
    origin[2] + a[2] * ia + b[2] * ib + c[2] * ic,
  ];

  const c000 = corner(0, 0, 0), c100 = corner(1, 0, 0), c010 = corner(0, 1, 0), c001 = corner(0, 0, 1);
  const c110 = corner(1, 1, 0), c101 = corner(1, 0, 1), c011 = corner(0, 1, 1), c111 = corner(1, 1, 1);

  const edges: [Vec3, Vec3][] = [
    [c000, c100], [c000, c010], [c000, c001],
    [c100, c110], [c100, c101],
    [c010, c110], [c010, c011],
    [c001, c101], [c001, c011],
    [c110, c111], [c101, c111], [c011, c111],
  ];
  for (const [p, q] of edges) lb.pushRibbon(p, q, widthPx, dashPeriod, rgba);
  return [c000, c100, c010, c001, c110, c101, c011, c111];
}

/** Glowing AQUA empty-site 3D wireframe cube for Wigner–Seitz vacancies on SLOT_RIBBON. */
function addVacancyWireframeCube(
  lb: LayerBuilder,
  cx: number, cy: number, cz: number,
  halfSide = 0.44,
): void {
  const s = Math.max(0.28, halfSide);
  const c = (dx: number, dy: number, dz: number): Vec3 => [cx + dx * s, cy + dy * s, cz + dz * s];
  const v000 = c(-1, -1, -1), v100 = c(1, -1, -1), v010 = c(-1, 1, -1), v110 = c(1, 1, -1);
  const v001 = c(-1, -1, 1), v101 = c(1, -1, 1), v011 = c(-1, 1, 1), v111 = c(1, 1, 1);
  const aquaGlow: [number, number, number, number] = [0.28, 0.96, 0.84, 0.96];
  const innerDiag: [number, number, number, number] = [0.48, 0.92, 0.78, 0.46];
  const edges: [Vec3, Vec3][] = [
    [v000, v100], [v000, v010], [v000, v001],
    [v100, v110], [v100, v101],
    [v010, v110], [v010, v011],
    [v001, v101], [v001, v011],
    [v110, v111], [v101, v111], [v011, v111],
  ];
  for (const [p, q] of edges) lb.pushRibbon(p, q, 2.35, 0, aquaGlow);
  // Subtle internal crosshairs marking the empty lattice node center
  lb.pushRibbon([cx - s * 0.55, cy, cz], [cx + s * 0.55, cy, cz], 1.3, 0, innerDiag);
  lb.pushRibbon([cx, cy - s * 0.55, cz], [cx, cy + s * 0.55, cz], 1.3, 0, innerDiag);
  lb.pushRibbon([cx, cy, cz - s * 0.55], [cx, cy, cz + s * 0.55], 1.3, 0, innerDiag);
}

/** 3D crystalline octahedral lock cage when CALM gamma >= 2.50. */
function addCrystallineLockCage(
  lb: LayerBuilder,
  cx: number, cy: number, cz: number,
  r: number,
): void {
  const s = r * 1.72;
  const px: Vec3 = [cx + s, cy, cz], nx: Vec3 = [cx - s, cy, cz];
  const py: Vec3 = [cx, cy + s, cz], ny: Vec3 = [cx, cy - s, cz];
  const pz: Vec3 = [cx, cy, cz + s], nz: Vec3 = [cx, cy, cz - s];
  const col: [number, number, number, number] = [0.92, 0.36, 0.12, 0.92];
  const edges: [Vec3, Vec3][] = [
    [py, px], [py, nx], [py, pz], [py, nz],
    [ny, px], [ny, nx], [ny, pz], [ny, nz],
    [px, pz], [pz, nx], [nx, nz], [nz, px],
  ];
  for (const [a, b] of edges) lb.pushRibbon(a, b, 1.8, 0, col);
}

/** Translucent coordination tetrahedron (PS4 / SiO4) + crisp edges. */
function addTetrahedronOverlay(
  lb: LayerBuilder,
  pts: [Vec3, Vec3, Vec3, Vec3],
  faceRgba: readonly [number, number, number, number],
  edgeRgba: readonly [number, number, number, number],
): void {
  const cx = (pts[0][0] + pts[1][0] + pts[2][0] + pts[3][0]) * 0.25;
  const cy = (pts[0][1] + pts[1][1] + pts[2][1] + pts[3][1]) * 0.25;
  const cz = (pts[0][2] + pts[1][2] + pts[2][2] + pts[3][2]) * 0.25;

  const faces: [number, number, number][] = [[0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3]];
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
  for (const [a, b] of edges) lb.pushRibbon(pts[a], pts[b], 1.5, 0, edgeRgba);
}

/** Draw 2/3/4-atom 3D metrology overlays (MIC distance chord, shaded 3D bond-angle sector, & dihedral planes). */
function addMetrology3DOverlays(
  lb: LayerBuilder,
  positions: Float32Array,
  atomicNumbers: ArrayLike<number>,
  metrology: TupleMetrologyResult,
  callouts: HudCallout[],
  pane: 'both' | 'left' | 'right',
): void {
  const { indices, pair, angle, dihedral } = metrology;
  if (indices.length === 0) return;

  // Highlight picked metrology atoms with crisp LIME halo rings
  for (const idx of indices) {
    const r = getElementSpec(atomicNumbers[idx]).displayRadius + 0.14;
    const cx = positions[3 * idx], cy = positions[3 * idx + 1], cz = positions[3 * idx + 2];
    const segs = 16;
    for (let s = 0; s < segs; s++) {
      const a0 = (s / segs) * Math.PI * 2;
      const a1 = ((s + 1) / segs) * Math.PI * 2;
      lb.pushRibbon(
        [cx + Math.cos(a0) * r, cy + Math.sin(a0) * r, cz],
        [cx + Math.cos(a1) * r, cy + Math.sin(a1) * r, cz],
        2.0, 0, [0.87, 0.97, 0.65, 0.92],
      );
    }
  }

  if (pair && indices.length === 2) {
    const p0: Vec3 = [positions[3 * pair.i], positions[3 * pair.i + 1], positions[3 * pair.i + 2]];
    const p1: Vec3 = [p0[0] + pair.micDelta[0], p0[1] + pair.micDelta[1], p0[2] + pair.micDelta[2]];
    lb.pushRibbon(p0, p1, 3.1, 0.24, [0.87, 0.97, 0.65, 0.98]);
    const symA = getElementSpec(atomicNumbers[pair.i]).symbol;
    const symB = getElementSpec(atomicNumbers[pair.j]).symbol;
    callouts.push({
      world: [(p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5, (p0[2] + p1[2]) * 0.5],
      text: `r(${symA}#${pair.i}–${symB}#${pair.j}) = ${pair.distanceA.toFixed(3)} Å${pair.crossed ? ' [MIC]' : ''}`,
      tone: 'lime',
      pane,
    });
  }

  if (angle && indices.length === 3) {
    const vb: Vec3 = [positions[3 * angle.vertexB], positions[3 * angle.vertexB + 1], positions[3 * angle.vertexB + 2]];
    const pa: Vec3 = [vb[0] + angle.vecBa[0], vb[1] + angle.vecBa[1], vb[2] + angle.vecBa[2]];
    const pc: Vec3 = [vb[0] + angle.vecBc[0], vb[1] + angle.vecBc[1], vb[2] + angle.vecBc[2]];
    lb.pushRibbon(vb, pa, 2.8, 0.22, [0.48, 0.90, 0.76, 0.96]);
    lb.pushRibbon(vb, pc, 2.8, 0.22, [0.48, 0.90, 0.76, 0.96]);

    // Shaded 3D bond-angle sector fan + outer arc
    const ua = vec3Norm(angle.vecBa);
    const uc = vec3Norm(angle.vecBc);
    const arcR = Math.max(0.45, Math.min(1.15, 0.45 * Math.min(angle.armBaA, angle.armBcA)));
    let planeN = vec3Cross(ua, uc);
    const nLen = Math.hypot(planeN[0], planeN[1], planeN[2]);
    const ortho: Vec3 = nLen > 1e-5
      ? vec3Norm(vec3Cross(planeN, ua))
      : (Math.abs(ua[1]) < 0.9 ? vec3Norm(vec3Cross([0, 1, 0], ua)) : vec3Norm(vec3Cross([1, 0, 0], ua)));
    planeN = nLen > 1e-5 ? [planeN[0] / nLen, planeN[1] / nLen, planeN[2] / nLen] : [0, 0, 1];
    const rad = (angle.angleDeg * Math.PI) / 180;
    const segs = 16;
    let prevArc: Vec3 | null = null;
    for (let s = 0; s <= segs; s++) {
      const th = (s / segs) * rad;
      const ca = Math.cos(th), sa = Math.sin(th);
      const cur: Vec3 = [
        vb[0] + (ua[0] * ca + ortho[0] * sa) * arcR,
        vb[1] + (ua[1] * ca + ortho[1] * sa) * arcR,
        vb[2] + (ua[2] * ca + ortho[2] * sa) * arcR,
      ];
      if (prevArc) {
        lb.pushRibbon(prevArc, cur, 2.4, 0, [0.87, 0.97, 0.65, 0.96]);
        lb.pushTriangle(vb, prevArc, cur, planeN, [0.48, 0.92, 0.76, 0.28], true);
      }
      prevArc = cur;
    }

    const midTh = rad * 0.5;
    const midPt: Vec3 = [
      vb[0] + (ua[0] * Math.cos(midTh) + ortho[0] * Math.sin(midTh)) * (arcR * 1.15),
      vb[1] + (ua[1] * Math.cos(midTh) + ortho[1] * Math.sin(midTh)) * (arcR * 1.15),
      vb[2] + (ua[2] * Math.cos(midTh) + ortho[2] * Math.sin(midTh)) * (arcR * 1.15),
    ];
    callouts.push({
      world: midPt,
      text: `θ(#${angle.a}–#${angle.vertexB}–#${angle.c}) = ${angle.angleDeg.toFixed(1)}°`,
      tone: 'aqua',
      pane,
    });
  }

  if (dihedral && indices.length === 4) {
    const pb: Vec3 = [positions[3 * dihedral.b], positions[3 * dihedral.b + 1], positions[3 * dihedral.b + 2]];
    const pa: Vec3 = [pb[0] + dihedral.vecBa[0], pb[1] + dihedral.vecBa[1], pb[2] + dihedral.vecBa[2]];
    const pc: Vec3 = [pb[0] + dihedral.vecBc[0], pb[1] + dihedral.vecBc[1], pb[2] + dihedral.vecBc[2]];
    const pd: Vec3 = [pc[0] + dihedral.vecCd[0], pc[1] + dihedral.vecCd[1], pc[2] + dihedral.vecCd[2]];

    lb.pushRibbon(pa, pb, 2.5, 0.22, [0.48, 0.90, 0.76, 0.92]);
    lb.pushRibbon(pb, pc, 3.2, 0, [0.87, 0.97, 0.65, 0.98]);
    lb.pushRibbon(pc, pd, 2.5, 0.22, [1.0, 0.69, 0.44, 0.92]);

    // Shaded 3D dihedral torsion half-planes around central b-c bond axis
    const axis = vec3Norm(dihedral.vecBc);
    const projPerp = (v: Vec3): Vec3 => {
      const d = vec3Dot(v, axis);
      return [v[0] - axis[0] * d, v[1] - axis[1] * d, v[2] - axis[2] * d];
    };
    const w1Raw = projPerp(dihedral.vecBa);
    const w2Raw = projPerp(dihedral.vecCd);
    const l1 = Math.hypot(w1Raw[0], w1Raw[1], w1Raw[2]);
    const l2 = Math.hypot(w2Raw[0], w2Raw[1], w2Raw[2]);
    if (l1 > 1e-4 && l2 > 1e-4) {
      const wing = 0.88;
      const w1: Vec3 = [(w1Raw[0] / l1) * wing, (w1Raw[1] / l1) * wing, (w1Raw[2] / l1) * wing];
      const w2: Vec3 = [(w2Raw[0] / l2) * wing, (w2Raw[1] / l2) * wing, (w2Raw[2] / l2) * wing];
      const n1 = vec3Norm(vec3Cross(axis, w1));
      const n2 = vec3Norm(vec3Cross(axis, w2));
      const p1b: Vec3 = [pb[0] + w1[0], pb[1] + w1[1], pb[2] + w1[2]];
      const p1c: Vec3 = [pc[0] + w1[0], pc[1] + w1[1], pc[2] + w1[2]];
      const p2b: Vec3 = [pb[0] + w2[0], pb[1] + w2[1], pb[2] + w2[2]];
      const p2c: Vec3 = [pc[0] + w2[0], pc[1] + w2[1], pc[2] + w2[2]];
      lb.pushQuad(pb, pc, p1c, p1b, n1, n1, n1, n1, [0.48, 0.90, 0.76, 0.25], true);
      lb.pushQuad(pb, pc, p2c, p2b, n2, n2, n2, n2, [1.0, 0.69, 0.44, 0.25], true);
      lb.pushRibbon(p1b, p1c, 1.6, 0, [0.48, 0.90, 0.76, 0.75]);
      lb.pushRibbon(p2b, p2c, 1.6, 0, [1.0, 0.69, 0.44, 0.75]);
    }

    const sign = dihedral.dihedralDeg >= 0 ? '+' : '';
    callouts.push({
      world: [(pb[0] + pc[0]) * 0.5, (pb[1] + pc[1]) * 0.5 + 0.35, (pb[2] + pc[2]) * 0.5],
      text: `φ(#${dihedral.a}–#${dihedral.b}–#${dihedral.c}–#${dihedral.d}) = ${sign}${dihedral.dihedralDeg.toFixed(1)}°`,
      tone: 'apricot',
      pane,
    });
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
        row.push({ p: [center[0] + ux * rx, center[1] + uy * ry, center[2] + uz * rz], n });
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
    for (let m = 0; m < 8; m++) {
      const phi = (m / 8) * Math.PI * 2;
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
    const v = (i / zSegs) * 2 - 1;
    const y = v * halfHeight;
    const rad = Math.sqrt(throatR * throatR + (y * flare) * (y * flare));
    const row: { p: Vec3; n: Vec3 }[] = [];
    for (let j = 0; j <= rSegs; j++) {
      const phi = (j / rSegs) * Math.PI * 2;
      const x = rad * Math.cos(phi);
      const z = rad * Math.sin(phi);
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
  for (let k = 0; k < 12; k++) {
    const phi0 = (k / 12) * Math.PI * 2;
    const twist = Math.atan((halfHeight * flare) / throatR) * 2;
    const topR = Math.sqrt(throatR * throatR + (halfHeight * flare) ** 2);
    const pTop: Vec3 = [center[0] + topR * Math.cos(phi0 + twist * 0.5), center[1] + halfHeight, center[2] + topR * Math.sin(phi0 + twist * 0.5)];
    const pBot: Vec3 = [center[0] + topR * Math.cos(phi0 - twist * 0.5), center[1] - halfHeight, center[2] + topR * Math.sin(phi0 - twist * 0.5)];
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
  return { min: [minX, minY, minZ], max: [maxX, maxY, maxZ], atomPadRadius };
}

// ─── Colormap Per-Atom Color & 16-Bin Colorbar Histogram Builder ─────────

interface ComputedAtomColormap {
  linColors: Float32Array; // 3 * nAtoms linear RGB
  colorbar: ColorbarSpec | null;
}

function computeAtomColorsAndBar(
  mode: ColormapMode,
  n: number,
  atomicNumbers: ArrayLike<number>,
  calmGamma: Float32Array,
  t4Mag: Float32Array,
  dispMag: Float32Array,
  forceProxy: Float32Array,
  coordination: Uint16Array,
  phases: Uint8Array | null,
  ws: WignerSeitzAnalysis | null,
  calmThreshold = 1.2,
): ComputedAtomColormap {
  const linColors = new Float32Array(n * 3);
  if (mode === 'species' || n === 0) {
    for (let i = 0; i < n; i++) {
      const lin = getElementSpec(atomicNumbers[i]).linear;
      linColors[3 * i] = lin[0];
      linColors[3 * i + 1] = lin[1];
      linColors[3 * i + 2] = lin[2];
    }
    return { linColors, colorbar: null };
  }

  const hist = new Float32Array(16);

  if (mode === 'crystal_phase') {
    const ph = phases ?? new Uint8Array(n).fill(5);
    for (let i = 0; i < n; i++) {
      const p = ph[i];
      const srgb = phaseIndexToRgb(p);
      const lin = srgbToLinear(srgb);
      linColors[3 * i] = lin[0];
      linColors[3 * i + 1] = lin[1];
      linColors[3 * i + 2] = lin[2];
      // Map category p in 0..5 onto the matching swatch columns of the 16-bin spark-histogram
      const bLo = Math.ceil((p * 16) / 6);
      const bHi = Math.max(bLo, Math.ceil(((p + 1) * 16) / 6) - 1);
      for (let b = bLo; b <= Math.min(15, bHi); b++) hist[b] += 1;
    }
    return {
      linColors,
      colorbar: { mode, label: 'Crystal Phase (CNA)', unit: 'structure', minVal: 0, maxVal: 5, histogram: hist },
    };
  }

  if (mode === 'wigner_seitz') {
    const roles = ws ? ws.roles : new Uint8Array(n);
    for (let i = 0; i < n; i++) {
      const r = roles[i];
      const lin = srgbToLinear(defectRoleToRgb(r));
      linColors[3 * i] = lin[0];
      linColors[3 * i + 1] = lin[1];
      linColors[3 * i + 2] = lin[2];
      for (let b = r * 4; b < r * 4 + 4; b++) hist[b] += 1;
    }
    const vacCount = ws ? ws.vacancies.length : 0;
    for (let b = 12; b < 16; b++) hist[b] += vacCount;
    return {
      linColors,
      colorbar: { mode, label: 'Wigner–Seitz Occupancy', unit: `${vacCount} vac`, minVal: 0, maxVal: 3, histogram: hist },
    };
  }

  let values: ArrayLike<number>;
  let label = '';
  let unit = '';
  let minVal = 0;
  let maxVal = 1;
  let threshold: number | null = null;

  if (mode === 'calm_gamma') {
    values = calmGamma;
    label = 'CALM Trust γ';
    unit = 'σ';
    let mx = 0;
    for (let i = 0; i < n; i++) if (calmGamma[i] > mx) mx = calmGamma[i];
    minVal = 0;
    maxVal = Math.max(2.5, mx);
    threshold = calmThreshold;
  } else if (mode === 't4_force') {
    values = t4Mag;
    label = '|ΔF_T4| Force Error';
    unit = 'eV/Å';
    let mx = 0;
    for (let i = 0; i < n; i++) if (t4Mag[i] > mx) mx = t4Mag[i];
    minVal = 0;
    maxVal = Math.max(1e-3, mx);
  } else if (mode === 'displacement') {
    values = dispMag;
    label = 'MIC Displacement |Δr|';
    unit = 'Å';
    let mx = 0;
    for (let i = 0; i < n; i++) if (dispMag[i] > mx) mx = dispMag[i];
    minVal = 0;
    maxVal = Math.max(0.05, mx);
  } else if (mode === 'force_mag') {
    values = forceProxy;
    label = 'Force Magnitude |F|';
    unit = 'eV/Å';
    let mx = 0;
    for (let i = 0; i < n; i++) if (forceProxy[i] > mx) mx = forceProxy[i];
    minVal = 0;
    maxVal = Math.max(0.01, mx);
  } else {
    // 'coordination'
    values = coordination;
    label = 'Coordination CN';
    unit = 'bonds';
    let mn = Infinity, mx = 0;
    for (let i = 0; i < n; i++) {
      if (coordination[i] < mn) mn = coordination[i];
      if (coordination[i] > mx) mx = coordination[i];
    }
    minVal = Number.isFinite(mn) ? Math.max(0, mn - 1) : 0;
    maxVal = Math.max(minVal + 2, mx + 1);
  }

  const span = Math.max(1e-9, maxVal - minVal);
  for (let i = 0; i < n; i++) {
    const v = Number(values[i]) || 0;
    const fb = getElementSpec(atomicNumbers[i]).srgb;
    const srgb = mapScalarToRgb(mode, v, minVal, maxVal, fb);
    const lin = srgbToLinear(srgb);
    linColors[3 * i] = lin[0];
    linColors[3 * i + 1] = lin[1];
    linColors[3 * i + 2] = lin[2];
    const bin = Math.min(15, Math.max(0, Math.floor(((v - minVal) / span) * 16)));
    hist[bin] += 1;
  }

  return {
    linColors,
    colorbar: { mode, label, unit, minVal, maxVal, threshold, histogram: hist },
  };
}

// ─── Periodic Bond Drawing (Interior Full Cylinders + Boundary Half-Stubs) ─

function addPeriodicBonds(
  lb: LayerBuilder,
  positions: Float32Array,
  linColors: Float32Array,
  bonds: PerceivedBondGraph,
  visibleMask: Uint8Array | null,
  opaqueMask: Uint8Array | null,
  baseIndices?: Int32Array | null,
  baseRadius = 0.135,
): void {
  for (let k = 0; k < bonds.count; k++) {
    const a = bonds.pairs[2 * k];
    const b = bonds.pairs[2 * k + 1];
    if (visibleMask && (!visibleMask[a] || !visibleMask[b])) continue;
    // In X-Ray bulk mode, suppress bulk-to-bulk opaque bonds so interior defects pop clearly
    if (opaqueMask && !opaqueMask[a] && !opaqueMask[b]) continue;

    const kind = bonds.kinds[k];
    const r = baseRadius * (BOND_KIND_RADIUS_SCALE[kind] ?? 1.0);
    const style = BOND_KIND_STYLE_CODE[kind] ?? 3.0;
    const ca = baseIndices ? baseIndices[a] : a;
    const cb = baseIndices ? baseIndices[b] : b;
    const linA: [number, number, number] = [linColors[3 * ca], linColors[3 * ca + 1], linColors[3 * ca + 2]];
    const linB: [number, number, number] = [linColors[3 * cb], linColors[3 * cb + 1], linColors[3 * cb + 2]];

    const ax = positions[3 * a], ay = positions[3 * a + 1], az = positions[3 * a + 2];
    const bx = positions[3 * b], by = positions[3 * b + 1], bz = positions[3 * b + 2];

    if (bonds.crossed[k]) {
      // Draw two periodic boundary half-bond stubs using exact MIC bond vector!
      const hx = bonds.micVectors[3 * k] * 0.5;
      const hy = bonds.micVectors[3 * k + 1] * 0.5;
      const hz = bonds.micVectors[3 * k + 2] * 0.5;
      const linMid: [number, number, number] = [
        (linA[0] + linB[0]) * 0.5,
        (linA[1] + linB[1]) * 0.5,
        (linA[2] + linB[2]) * 0.5,
      ];
      if (!opaqueMask || opaqueMask[a]) {
        lb.pushBond(ax, ay, az, r, ax + hx, ay + hy, az + hz, r * 0.92, linA, style, linMid, 1.0, false);
      }
      if (!opaqueMask || opaqueMask[b]) {
        lb.pushBond(bx, by, bz, r, bx - hx, by - hy, bz - hz, r * 0.92, linB, style, linMid, 1.0, false);
      }
    } else {
      lb.pushBond(ax, ay, az, r, bx, by, bz, r, linA, style, linB, 1.0, false);
    }
  }
}

// ─── 1. LPT1 / LPT2 Trajectory Observatory Builder ───────────────────────

// Playback reuses a decoded trajectory. Live updates replace it, even when
// the initial structure is identical and only later keyframes have changed.
const rank = new WeakMap<Lpt1Trajectory, readonly number[]>();

function findTopMovingAtoms(traj: Lpt1Trajectory): readonly number[] {
  const hit = rank.get(traj);
  if (hit) return hit;

  const branch = traj.active.length > 1 ? traj.active : traj.passive;
  if (branch.length < 2 || traj.nAtoms === 0) return [];
  const first = branch[0].pos;
  const tc = parseTriclinicCell(branch[0].cell, pbcBitsToMask(traj.pbc));
  const buf = new Float64Array(7);
  const travel = new Float32Array(traj.nAtoms);
  for (let k = 1; k < branch.length; k++) {
    const pos = branch[k].pos;
    for (let i = 0; i < traj.nAtoms; i++) {
      const d = Math.sqrt(
        micDeltaInto(tc, first[3 * i], first[3 * i + 1], first[3 * i + 2], pos[3 * i], pos[3 * i + 1], pos[3 * i + 2], buf),
      );
      if (d > travel[i]) travel[i] = d;
    }
  }
  const scored: { i: number; d: number }[] = [];
  for (let i = 0; i < traj.nAtoms; i++) {
    if (travel[i] > 0.12) scored.push({ i, d: travel[i] });
  }
  scored.sort((a, b) => b.d - a.d);
  const maxTracked = 6;
  const indices = scored.slice(0, maxTracked).map((s) => s.i);
  rank.set(traj, indices);
  return indices;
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
      if (segLen < 1e-4 || segLen > 6.5) continue;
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
  activeCell: Float32Array,
  pbcMask: [boolean, boolean, boolean],
  state: LupiStateProp,
  callouts: HudCallout[],
  pane: 'both' | 'left' | 'right',
  drawActiveArch: boolean,
  drawFailureCurves: boolean,
  extraBoundsPts: Vec3[],
): void {
  const tetras = detectCoordinationTetrahedra(activePos, traj.atomicNumbers, traj.nAtoms, activeCell, pbcMask);
  for (const tet of tetras) {
    addTetrahedronOverlay(
      lb,
      tet.vertices,
      tet.kind === 'PS4' ? [0.035, 0.416, 0.369, 0.24] : [0.16, 0.52, 0.68, 0.22],
      [0.475, 0.902, 0.761, 0.62],
    );
  }

  const branch = traj.active.length >= 2 ? traj.active : traj.passive;
  let startPt: Vec3 = [-1.8, 0, 0];
  let endPt: Vec3 = [1.8, 0, 0];
  let foundHop = false;

  if (branch.length >= 2) {
    let bestLi = -1;
    let bestDist = 0;
    const kfStart = branch[0].pos;
    const kfEnd = branch[branch.length - 1].pos;
    const tc = parseTriclinicCell(activeCell, pbcMask);
    const buf = new Float64Array(7);
    let bestVec: Vec3 = [0, 0, 0];
    for (let i = 0; i < traj.nAtoms; i++) {
      const isLi = traj.atomicNumbers[i] === 3;
      const d = Math.sqrt(
        micDeltaInto(tc, kfStart[3 * i], kfStart[3 * i + 1], kfStart[3 * i + 2], kfEnd[3 * i], kfEnd[3 * i + 1], kfEnd[3 * i + 2], buf),
      );
      const score = isLi ? d * 2.5 : d;
      if (score > bestDist && d > 0.2 && d < 8.5) {
        bestDist = score;
        bestLi = i;
        bestVec = [buf[0], buf[1], buf[2]];
      }
    }
    if (bestLi >= 0) {
      startPt = [kfStart[3 * bestLi], kfStart[3 * bestLi + 1], kfStart[3 * bestLi + 2]];
      endPt = [startPt[0] + bestVec[0], startPt[1] + bestVec[1], startPt[2] + bestVec[2]];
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

  const chord: Vec3 = [endPt[0] - startPt[0], endPt[1] - startPt[1], endPt[2] - startPt[2]];
  const chordLen = Math.max(1.2, Math.hypot(chord[0], chord[1], chord[2]));
  const chordDir = vec3Norm(chord);
  const rawUp: Vec3 = Math.abs(chordDir[1]) < 0.88 ? [0, 1, 0] : [0, 0, 1];
  const side = vec3Norm(vec3Cross(chordDir, rawUp));
  const archUp = vec3Norm(vec3Cross(side, chordDir));

  const baseLift = 0.65;
  const archPeakA = Math.min(2.4, Math.max(1.15, chordLen * 0.46));
  const sinkTroughA = -archPeakA * (4.64 / 58.5) * 2.4;
  const samples = 24;

  const buildArchCurve = (peakHeight: number, lateralShift: number): Vec3[] => {
    const pts: Vec3[] = [];
    for (let s = 0; s <= samples; s++) {
      const u = s / samples;
      const elev = baseLift + peakHeight * Math.pow(Math.sin(Math.PI * u), 2);
      pts.push([
        startPt[0] + chord[0] * u + archUp[0] * elev + side[0] * lateralShift,
        startPt[1] + chord[1] * u + archUp[1] * elev + side[1] * lateralShift,
        startPt[2] + chord[2] * u + archUp[2] * elev + side[2] * lateralShift,
      ]);
    }
    return pts;
  };

  lb.pushRibbon(startPt, [startPt[0] + archUp[0] * baseLift, startPt[1] + archUp[1] * baseLift, startPt[2] + archUp[2] * baseLift], 1.5, 0.18, [0.475, 0.902, 0.761, 0.55]);
  lb.pushRibbon(endPt, [endPt[0] + archUp[0] * baseLift, endPt[1] + archUp[1] * baseLift, endPt[2] + archUp[2] * baseLift], 1.5, 0.18, [0.475, 0.902, 0.761, 0.55]);

  if (drawActiveArch) {
    const fp64Curve = buildArchCurve(archPeakA, 0);
    addCurveTube(lb, fp64Curve, 0.085, () => [0.475, 0.902, 0.761, 1.0], false);
    const apex = fp64Curve[Math.floor(samples / 2)];
    extraBoundsPts.push(apex);
    callouts.push({ world: apex, text: 'FP64 Saddle +58.5 meV', tone: 'aqua', pane });
  }

  if (drawFailureCurves) {
    if (state.supercell_100k_scale) {
      const plankCurve = buildArchCurve(0.0, 0.14);
      addCurveTube(lb, plankCurve, 0.082, () => [1.0, 0.694, 0.435, 1.0], false);
      const midPlank = plankCurve[Math.floor(samples / 2)];
      extraBoundsPts.push(midPlank);
      callouts.push({ world: midPlank, text: '100k FP32 0.0 meV (Erased)', tone: 'apricot', pane });
    }
    const chgnetCurve = buildArchCurve(sinkTroughA, -0.14);
    addCurveTube(lb, chgnetCurve, 0.072, () => [0.78, 0.28, 0.09, 1.0], false);
    const trough = chgnetCurve[Math.floor(samples / 2)];
    extraBoundsPts.push(trough);
    callouts.push({ world: trough, text: 'CHGNet −4.64 meV', tone: 'rust', pane });
  }
}

function buildPairTrajectorySeries(
  traj: Lpt1Trajectory,
  i: number,
  j: number,
): PairTrajectorySeries | null {
  const branch = traj.active.length > 0 ? traj.active : traj.passive;
  if (branch.length < 2 || i < 0 || j < 0 || i >= traj.nAtoms || j >= traj.nAtoms || i === j) return null;
  const pbcMask = pbcBitsToMask(traj.pbc);
  const m = branch.length;
  const steps = new Float32Array(m);
  const values = new Float32Array(m);
  let minA = Infinity;
  let maxA = -Infinity;
  for (let k = 0; k < m; k++) {
    const kf = branch[k];
    steps[k] = kf.step;
    const pm = measurePairMic(kf.pos, traj.nAtoms, i, j, kf.cell, pbcMask);
    const d = pm ? pm.distanceA : 0;
    values[k] = d;
    if (d < minA) minA = d;
    if (d > maxA) maxA = d;
  }
  return { i, j, steps, values, minA, maxA };
}

function computeAtomSpotlightFlag(
  spec: PtxSpotlightSpec | null,
  idx: number,
  z: number,
  calmGamma: number,
  calmCut: number,
  t4Val: number,
  t4Cut: number,
  coord: number,
  wsRole: number,
): boolean {
  if (!spec) return false;
  switch (spec.domain) {
    case 'calm_refusal':
      return calmGamma >= calmCut || wsRole !== DEFECT_ROLE_BULK;
    case 'spline_tensorcore_force':
      return t4Val >= t4Cut || wsRole !== DEFECT_ROLE_BULK;
    case 'jepa_ternary':
      return calmGamma >= calmCut * 0.85 || coord !== 12;
    case 'hermite_csr_gather':
      return coord >= 4;
    case 'halide_electrolyte':
      return HALIDE_ELECTROLYTE_Z.has(z) || wsRole !== DEFECT_ROLE_BULK;
    case 'volcano_catalyst':
      return CATALYST_VOLCANO_Z.has(z) || coord <= 9;
    case 'mof_selectivity':
      return MOF_DAC_Z.has(z);
    case 'voigt_born_strain':
      return true;
    case 'supercell_barrier':
    default:
      return (idx % 1) === 0;
  }
}

export function buildLpt1StageScene(
  traj: Lpt1Trajectory,
  problemProfile: string | undefined,
  state: LupiStateProp,
): BuiltStageScene {
  const sample = sampleLpt1HermiteAtStep(traj, state.step);
  const n = sample.nAtoms;
  const callouts: HudCallout[] = [];
  const extraBoundsPts: Vec3[] = [];
  const prof = (problemProfile || '').toLowerCase();
  const isNebBarrier =
    prof.includes('neb') ||
    prof.includes('barrier') ||
    prof.includes('argyrodite') ||
    prof.includes('li6ps5cl');

  const pbcMask = pbcBitsToMask(sample.pbc);
  const tcActive = parseTriclinicCell(sample.activeCell, pbcMask);
  const hasValidCell = Boolean(tcActive && tcActive.inv && tcActive.volume > 1.0);
  const cellArg = hasValidCell ? sample.activeCell : null;

  const colormapMode: ColormapMode = state.colormap_mode ?? 'species';
  const supercellMode: SupercellMode = state.supercell_mode ?? '1x1x1';
  const bulkFilter: BulkFilterMode = state.bulk_filter ?? 'all';
  const isosurfaceMode: IsosurfaceMode = state.isosurface_mode ?? 'off';
  const isosurfaceLevel = Number.isFinite(state.isosurface_level) ? (state.isosurface_level as number) : 1.2;
  const measuredAtoms = Array.isArray(state.measured_atoms) ? state.measured_atoms : [];

  const activeBonds = perceiveBonds(sample.atomicNumbers, sample.activePos, n, undefined, cellArg, pbcMask);

  // Wigner–Seitz defect analysis vs Frame 0 (computed whenever defects, X-Ray bulk, or pocket export needed)
  const ws = analyzeWignerSeitz(
    traj.pos0,
    traj.atomicNumbers,
    n,
    traj.cell0,
    sample.activePos,
    n,
    cellArg,
    pbcMask,
  );

  // Local CNA crystal phase (computed on demand when crystal_phase colormap active)
  const phases = colormapMode === 'crystal_phase'
    ? classifyCrystalPhase(sample.activePos, n, cellArg, pbcMask)
    : null;

  // Displacement scalar: use active-vs-passive MIC disp if significant, otherwise MIC disp from Frame 0
  let maxArmDisp = 0;
  for (let i = 0; i < n; i++) if (sample.dispMag[i] > maxArmDisp) maxArmDisp = sample.dispMag[i];
  const dispForColor = maxArmDisp > 1e-3 ? sample.dispMag : ws.siteDistA;

  // Force magnitude proxy: |ΔF_T4| if available, else scaled local spring displacement restoring force
  let maxT4 = 0;
  for (let i = 0; i < n; i++) if (sample.t4Mag[i] > maxT4) maxT4 = sample.t4Mag[i];
  const forceProxy = new Float32Array(n);
  if (maxT4 > 1e-5) {
    forceProxy.set(sample.t4Mag);
  } else {
    for (let i = 0; i < n; i++) forceProxy[i] = ws.siteDistA[i] * 2.4;
  }

  const { linColors, colorbar } = computeAtomColorsAndBar(
    colormapMode,
    n,
    sample.atomicNumbers,
    sample.calmGamma,
    sample.t4Mag,
    dispForColor,
    forceProxy,
    activeBonds.coordination,
    phases,
    ws,
    isosurfaceLevel,
  );

  // Defect / salient atom classification for X-Ray Bulk & Defect-Pocket filtering
  const measuredSet = new Set(measuredAtoms);
  const trackedTrails = findTopMovingAtoms(traj).slice();
  const trackedSet = new Set(trackedTrails);
  if (state.selected_atom !== null && state.selected_atom >= 0 && state.selected_atom < n) {
    if (!trackedTrails.includes(state.selected_atom)) trackedTrails.push(state.selected_atom);
  }

  const isDefectOrSalient = new Uint8Array(n);
  const defectPocketIndices: number[] = [];
  for (let i = 0; i < n; i++) {
    const gamma = sample.hasCalm ? sample.calmGamma[i] : 0;
    const salient =
      ws.roles[i] !== DEFECT_ROLE_BULK ||
      gamma >= 1.15 ||
      trackedSet.has(i) ||
      i === state.selected_atom ||
      measuredSet.has(i);
    if (salient) {
      isDefectOrSalient[i] = 1;
      defectPocketIndices.push(i);
    }
  }
  // If trajectory frame has 0 defects in defect_pocket_only mode, keep top-CALM / central pocket visible
  if (bulkFilter === 'defect_pocket_only' && defectPocketIndices.length === 0 && n > 0) {
    let bestIdx = 0;
    let bestScore = -1;
    for (let i = 0; i < n; i++) {
      const sc = (sample.hasCalm ? sample.calmGamma[i] : 0) + sample.t4Mag[i] + ws.siteDistA[i];
      if (sc > bestScore) { bestScore = sc; bestIdx = i; }
    }
    isDefectOrSalient[bestIdx] = 1;
    defectPocketIndices.push(bestIdx);
  }

  const ptxSpec = resolvePtxSpotlightSpec(state.ptx_spotlight);
  const calmP70 = Math.max(0.45, magnitudePercentile(sample.calmGamma, 0.70));
  const t4P70 = Math.max(1e-4, magnitudePercentile(forceProxy, 0.70));
  const pulsePhase = (state.step % 20) / 20;

  // Supercell expansion ('1x1x1' | 'ghost_shell' | '2x2x2')
  const superExp = hasValidCell
    ? expandPeriodicSupercell(sample.activePos, sample.atomicNumbers, n, supercellMode, cellArg, pbcMask)
    : { ghosts: [], rep2x2x2: null };

  const renderPos = superExp.rep2x2x2 ? superExp.rep2x2x2.positions : sample.activePos;
  const renderZ = superExp.rep2x2x2 ? superExp.rep2x2x2.atomicNumbers : sample.atomicNumbers;
  const renderN = superExp.rep2x2x2 ? superExp.rep2x2x2.nAtoms : n;
  const baseIndices = superExp.rep2x2x2 ? superExp.rep2x2x2.baseIndices : null;
  const renderCell = superExp.rep2x2x2 ? superExp.rep2x2x2.superCell : sample.activeCell;
  const renderBonds = superExp.rep2x2x2
    ? perceiveBonds(renderZ, renderPos, renderN, undefined, renderCell, pbcMask)
    : activeBonds;
  const activeContact = bulkFilter === 'all'
    ? buildContactOcclusionTexture(renderPos, renderZ, renderN, hasValidCell ? renderCell : null, pbcMask)
    : null;

  const metrology = measuredAtoms.length >= 2
    ? evaluateTupleMetrology(sample.activePos, n, measuredAtoms, cellArg, pbcMask)
    : null;
  const pairSeries = metrology?.pair && measuredAtoms.length >= 2
    ? buildPairTrajectorySeries(traj, metrology.pair.i, metrology.pair.j)
    : null;
  const rdf = state.show_rdf
    ? computeRdf(sample.activePos, sample.atomicNumbers, n, cellArg, pbcMask)
    : null;

  const isoMesh = isosurfaceMode !== 'off'
    ? buildCachedTrajectoryIsosurface(
        traj,
        sample.activePos,
        sample.calmGamma,
        forceProxy,
        sample.activeCell,
        state.step,
        isosurfaceMode,
        isosurfaceLevel,
      )
    : null;

  const populateActiveLayer = (lb: LayerBuilder, includeGhostDiff: boolean, paneTag: 'both' | 'right') => {
    lb.contact = activeContact;
    const visibleMask = new Uint8Array(renderN);
    const opaqueMask = new Uint8Array(renderN);

    for (let ri = 0; ri < renderN; ri++) {
      const bi = baseIndices ? baseIndices[ri] : ri;
      const z = renderZ[ri];
      const spec = getElementSpec(z);
      const ax = renderPos[3 * ri], ay = renderPos[3 * ri + 1], az = renderPos[3 * ri + 2];
      const linCol: [number, number, number] = [
        linColors[3 * bi],
        linColors[3 * bi + 1],
        linColors[3 * bi + 2],
      ];

      const salient = isDefectOrSalient[bi] === 1;
      if (bulkFilter === 'defect_pocket_only' && !salient) {
        continue;
      }
      visibleMask[ri] = 1;

      if (bulkFilter === 'xray_bulk' && !salient) {
        // X-Ray Bulk: undisturbed lattice drops to 0.09 opacity Fresnel glass ghost!
        lb.pushAtomGhost(ax, ay, az, spec.displayRadius * 0.88, linCol, 0.09);
        continue;
      }

      opaqueMask[ri] = 1;
      const gamma = sample.hasCalm ? sample.calmGamma[bi] : 0;
      const spotHit = computeAtomSpotlightFlag(
        ptxSpec,
        bi,
        z,
        gamma,
        calmP70,
        forceProxy[bi],
        t4P70,
        activeBonds.coordination[bi],
        ws.roles[bi],
      );
      const flags = spotHit ? 2.0 : 0.0;
      let emRgb: readonly [number, number, number] = spec.emission;
      let emInt = spec.emissionIntensity;
      if (ws.roles[bi] === DEFECT_ROLE_INTERSTITIAL && (bulkFilter !== 'all' || colormapMode === 'wigner_seitz')) {
        emRgb = RUST_LIN;
        emInt = Math.max(emInt, 0.32);
      } else if (spotHit && ptxSpec?.verdict === 'refuted') {
        emRgb = APRICOT_LIN;
        emInt = Math.max(emInt, 0.28);
      } else if (spotHit && ptxSpec?.verdict === 'verified') {
        emRgb = AQUA_LIN;
        emInt = Math.max(emInt, 0.16);
      }

      lb.pushAtomOpaque(
        ax, ay, az, spec.displayRadius,
        linCol,
        spec.metalness, spec.roughness, spec.subsurface, bi,
        emRgb, emInt, flags,
      );

      if (ri < n && includeGhostDiff && sample.hasPassive) {
        const px = sample.passivePos[3 * bi];
        const py = sample.passivePos[3 * bi + 1];
        const pz = sample.passivePos[3 * bi + 2];
        lb.pushAtomGhost(px, py, pz, spec.displayRadius * 0.96, APRICOT_LIN, 0.28);

        if (sample.dispMag[bi] > 0.025 && sample.dispMag[bi] < 9.0) {
          lb.pushBond(px, py, pz, 0.042, ax, ay, az, 0.105, AQUA_LIN, 4.0, RUST_LIN, 0.92, true);
        }
      }

      if (state.show_calm_halos && gamma > 0.02) {
        lb.pushHalo(ax, ay, az, spec.displayRadius, gamma, pulsePhase);
        if (gamma >= 2.50) {
          addCrystallineLockCage(lb, ax, ay, az, spec.displayRadius);
        }
      }
    }

    // Periodic ghost_shell boundary image atoms (within 3.2 Å of cell faces)
    if (superExp.ghosts.length > 0) {
      for (const gh of superExp.ghosts) {
        const spec = getElementSpec(gh.atomicNumber);
        const bi = gh.baseIndex;
        const linCol: [number, number, number] = [
          linColors[3 * bi],
          linColors[3 * bi + 1],
          linColors[3 * bi + 2],
        ];
        lb.pushAtomGhost(gh.x, gh.y, gh.z, spec.displayRadius * 0.92, linCol, 0.24);
      }
    }

    addPeriodicBonds(
      lb,
      renderPos,
      linColors,
      renderBonds,
      bulkFilter === 'defect_pocket_only' ? visibleMask : null,
      bulkFilter === 'xray_bulk' ? opaqueMask : null,
      baseIndices,
    );

    // Wigner–Seitz empty-site AQUA wireframe vacancy cubes on SLOT_RIBBON
    if (ws.vacancies.length > 0 && (colormapMode === 'wigner_seitz' || bulkFilter !== 'all' || ws.vacancies.length <= 16)) {
      const maxCubes = Math.min(ws.vacancies.length, 48);
      for (let v = 0; v < maxCubes; v++) {
        const vac = ws.vacancies[v];
        const rVac = getElementSpec(vac.atomicNumber).displayRadius * 0.85;
        addVacancyWireframeCube(lb, vac.position[0], vac.position[1], vac.position[2], rVac);
      }
      if (colormapMode === 'wigner_seitz' || bulkFilter !== 'all') {
        const v0 = ws.vacancies[0];
        const sym = getElementSpec(v0.atomicNumber).symbol;
        callouts.push({
          world: v0.position,
          text: ws.vacancies.length === 1
            ? `W–S Vacancy (${sym}#${v0.siteIndex})`
            : `${ws.vacancies.length} W–S Vacancies · ${ws.interstitialIndices.length} Interstitials`,
          tone: 'aqua',
          pane: paneTag,
        });
      }
    }

    // 3D Volumetric Marching-Tetrahedra Isosurface in SLOT_MESH_TR
    if (isoMesh && isoMesh.vertexCount > 0) {
      lb.appendTranslucentMeshBuffer(isoMesh.meshBuffer);
    }

    if (state.show_unit_cell) {
      const cellCorners = addTriclinicCellWireframe(
        lb,
        renderCell,
        renderPos,
        renderN,
        [0.475, 0.902, 0.761, 0.48],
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
          if (bulkFilter === 'defect_pocket_only' && !isDefectOrSalient[i]) continue;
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

    // Periodic MIC minimum-pair collision chord (< 1.85 Å)
    const checkPos = includeGhostDiff && sample.hasPassive ? sample.passivePos : sample.activePos;
    const minActive = findMinPairDistance(sample.activePos, n, cellArg, pbcMask);
    const minCheck = includeGhostDiff && sample.hasPassive
      ? findMinPairDistance(checkPos, n, hasValidCell ? sample.passiveCell : null, pbcMask)
      : minActive;
    const chosen =
      minCheck && minActive
        ? (minCheck.distA <= minActive.distA ? { res: minCheck, pos: checkPos } : { res: minActive, pos: sample.activePos })
        : minCheck
          ? { res: minCheck, pos: checkPos }
          : minActive
            ? { res: minActive, pos: sample.activePos }
            : null;

    if (chosen && chosen.res.distA < 1.85) {
      const { i, distA, micVec } = chosen.res;
      const pA: Vec3 = [chosen.pos[3 * i], chosen.pos[3 * i + 1], chosen.pos[3 * i + 2]];
      const pB: Vec3 = [pA[0] + micVec[0], pA[1] + micVec[1], pA[2] + micVec[2]];
      lb.pushRibbon(pA, pB, 3.6, 0, [0.92, 0.30, 0.09, 0.96]);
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
        sample.activeCell,
        pbcMask,
        state,
        callouts,
        paneTag,
        true,
        paneTag === 'both',
        extraBoundsPts,
      );
    } else if (hasValidCell) {
      // Also render any PS4 / SiO4 coordination polyhedra present in general crystal trajectories
      const tetras = detectCoordinationTetrahedra(sample.activePos, sample.atomicNumbers, n, cellArg, pbcMask);
      for (const tet of tetras) {
        addTetrahedronOverlay(
          lb,
          tet.vertices,
          tet.kind === 'PS4' ? [0.035, 0.416, 0.369, 0.22] : [0.16, 0.52, 0.68, 0.20],
          [0.475, 0.902, 0.761, 0.56],
        );
      }
    }

    if (metrology) {
      addMetrology3DOverlays(lb, sample.activePos, sample.atomicNumbers, metrology, callouts, paneTag);
    }
  };

  const primaryBuilder = new LayerBuilder();
  let secondaryData: RenderLayerData | null = null;
  let pickGridSecondary: SpatialAtomGrid | null = null;

  if (state.mode === 'split_lockstep') {
    populateActiveLayer(primaryBuilder, false, 'right');

    const passiveBuilder = new LayerBuilder();
    const passCellArg = hasValidCell ? sample.passiveCell : null;
    const passiveBonds = perceiveBonds(sample.atomicNumbers, sample.passivePos, n, undefined, passCellArg, pbcMask);
    passiveBuilder.contact = buildContactOcclusionTexture(sample.passivePos, sample.atomicNumbers, n, passCellArg, pbcMask);

    const passLin = new Float32Array(n * 3);
    for (let i = 0; i < n; i++) {
      const spec = getElementSpec(sample.atomicNumbers[i]);
      passLin[3 * i] = spec.linear[0];
      passLin[3 * i + 1] = spec.linear[1];
      passLin[3 * i + 2] = spec.linear[2];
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
    addPeriodicBonds(passiveBuilder, sample.passivePos, passLin, passiveBonds, null, null, null);

    if (state.show_unit_cell) {
      addTriclinicCellWireframe(passiveBuilder, sample.passiveCell, sample.passivePos, n, [0.325, 0.502, 0.502, 0.52], 1.55);
    }

    if (state.show_trails && trackedTrails.length > 0) {
      const passiveBranch = traj.passive.length > 0 ? traj.passive : traj.active;
      addAtomTrailsForBranch(passiveBuilder, passiveBranch, sample.atomicNumbers, trackedTrails, sample.passivePos, state.step);
    }

    const minPassive = findMinPairDistance(sample.passivePos, n, passCellArg, pbcMask);
    if (minPassive && minPassive.distA < 1.85) {
      const { i, distA, micVec } = minPassive;
      const pA: Vec3 = [sample.passivePos[3 * i], sample.passivePos[3 * i + 1], sample.passivePos[3 * i + 2]];
      const pB: Vec3 = [pA[0] + micVec[0], pA[1] + micVec[1], pA[2] + micVec[2]];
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
        passiveBuilder, traj, sample.passivePos, sample.passiveCell, pbcMask,
        state, callouts, 'left', false, true, extraBoundsPts,
      );
    }

    secondaryData = passiveBuilder.finish();
    pickGridSecondary = buildSpatialAtomGrid(sample.passivePos, sample.atomicNumbers, n);
  } else {
    populateActiveLayer(primaryBuilder, state.mode === 'ghost_diff', 'both');
  }

  const boundInputs = superExp.rep2x2x2 ? [renderPos] : [traj.pos0];
  const bounds = computePositionsBounds(boundInputs, extraBoundsPts, 0.72);
  const pickGridPrimary = buildSpatialAtomGrid(renderPos, renderZ, renderN);

  const getAtomMeta = (rawIndex: number): SelectAtomPayload | null => {
    const index = baseIndices && rawIndex >= 0 && rawIndex < baseIndices.length ? baseIndices[rawIndex] : rawIndex;
    if (index < 0 || index >= n) return null;
    const z = sample.atomicNumbers[index];
    const spec = getElementSpec(z);
    return {
      index,
      atomic_number: z,
      symbol: spec.symbol,
      disp_a: Number(dispForColor[index].toFixed(5)),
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
    mapPickedAtom: baseIndices ? (rawIdx: number) => (rawIdx >= 0 && rawIdx < baseIndices.length ? baseIndices[rawIdx] : rawIdx) : null,
    getAtomMeta,
    colorbar,
    rdf,
    metrology,
    pairSeries,
    frameExport: {
      atomicNumbers: sample.atomicNumbers,
      positions: sample.activePos,
      cell: cellArg,
      pbc: hasValidCell ? pbcMask : [false, false, false],
      step: state.step,
      defectPocketIndices,
    },
    triclinicCell: tcActive,
    ptxBadge: ptxSpec
      ? { text: ptxSpec.badgeText, tone: ptxSpec.verdict === 'verified' ? 'aqua' : 'apricot' }
      : null,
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
    basis = [
      { fx: 0, fy: 0, fz: 0, sub: 0 },
      { fx: 0, fy: 0.5, fz: 0.5, sub: 1 },
      { fx: 0.5, fy: 0, fz: 0.5, sub: 1 },
      { fx: 0.5, fy: 0.5, fz: 0, sub: 0 },
    ];
  }

  const rawSites: { x: number; y: number; z: number; zElem: number; sub: number }[] = [];
  const halfBox = a0;
  for (let ix = 0; ix <= 2; ix++) {
    for (let iy = 0; iy <= 2; iy++) {
      for (let iz = 0; iz <= 2; iz++) {
        for (const site of basis) {
          const gx = ix + site.fx, gy = iy + site.fy, gz = iz + site.fz;
          if (gx > 2.001 || gy > 2.001 || gz > 2.001) continue;
          const x = gx * a0 - halfBox, y = gy * a0 - halfBox, z = gz * a0 - halfBox;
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

  const dispArr = new Float32Array(n);
  const calmArr = new Float32Array(n).fill(state.calm_gamma);
  const zeroArr = new Float32Array(n);
  for (let i = 0; i < n; i++) {
    atomicNumbers[i] = rawSites[i].zElem;
    restPos[3 * i] = rawSites[i].x;
    restPos[3 * i + 1] = rawSites[i].y;
    restPos[3 * i + 2] = rawSites[i].z;
    shearedPos[3 * i] = rawSites[i].x * sx;
    shearedPos[3 * i + 1] = rawSites[i].y * sy;
    shearedPos[3 * i + 2] = rawSites[i].z * sz;
    dispArr[i] = Math.hypot(
      shearedPos[3 * i] - restPos[3 * i],
      shearedPos[3 * i + 1] - restPos[3 * i + 1],
      shearedPos[3 * i + 2] - restPos[3 * i + 2],
    );
  }

  const shearedCell = new Float32Array([2 * a0 * sx, 0, 0, 0, 2 * a0 * sy, 0, 0, 0, 2 * a0 * sz]);
  const bonds = perceiveBonds(atomicNumbers, restPos, n);
  const contact = buildContactOcclusionTexture(shearedPos, atomicNumbers, n);
  const colormapMode: ColormapMode = state.colormap_mode ?? 'species';
  const phases = colormapMode === 'crystal_phase'
    ? classifyCrystalPhase(shearedPos, n, shearedCell, [true, true, true])
    : null;
  const ws = colormapMode === 'wigner_seitz'
    ? analyzeWignerSeitz(restPos, atomicNumbers, n, null, shearedPos, n, null)
    : null;
  const { linColors, colorbar } = computeAtomColorsAndBar(
    colormapMode, n, atomicNumbers, calmArr, zeroArr, dispArr, dispArr, bonds.coordination, phases, ws,
  );

  const ptxSpec = resolvePtxSpotlightSpec(state.ptx_spotlight);
  const measuredAtoms = Array.isArray(state.measured_atoms) ? state.measured_atoms : [];
  const metrology = measuredAtoms.length >= 2 ? evaluateTupleMetrology(shearedPos, n, measuredAtoms) : null;
  const rdf = state.show_rdf ? computeRdf(shearedPos, atomicNumbers, n, shearedCell, [true, true, true]) : null;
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
    const bulkFilter: BulkFilterMode = state.bulk_filter ?? 'all';
    for (let i = 0; i < n; i++) {
      const spec = getElementSpec(atomicNumbers[i]);
      const isAfmSubB = Boolean(scene.is_afm_b2 && rawSites[i].sub === 1);
      const linCol: [number, number, number] = colormapMode !== 'species'
        ? [linColors[3 * i], linColors[3 * i + 1], linColors[3 * i + 2]]
        : isAfmSubB
          ? [Math.min(1, spec.linear[0] * 0.72 + 0.25), spec.linear[1] * 0.85, Math.min(1, spec.linear[2] * 1.18 + 0.12)]
          : spec.linear;

      if (bulkFilter === 'xray_bulk' && i !== state.selected_atom && !measuredAtoms.includes(i)) {
        lb.pushAtomGhost(shearedPos[3 * i], shearedPos[3 * i + 1], shearedPos[3 * i + 2], spec.displayRadius * 0.86, linCol, 0.09);
        continue;
      }

      lb.pushAtomOpaque(
        shearedPos[3 * i], shearedPos[3 * i + 1], shearedPos[3 * i + 2],
        spec.displayRadius * 0.92,
        linCol,
        spec.metalness, spec.roughness, spec.subsurface, i,
        spec.emission, spec.emissionIntensity, ptxSpec ? 2.0 : 0,
      );

      if (showGhostRest && Math.abs(d) > 0.012) {
        lb.pushAtomGhost(restPos[3 * i], restPos[3 * i + 1], restPos[3 * i + 2], spec.displayRadius * 0.84, APRICOT_LIN, 0.22);
      }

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

    if ((state.bulk_filter ?? 'all') === 'all') {
      addPeriodicBonds(lb, shearedPos, linColors, bonds, null, null, null, 0.11);
    }

    if (state.show_unit_cell) {
      const restCell = new Float32Array([2 * a0, 0, 0, 0, 2 * a0, 0, 0, 0, 2 * a0]);
      addTriclinicCellWireframe(lb, restCell, restPos, n, [0.325, 0.502, 0.502, 0.42], 1.3, 0.28);

      const stable = showFp32Vectors && !showFp64Vectors ? scene.born_stable_fp32 : scene.born_stable_fp64;
      const boxCol: [number, number, number, number] = stable ? [0.475, 0.902, 0.761, 0.72] : [0.88, 0.31, 0.11, 0.86];
      const corners = addTriclinicCellWireframe(lb, shearedCell, shearedPos, n, boxCol, 2.0, 0);
      if (corners) extraPts.push(...corners);
    }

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
    ) => {
      const signedLen = Math.max(-arrowSpan * 1.35, Math.min(arrowSpan * 1.35, (valGpa / refScale) * arrowSpan)) * strainSign;
      const faceX = halfBox * sx + 0.32;
      const originPos: Vec3 = [faceX, yOffset, 0];
      const tipPos: Vec3 = [faceX - signedLen, yOffset, 0];
      if (Math.abs(signedLen) > 0.08) {
        lb.pushRibbon(originPos, tipPos, 3.4, 0, rgba);
        lb.pushRibbon([-faceX, yOffset, 0], [-faceX + signedLen, yOffset, 0], 3.4, 0, rgba);
        const faceY = halfBox * sy + 0.32;
        lb.pushRibbon([yOffset, faceY, 0], [yOffset, faceY + signedLen, 0], 3.0, 0, rgba);
      }
      const labelAnchor: Vec3 = [Math.max(faceX, tipPos[0]) + 0.25, yOffset, 0];
      extraPts.push(labelAnchor);
      callouts.push({ world: labelAnchor, text: `${labelPrefix}: ${valGpa.toFixed(1)} GPa`, tone, pane });
    };

    if (showFp64Vectors) {
      emitStiffnessPair(cp64, 0.48, [0.475, 0.902, 0.761, 0.96], 'C′ FP64', 'aqua');
      if (cpDft !== null && cpDft !== undefined && Number.isFinite(cpDft)) {
        emitStiffnessPair(cpDft, 0.0, [0.867, 0.965, 0.655, 0.92], 'C′ r²SCAN', 'lime');
      }
    }
    if (showFp32Vectors) {
      const flipped = (cp32 < 0 && cp64 > 0) || !scene.born_stable_fp32;
      emitStiffnessPair(
        cp32,
        -0.48,
        flipped ? [0.88, 0.30, 0.10, 0.98] : [1.0, 0.694, 0.435, 0.94],
        flipped ? 'C′ FP32 (Sign-Flipped)' : 'C′ FP32',
        flipped ? 'rust' : 'apricot',
      );
    }

    if (metrology) {
      addMetrology3DOverlays(lb, shearedPos, atomicNumbers, metrology, callouts, pane);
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
      return {
        index,
        atomic_number: z,
        symbol: spec.symbol,
        disp_a: Number(dispArr[index].toFixed(5)),
        t4_df_ev_a: 0,
        calm_gamma: Number(state.calm_gamma.toFixed(4)),
      };
    },
    colorbar,
    rdf,
    metrology,
    frameExport: {
      atomicNumbers,
      positions: shearedPos,
      cell: shearedCell,
      pbc: [true, true, true],
      step: state.step,
      defectPocketIndices: [],
    },
    triclinicCell: parseTriclinicCell(shearedCell, [true, true, true]),
    ptxBadge: ptxSpec
      ? { text: ptxSpec.badgeText, tone: ptxSpec.verdict === 'verified' ? 'aqua' : 'apricot' }
      : null,
  };
}

// ─── 3. Dimer Scene Builder (Dynamics Lab Ar2 Lennard-Jones Pair) ────────────

export function buildDimerStageScene(
  scene: DimerScene,
  state: LupiStateProp,
): BuiltStageScene {
  const z = scene.atomic_number > 0 ? scene.atomic_number : 18;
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

  const isRepulsive = rSigma < 1.06;
  const isEq = Math.abs(rSigma - 1.12246) < 0.08;
  const chordLin = isRepulsive ? RUST_LIN : (isEq ? AQUA_LIN : APRICOT_LIN);
  lb.pushBond(-rA * 0.5, 0, 0, 0.095, rA * 0.5, 0, 0, 0.095, chordLin, 2.0, chordLin, 0.95, false);

  const fStar = 24 * (2 * Math.pow(1 / Math.max(0.75, rSigma), 13) - Math.pow(1 / Math.max(0.75, rSigma), 7));
  const arrowLen = Math.max(-1.8, Math.min(1.8, Math.sign(fStar) * Math.log1p(Math.abs(fStar)) * 0.55));
  if (Math.abs(arrowLen) > 0.06) {
    lb.pushGlyph(-rA * 0.5 - Math.sign(arrowLen) * dispRadius * 0.6, 0, 0, 0.16, -arrowLen, 0, 0, Math.min(1, Math.abs(arrowLen) / 1.8));
    lb.pushGlyph(rA * 0.5 + Math.sign(arrowLen) * dispRadius * 0.6, 0, 0, 0.16, arrowLen, 0, 0, Math.min(1, Math.abs(arrowLen) / 1.8));
  }

  const wellBaseY = -2.2;
  const wellPts: Vec3[] = [];
  const sMin = 0.93;
  const sMax = 2.25;
  for (let k = 0; k <= 36; k++) {
    const s = sMin + (sMax - sMin) * (k / 36);
    const u = Math.min(1.6, Math.max(-1.0, 4 * (Math.pow(1 / s, 12) - Math.pow(1 / s, 6))));
    wellPts.push([(s - 1.45) * sigma * 0.95, wellBaseY + u * 1.15, 0]);
  }
  addCurveTube(
    lb,
    wellPts,
    0.055,
    (u) => (u < 0.2 ? [0.85, 0.30, 0.10, 0.95] : (u < 0.45 ? [0.475, 0.902, 0.761, 0.95] : [1.0, 0.694, 0.435, 0.9])),
    false,
  );
  lb.pushRibbon([wellPts[0][0], wellBaseY, 0], [wellPts[wellPts.length - 1][0], wellBaseY, 0], 1.2, 0.22, [0.325, 0.502, 0.502, 0.65]);

  const markerS = Math.max(sMin, Math.min(sMax, rSigma));
  const markerU = Math.min(1.6, Math.max(-1.0, uEps));
  lb.pushAtomOpaque((markerS - 1.45) * sigma * 0.95, wellBaseY + markerU * 1.15, 0, 0.22, AQUA_LIN, 0.2, 0.15, 0.4, -1, AQUA_LIN, 0.45, 0);

  const callouts: HudCallout[] = [
    {
      world: [0, dispRadius + 0.55, 0],
      text: `${spec.symbol}₂  r = ${rA.toFixed(2)} Å (${rSigma.toFixed(2)}σ) · U = ${uEps.toFixed(3)}ε`,
      tone: isRepulsive ? 'rust' : 'aqua',
      pane: 'both',
    },
  ];

  const measuredAtoms = Array.isArray(state.measured_atoms) ? state.measured_atoms : [];
  const metrology = measuredAtoms.length >= 2 ? evaluateTupleMetrology(pos, 2, measuredAtoms) : null;
  if (metrology) addMetrology3DOverlays(lb, pos, zArr, metrology, callouts, 'both');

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
    rdf: state.show_rdf ? computeRdf(pos, zArr, 2) : null,
    metrology,
    frameExport: {
      atomicNumbers: zArr,
      positions: pos,
      cell: null,
      pbc: [false, false, false],
      step: state.step,
      defectPocketIndices: [],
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
    addEllipsoidShell(lb, [0, 0, 0], zblR, zblR, zblR, [0.58, 0.18, 0.08, 0.20], [0.82, 0.34, 0.14, 0.55], 14, 24, 1.2, 0.20);

    if (showPassiveShell) {
      const breached = passiveR < zblR;
      addEllipsoidShell(
        lb, [0, 0, 0], passiveR, passiveR, passiveR,
        null, breached ? [0.94, 0.32, 0.10, 0.92] : [1.0, 0.694, 0.435, 0.82], 14, 24, 1.85, 0.24,
      );
      callouts.push({
        world: [-passiveR, passiveR * 0.45, 0],
        text: `Passive r_min ${passiveR.toFixed(2)} Å${breached ? ' (< 1.75 Å ZBL)' : ''}`,
        tone: breached ? 'rust' : 'apricot',
        pane,
      });
    }

    if (showActiveShell) {
      addEllipsoidShell(lb, [0, 0, 0], activeR, activeR, activeR, [0.32, 0.86, 0.69, 0.22], [0.475, 0.902, 0.761, 0.62], 18, 28, 1.35, 0);
      callouts.push({
        world: [activeR, activeR * 0.45, 0],
        text: `Active r_min ${activeR.toFixed(2)} Å`,
        tone: 'aqua',
        pane,
      });
    }

    const bornBase = outerR + 0.48;
    if (bornMin > 0) {
      const aniso = Math.min(1.28, 0.88 + Math.log1p(bornMin) * 0.075);
      addEllipsoidShell(
        lb, [0, 0, 0],
        bornBase * aniso, bornBase * 0.76, bornBase * (2.0 - aniso * 0.75),
        [0.62, 0.92, 0.58, 0.11], [0.867, 0.965, 0.655, 0.46], 14, 24, 1.2, 0,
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

    const ringPts: Vec3[] = [];
    for (let k = 0; k < 48; k++) {
      const a = (k / 48) * Math.PI * 2;
      ringPts.push([Math.cos(a) * ringR, 0, Math.sin(a) * ringR]);
    }
    const gammaCol: [number, number, number, number] =
      gamma >= 2.5 ? [0.88, 0.30, 0.10, 1.0] : (gamma >= 1.0 ? [1.0, 0.694, 0.435, 1.0] : [0.475, 0.902, 0.761, 1.0]);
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
  const ptxSpec = resolvePtxSpotlightSpec(state.ptx_spotlight);

  return {
    primary: primaryBuilder.finish(),
    secondary: secondaryData,
    bounds,
    callouts,
    pickGridPrimary: null,
    pickGridSecondary: null,
    getAtomMeta: null,
    ptxBadge: ptxSpec
      ? { text: ptxSpec.badgeText, tone: ptxSpec.verdict === 'verified' ? 'aqua' : 'apricot' }
      : null,
  };
}
