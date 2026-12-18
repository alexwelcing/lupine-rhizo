/**
 * Exact LPT1 binary trajectory decoder, SHA-256 initial commitment verifier,
 * URL fetch cache, and linear keyframe interpolator.
 *
 * LPT1 layout (little-endian, pad4(n) = (n + 3) & ~3):
 * - Header 32 B:
 *   0..4   magic = "LPT1"
 *   4..6   version: u16
 *   6..8   flags: u16 (1 = T4, 2 = CALM, 4 = CELL)
 *   8..10  n_atoms: u16
 *   10..12 n_passive: u16
 *   12..14 n_active: u16
 *   14..16 pbc: u16
 *   16..20 pos_scale_a: f32
 *   20..32 init_sha12: u8[12]
 * - Anchor:
 *   z: u8[n_atoms] padded to pad4(n_atoms)
 *   cell0: f32[9]
 *   pos0: f32[3 * n_atoms]
 * - Keyframes (n_passive then n_active):
 *   step: u16, reserved: u16, f_t4_max: f32, sha8: u8[8]
 *   optional cell: f32[9] (flags & 4)
 *   disp: i16[3 * n_atoms] padded to pad4(6 * n_atoms)
 *   optional t4_df: i8[3 * n_atoms] padded to pad4(3 * n_atoms) (flags & 1)
 *   optional calm_q: u8[n_atoms] padded to pad4(n_atoms) (flags & 2, gamma = q * 0.02)
 */

export const LPT1_FLAG_T4 = 1;
export const LPT1_FLAG_CALM = 2;
export const LPT1_FLAG_CELL = 4;

export interface Lpt1Keyframe {
  step: number;
  fT4Max: number;
  sha8Hex: string;
  cell: Float32Array; // length 9
  pos: Float32Array;  // length 3 * nAtoms (world Å)
  t4Df: Float32Array | null; // length 3 * nAtoms (eV/Å)
  calmGamma: Float32Array | null; // length nAtoms (gamma = q * 0.02)
}

export interface Lpt1Trajectory {
  version: number;
  flags: number;
  nAtoms: number;
  nPassive: number;
  nActive: number;
  pbc: number;
  posScaleA: number;
  initSha12Bytes: Uint8Array;
  initShaHex24: string;
  initShaAscii12: string | null;
  atomicNumbers: Uint8Array;
  cell0: Float32Array;
  pos0: Float32Array;
  passive: Lpt1Keyframe[];
  active: Lpt1Keyframe[];
  minStep: number;
  maxStep: number;
}

export interface SampledLpt1Frame {
  step: number;
  nAtoms: number;
  atomicNumbers: Uint8Array;
  pbc: number;
  activePos: Float32Array;
  passivePos: Float32Array;
  activeCell: Float32Array;
  passiveCell: Float32Array;
  t4Df: Float32Array; // length 3 * nAtoms
  t4Mag: Float32Array; // length nAtoms
  calmGamma: Float32Array; // length nAtoms
  dispMag: Float32Array; // |activePos - passivePos| per atom
  hasPassive: boolean;
  hasT4: boolean;
  hasCalm: boolean;
}

export function pad4(n: number): number {
  return (n + 3) & ~3;
}

function bytesToHex(bytes: Uint8Array): string {
  let out = '';
  for (let i = 0; i < bytes.length; i++) {
    out += bytes[i].toString(16).padStart(2, '0');
  }
  return out;
}

function tryAsciiHex12(bytes: Uint8Array): string | null {
  if (bytes.length !== 12) return null;
  let s = '';
  for (let i = 0; i < 12; i++) {
    const c = bytes[i];
    const isDigit = c >= 0x30 && c <= 0x39;
    const isLower = c >= 0x61 && c <= 0x66;
    const isUpper = c >= 0x41 && c <= 0x46;
    if (!isDigit && !isLower && !isUpper) return null;
    s += String.fromCharCode(c);
  }
  return s.toLowerCase();
}

