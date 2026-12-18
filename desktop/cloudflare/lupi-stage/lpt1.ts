/**
 * Exact LPT1 & LPT2 binary trajectory decoder, SHA-256 initial commitment verifier,
 * URL fetch cache, and linear keyframe interpolator.
 */

export const LPT1_FLAG_T4 = 1;
export const LPT1_FLAG_CALM = 2;
export const LPT1_FLAG_CELL = 4;
export const LPT2_FLAG_REANCHORS = 8;
export const LPT2_FLAG_FORCE_MAG = 16;
export const LPT2_KF_FLAG_REANCHOR = 1;

export interface Lpt1Keyframe {
  step: number;
  simTimeFs: number;
  isReanchor: boolean;
  fT4Max: number;
  sha8Hex: string;
  cell: Float32Array;
  pos: Float32Array;
  t4Df: Float32Array | null;
  calmGamma: Float32Array | null;
}

export interface Lpt1Trajectory {
  version: number;
  flags: number;
  nAtoms: number;
  nPassive: number;
  nActive: number;
  pbc: number;
  posScaleA: number;
  initShaHex: string;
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
  t4Df: Float32Array;
  t4Mag: Float32Array;
  calmGamma: Float32Array;
  dispMag: Float32Array;
  hasPassive: boolean;
  hasT4: boolean;
  hasCalm: boolean;
}

export function pad4(n: number): number {
  return (n + 3) & ~3;
}

function bytesToHex(bytes: Uint8Array): string {
  let out = '';
  for (let i = 0; i < bytes.length; i++) out += bytes[i].toString(16).padStart(2, '0');
  return out;
}

function tryAsciiHex12(bytes: Uint8Array): string | null {
  if (bytes.length !== 12) return null;
  let s = '';
  for (let i = 0; i < 12; i++) {
    const c = bytes[i];
    if (!((c >= 0x30 && c <= 0x39) || (c >= 0x61 && c <= 0x66) || (c >= 0x41 && c <= 0x46))) return null;
    s += String.fromCharCode(c);
  }
  return s.toLowerCase();
}

function failLpt(msg: string): never {
  throw new Error(msg);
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
  return failLpt('Base64 unavailable');
}