export function decodeBase64Bytes(b64: string): Uint8Array {
  const cleaned = b64.replace(/\s+/g, '');
  if (typeof atob === 'function') {
    const bin = atob(cleaned);
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    return out;
  }
  const buf = (globalThis as unknown as { Buffer?: { from(s: string, e: string): Uint8Array } }).Buffer;
  if (buf) return new Uint8Array(buf.from(cleaned, 'base64'));
  throw new Error('Base64 decoder unavailable');
}

export function decodeLpt1(input: ArrayBuffer | Uint8Array): Lpt1Trajectory {
  const bytes = input instanceof Uint8Array ? input : new Uint8Array(input);
  if (bytes.byteLength < 32) {
    throw new Error(`LPT1 buffer too short (${bytes.byteLength} B < 32 B)`);
  }
  if (
    bytes[0] !== 0x4c ||
    bytes[1] !== 0x50 ||
    bytes[2] !== 0x54 ||
    bytes[3] !== 0x31
  ) {
    throw new Error('Invalid LPT1 magic header');
  }

  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const version = dv.getUint16(4, true);
  if (version !== 1) {
    throw new Error(`Unsupported LPT1 version ${version}`);
  }
  const flags = dv.getUint16(6, true);
  const nAtoms = dv.getUint16(8, true);
  const nPassive = dv.getUint16(10, true);
  const nActive = dv.getUint16(12, true);
  const pbc = dv.getUint16(14, true);
  const posScaleA = dv.getFloat32(16, true);
  const initSha12Bytes = bytes.slice(20, 32);
  const initShaHex24 = bytesToHex(initSha12Bytes);
  const initShaAscii12 = tryAsciiHex12(initSha12Bytes);

  let offset = 32;
  const zPadded = pad4(nAtoms);
  const anchorNeed = zPadded + 36 + 12 * nAtoms;
  if (offset + anchorNeed > bytes.byteLength) {
    throw new Error('LPT1 truncated inside anchor block');
  }

  const atomicNumbers = bytes.slice(offset, offset + nAtoms);
  offset += zPadded;

  const cell0 = new Float32Array(9);
  for (let i = 0; i < 9; i++) {
    cell0[i] = dv.getFloat32(offset + i * 4, true);
  }
  offset += 36;

  const pos0 = new Float32Array(3 * nAtoms);
  for (let i = 0; i < 3 * nAtoms; i++) {
    pos0[i] = dv.getFloat32(offset + i * 4, true);
  }
  offset += 12 * nAtoms;

  const hasT4 = (flags & LPT1_FLAG_T4) !== 0;
  const hasCalm = (flags & LPT1_FLAG_CALM) !== 0;
  const hasCell = (flags & LPT1_FLAG_CELL) !== 0;

  const dispBytes = pad4(6 * nAtoms);
  const t4Bytes = hasT4 ? pad4(3 * nAtoms) : 0;
  const calmBytes = hasCalm ? pad4(nAtoms) : 0;
  const kfSize = 16 + (hasCell ? 36 : 0) + dispBytes + t4Bytes + calmBytes;

  const totalKf = nPassive + nActive;
  if (offset + totalKf * kfSize > bytes.byteLength) {
    throw new Error(`LPT1 truncated inside keyframes (need ${offset + totalKf * kfSize}, got ${bytes.byteLength})`);
  }

  let minStep = Infinity;
  let maxStep = 0;

  const readKeyframe = (): Lpt1Keyframe => {
    const step = dv.getUint16(offset, true);
    const fT4Max = dv.getFloat32(offset + 4, true);
    const sha8Hex = bytesToHex(bytes.subarray(offset + 8, offset + 16));
    offset += 16;

    let cell: Float32Array;
    if (hasCell) {
      cell = new Float32Array(9);
      for (let i = 0; i < 9; i++) cell[i] = dv.getFloat32(offset + i * 4, true);
      offset += 36;
    } else {
      cell = cell0;
    }

    const pos = new Float32Array(3 * nAtoms);
    for (let i = 0; i < 3 * nAtoms; i++) {
      const d = dv.getInt16(offset + i * 2, true);
      pos[i] = pos0[i] + d * posScaleA;
    }
    offset += dispBytes;

    let t4Df: Float32Array | null = null;
    if (hasT4) {
      t4Df = new Float32Array(3 * nAtoms);
      const scale = Number.isFinite(fT4Max) ? fT4Max / 127.0 : 0;
      for (let i = 0; i < 3 * nAtoms; i++) {
        const q = dv.getInt8(offset + i);
        t4Df[i] = q * scale;
      }
      offset += t4Bytes;
    }

    let calmGamma: Float32Array | null = null;
    if (hasCalm) {
      calmGamma = new Float32Array(nAtoms);
      for (let i = 0; i < nAtoms; i++) {
        calmGamma[i] = bytes[offset + i] * 0.02;
      }
      offset += calmBytes;
    }

    if (step < minStep) minStep = step;
    if (step > maxStep) maxStep = step;
    return { step, fT4Max, sha8Hex, cell, pos, t4Df, calmGamma };
  };

  const passive: Lpt1Keyframe[] = [];
  for (let k = 0; k < nPassive; k++) passive.push(readKeyframe());
  const active: Lpt1Keyframe[] = [];
  for (let k = 0; k < nActive; k++) active.push(readKeyframe());

  if (!Number.isFinite(minStep)) minStep = 0;

  return {
    version,
    flags,
    nAtoms,
    nPassive,
    nActive,
    pbc,
    posScaleA,
    initSha12Bytes,
    initShaHex24,
    initShaAscii12,
    atomicNumbers,
    cell0,
    pos0,
    passive,
    active,
    minStep,
    maxStep,
  };
}

/**
 * Verifies initial_sha256_prefix12 against scene.initial_sha256.
 * Accepts both raw 12-byte SHA-256 digest prefix (24 hex chars) and
 * 12-byte ASCII hex prefix (12 hex chars).
 */
export function verifyLpt1InitialSha(traj: Lpt1Trajectory, expectedSha256?: string | null): boolean {
  if (!expectedSha256 || !expectedSha256.trim()) return true;
  const exp = expectedSha256.trim().toLowerCase();
  if (exp.length < 8) return true;

  // Check 12-byte raw digest prefix (24 hex chars, first 12 hex chars also match prefix12).
  const raw24 = traj.initShaHex24.toLowerCase();
  const cmpLenRaw = Math.min(exp.length, raw24.length);
  if (cmpLenRaw >= 12 && exp.slice(0, cmpLenRaw) === raw24.slice(0, cmpLenRaw)) {
    return true;
  }

  // Check 12-byte UTF-8 ASCII hex prefix if init_sha12 was stored as 12 ASCII hex characters.
  if (traj.initShaAscii12) {
    const cmpLenAscii = Math.min(exp.length, 12);
    if (exp.slice(0, cmpLenAscii) === traj.initShaAscii12.slice(0, cmpLenAscii)) {
      return true;
    }
  }

  return false;
}