export function decodeLpt1(input: ArrayBuffer | Uint8Array): Lpt1Trajectory {
  const bytes = input instanceof Uint8Array ? input : new Uint8Array(input);
  if (bytes.byteLength < 32 || bytes[0] !== 0x4c || bytes[1] !== 0x50 || bytes[2] !== 0x54) {
    failLpt('Invalid LPT magic');
  }
  const is2 = bytes[3] === 0x32;
  if (!is2 && bytes[3] !== 0x31) failLpt('Invalid LPT magic');
  if (is2 && bytes.byteLength < 64) failLpt('Truncated LPT2 header');

  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const ver = dv.getUint16(4, true);
  const flg = dv.getUint16(6, true);
  if (ver !== (is2 ? 2 : 1) || (flg & ~(is2 ? 31 : 7)) !== 0) failLpt('Unsupported LPT header');

  const nAt = is2 ? dv.getUint32(8, true) : dv.getUint16(8, true);
  const nPa = is2 ? dv.getUint32(12, true) : dv.getUint16(10, true);
  const nAc = is2 ? dv.getUint32(16, true) : dv.getUint16(12, true);
  const pbcVal = dv.getUint16(is2 ? 20 : 14, true);
  const pScale = dv.getFloat32(is2 ? 24 : 16, true);
  if (nAt < 1 || nAt > (is2 ? 250000 : 20000) || !Number.isFinite(pScale) || pScale <= 0) {
    failLpt('Invalid LPT dimensions');
  }

  const rawSha = is2 ? bytes.slice(32, 64) : bytes.slice(20, 32);
  const sHex = bytesToHex(rawSha);
  const s12 = is2 ? rawSha.slice(0, 12) : rawSha;
  const s24 = is2 ? sHex.slice(0, 24) : sHex;
  const sAsc = is2 ? null : tryAsciiHex12(s12);

  let off = is2 ? 64 : 32;
  const need = (len: number) => {
    if (off + len > bytes.byteLength) failLpt('Truncated LPT payload');
  };
  const readF32 = (count: number): Float32Array => {
    need(count * 4);
    const arr = new Float32Array(count);
    for (let i = 0; i < count; i++) arr[i] = dv.getFloat32(off + i * 4, true);
    off += count * 4;
    return arr;
  };

  const zPad = pad4(nAt);
  need(zPad);
  const zArr = bytes.slice(off, off + nAt);
  off += zPad;
  const c0 = readF32(9);
  const p0 = readF32(3 * nAt);

  const hasT4 = (flg & LPT1_FLAG_T4) !== 0;
  const hasCalm = (flg & LPT1_FLAG_CALM) !== 0;
  const hasCell = (flg & LPT1_FLAG_CELL) !== 0;
  const hasFMag = is2 && (flg & LPT2_FLAG_FORCE_MAG) !== 0;

  const dispBytes = pad4(6 * nAt);
  const t4Bytes = hasT4 ? pad4(3 * nAt) : 0;
  const calmBytes = hasCalm ? pad4(is2 ? 2 * nAt : nAt) : 0;
  const fMagBytes = hasFMag ? pad4(nAt) : 0;

  let minS = Infinity;
  let maxS = 0;

  const readArm = (count: number): Lpt1Keyframe[] => {
    const arm: Lpt1Keyframe[] = [];
    let anchor = p0;
    let prev = -1;
    const hdr = is2 ? 36 : 16;

    for (let k = 0; k < count; k++) {
      need(hdr);
      const st = is2
        ? dv.getUint32(off + 4, true) * 4294967296 + dv.getUint32(off, true)
        : dv.getUint16(off, true);
      if (st < prev) failLpt('Non-monotonic LPT step');
      prev = st;

      const simFs = is2 ? dv.getFloat64(off + 8, true) : 0;
      const kFlg = is2 ? dv.getUint16(off + 16, true) : 0;
      if ((kFlg & ~LPT2_KF_FLAG_REANCHOR) !== 0) failLpt('Invalid LPT2 kfFlags');
      const fMax = dv.getFloat32(off + (is2 ? 20 : 4), true);
      const sha8 = bytesToHex(bytes.subarray(off + (is2 ? 28 : 8), off + hdr));
      off += hdr;

      const kfCell = hasCell ? readF32(9) : c0;
      const reanc = (kFlg & LPT2_KF_FLAG_REANCHOR) !== 0;
      let kfPos: Float32Array;
      if (reanc) {
        kfPos = readF32(3 * nAt);
        anchor = kfPos;
      } else {
        need(dispBytes);
        kfPos = new Float32Array(3 * nAt);
        for (let i = 0; i < 3 * nAt; i++) {
          kfPos[i] = anchor[i] + dv.getInt16(off + i * 2, true) * pScale;
        }
        off += dispBytes;
      }

      let kfT4: Float32Array | null = null;
      if (hasT4) {
        need(t4Bytes);
        kfT4 = new Float32Array(3 * nAt);
        const sc = Number.isFinite(fMax) ? fMax / 127 : 0;
        for (let i = 0; i < 3 * nAt; i++) kfT4[i] = dv.getInt8(off + i) * sc;
        off += t4Bytes;
      }

      let kfCalm: Float32Array | null = null;
      if (hasCalm) {
        need(calmBytes);
        kfCalm = new Float32Array(nAt);
        for (let i = 0; i < nAt; i++) {
          kfCalm[i] = is2 ? dv.getUint16(off + i * 2, true) * 0.001 : bytes[off + i] * 0.02;
        }
        off += calmBytes;
      }

      if (hasFMag) {
        need(fMagBytes);
        off += fMagBytes;
      }

      if (st < minS) minS = st;
      if (st > maxS) maxS = st;
      arm.push({
        step: st,
        simTimeFs: simFs,
        isReanchor: reanc,
        fT4Max: fMax,
        sha8Hex: sha8,
        cell: kfCell,
        pos: kfPos,
        t4Df: kfT4,
        calmGamma: kfCalm,
      });
    }
    return arm;
  };

  const passArm = readArm(nPa);
  const actArm = readArm(nAc);
  if (is2 && off !== bytes.byteLength) failLpt('Trailing LPT2 bytes');
  if (!Number.isFinite(minS)) minS = 0;

  return {
    version: ver,
    flags: flg,
    nAtoms: nAt,
    nPassive: nPa,
    nActive: nAc,
    pbc: pbcVal,
    posScaleA: pScale,
    initShaHex: sHex,
    initSha12Bytes: s12,
    initShaHex24: s24,
    initShaAscii12: sAsc,
    atomicNumbers: zArr,
    cell0: c0,
    pos0: p0,
    passive: passArm,
    active: actArm,
    minStep: minS,
    maxStep: maxS,
  };
}