function interpolateBranch(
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
  let alpha = 0;

  if (step <= keyframes[0].step || keyframes.length === 1) {
    i0 = 0;
    i1 = 0;
    alpha = 0;
  } else if (step >= keyframes[keyframes.length - 1].step) {
    i0 = keyframes.length - 1;
    i1 = i0;
    alpha = 0;
  } else {
    // Binary search for k0.step <= step <= k1.step
    let lo = 0;
    let hi = keyframes.length - 1;
    while (lo + 1 < hi) {
      const mid = (lo + hi) >> 1;
      if (keyframes[mid].step <= step) lo = mid;
      else hi = mid;
    }
    i0 = lo;
    i1 = hi;
    const span = keyframes[i1].step - keyframes[i0].step;
    alpha = span > 0 ? Math.max(0, Math.min(1, (step - keyframes[i0].step) / span)) : 0;
  }

  const k0 = keyframes[i0];
  const k1 = keyframes[i1];

  if (alpha <= 0 || i0 === i1) {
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

  const omt = 1 - alpha;
  for (let i = 0; i < 3 * n; i++) {
    outPos[i] = k0.pos[i] * omt + k1.pos[i] * alpha;
  }
  for (let i = 0; i < 9; i++) {
    outCell[i] = k0.cell[i] * omt + k1.cell[i] * alpha;
  }
  if (outT4) {
    if (k0.t4Df && k1.t4Df) {
      for (let i = 0; i < 3 * n; i++) outT4[i] = k0.t4Df[i] * omt + k1.t4Df[i] * alpha;
    } else if (k0.t4Df) {
      outT4.set(k0.t4Df);
    } else {
      outT4.fill(0);
    }
  }
  if (outCalm) {
    if (k0.calmGamma && k1.calmGamma) {
      for (let i = 0; i < n; i++) outCalm[i] = k0.calmGamma[i] * omt + k1.calmGamma[i] * alpha;
    } else if (k0.calmGamma) {
      outCalm.set(k0.calmGamma);
    } else {
      outCalm.fill(0);
    }
  }
}

export function sampleLpt1AtStep(traj: Lpt1Trajectory, step: number): SampledLpt1Frame {
  const n = traj.nAtoms;
  const activePos = new Float32Array(3 * n);
  const passivePos = new Float32Array(3 * n);
  const activeCell = new Float32Array(9);
  const passiveCell = new Float32Array(9);
  const t4Df = new Float32Array(3 * n);
  const t4Mag = new Float32Array(n);
  const calmGamma = new Float32Array(n);
  const dispMag = new Float32Array(n);

  const activeBranch = traj.active.length > 0 ? traj.active : traj.passive;
  const passiveBranch = traj.passive.length > 0 ? traj.passive : activeBranch;

  interpolateBranch(activeBranch, traj, step, activePos, activeCell, t4Df, calmGamma);
  // If T4/CALM were stored on passive keyframes rather than active, fall back gracefully:
  const activeHasT4 = activeBranch.length > 0 && activeBranch[0].t4Df !== null;
  const activeHasCalm = activeBranch.length > 0 && activeBranch[0].calmGamma !== null;
  interpolateBranch(
    passiveBranch,
    traj,
    step,
    passivePos,
    passiveCell,
    activeHasT4 ? null : t4Df,
    activeHasCalm ? null : calmGamma,
  );

  for (let i = 0; i < n; i++) {
    const b = 3 * i;
    const dx = activePos[b] - passivePos[b];
    const dy = activePos[b + 1] - passivePos[b + 1];
    const dz = activePos[b + 2] - passivePos[b + 2];
    dispMag[i] = Math.hypot(dx, dy, dz);
    t4Mag[i] = Math.hypot(t4Df[b], t4Df[b + 1], t4Df[b + 2]);
  }

  return {
    step,
    nAtoms: n,
    atomicNumbers: traj.atomicNumbers,
    pbc: traj.pbc,
    activePos,
    passivePos,
    activeCell,
    passiveCell,
    t4Df,
    t4Mag,
    calmGamma,
    dispMag,
    hasPassive: traj.passive.length > 0,
    hasT4: (traj.flags & LPT1_FLAG_T4) !== 0,
    hasCalm: (traj.flags & LPT1_FLAG_CALM) !== 0,
  };
}

const LPT1_URL_CACHE = new Map<string, Promise<Lpt1Trajectory>>();

export function fetchCachedLpt1(url: string): Promise<Lpt1Trajectory> {
  const existing = LPT1_URL_CACHE.get(url);
  if (existing) return existing;
  const promise = fetch(url)
    .then(async (res) => {
      if (!res.ok) throw new Error(`HTTP ${res.status} fetching ${url}`);
      const buf = await res.arrayBuffer();
      return decodeLpt1(buf);
    })
    .catch((err) => {
      LPT1_URL_CACHE.delete(url);
      throw err;
    });
  LPT1_URL_CACHE.set(url, promise);
  return promise;
}