export function verifyLpt1InitialSha(traj: Lpt1Trajectory, expectedSha256?: string | null): boolean {
  if (!expectedSha256 || !expectedSha256.trim()) return true;
  const exp = expectedSha256.trim().toLowerCase();
  if (exp.length < 8) return true;

  if (traj.version >= 2) {
    const full = traj.initShaHex.toLowerCase();
    if (exp.length === 64) return exp === full;
    const n = Math.min(exp.length, full.length);
    return n >= 24 && exp.slice(0, n) === full.slice(0, n);
  }

  const raw24 = traj.initShaHex24.toLowerCase();
  const cmpLenRaw = Math.min(exp.length, raw24.length);
  if (cmpLenRaw >= 12 && exp.slice(0, cmpLenRaw) === raw24.slice(0, cmpLenRaw)) return true;

  if (traj.initShaAscii12) {
    const cmpLenAscii = Math.min(exp.length, 12);
    if (exp.slice(0, cmpLenAscii) === traj.initShaAscii12.slice(0, cmpLenAscii)) return true;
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
  } else if (step >= keyframes[keyframes.length - 1].step) {
    i0 = keyframes.length - 1;
    i1 = i0;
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
  for (let i = 0; i < 3 * n; i++) outPos[i] = k0.pos[i] * omt + k1.pos[i] * alpha;
  for (let i = 0; i < 9; i++) outCell[i] = k0.cell[i] * omt + k1.cell[i] * alpha;
  if (outT4) {
    if (k0.t4Df && k1.t4Df) {
      for (let i = 0; i < 3 * n; i++) outT4[i] = k0.t4Df[i] * omt + k1.t4Df[i] * alpha;
    } else if (k0.t4Df) outT4.set(k0.t4Df);
    else outT4.fill(0);
  }
  if (outCalm) {
    if (k0.calmGamma && k1.calmGamma) {
      for (let i = 0; i < n; i++) outCalm[i] = k0.calmGamma[i] * omt + k1.calmGamma[i] * alpha;
    } else if (k0.calmGamma) outCalm.set(k0.calmGamma);
    else outCalm.fill(0);
  }
}

export function sampleLpt1AtStep(traj: Lpt1Trajectory, step: number): SampledLpt1Frame {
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

  interpolateBranch(actBr, traj, step, aPos, aCell, df, cg);
  const aHasT4 = actBr.length > 0 && actBr[0].t4Df !== null;
  const aHasCalm = actBr.length > 0 && actBr[0].calmGamma !== null;
  interpolateBranch(pasBr, traj, step, pPos, pCell, aHasT4 ? null : df, aHasCalm ? null : cg);

  for (let i = 0; i < n; i++) {
    const b = 3 * i;
    dMag[i] = Math.hypot(aPos[b] - pPos[b], aPos[b + 1] - pPos[b + 1], aPos[b + 2] - pPos[b + 2]);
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

const LPT1_URL_CACHE = new Map<string, Promise<Lpt1Trajectory>>();

export function fetchCachedLpt1(url: string): Promise<Lpt1Trajectory> {
  const existing = LPT1_URL_CACHE.get(url);
  if (existing) return existing;
  const promise = fetch(url)
    .then(async (res) => {
      if (!res.ok) throw new Error(`HTTP ${res.status} fetching ${url}`);
      return decodeLpt1(await res.arrayBuffer());
    })
    .catch((err) => {
      LPT1_URL_CACHE.delete(url);
      throw err;
    });
  LPT1_URL_CACHE.set(url, promise);
  return promise;
}
