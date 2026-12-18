/**
 * Complete 118-element IUPAC / Cordero covalent radii, ball-and-stick display radii,
 * CPK hex palettes, and Lupi PBR surface material profiles.
 * Ported directly from Lupi packages/core/src/elements.ts and packages/scene/src/materials.
 */

export interface ElementSpec {
  z: number;
  symbol: string;
  radius: number;
  displayRadius: number;
  color: string;
  srgb: [number, number, number];
  linear: [number, number, number];
  metalness: number;
  roughness: number;
  subsurface: number;
  emission: [number, number, number];
  emissionIntensity: number;
}

export function ballAndStickRadius(covalent: number): number {
  return Math.min(0.70, Math.max(0.30, covalent * 0.5));
}

export function srgbChannelToLinear(c: number): number {
  return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
}

export function srgbToLinear(rgb: readonly [number, number, number]): [number, number, number] {
  return [
    srgbChannelToLinear(rgb[0]),
    srgbChannelToLinear(rgb[1]),
    srgbChannelToLinear(rgb[2]),
  ];
}

export function hexToRgb(hex: string): [number, number, number] {
  const m = /^#?([a-f\d]{2})([a-f\d]{2})([a-f\d]{2})$/i.exec(hex);
  if (!m) return [0.6, 0.6, 0.6];
  return [
    parseInt(m[1], 16) / 255,
    parseInt(m[2], 16) / 255,
    parseInt(m[3], 16) / 255,
  ];
}

// Compact 118-element IUPAC/Cordero table: "Symbol:covalentRadiusA:hexColor|..." (Z = index + 1)
const RAW_118_PACKED =
  'H:0.31:ffffff|He:0.28:d9ffff|Li:1.28:cc80ff|Be:0.96:c2ff00|B:0.84:ffb5b5|C:0.76:909090|N:0.71:3050f8|O:0.66:ff0d0d|F:0.57:90e050|Ne:0.58:b3e3f5|' +
  'Na:1.66:ab5cf2|Mg:1.41:8aff00|Al:1.21:bfa6a6|Si:1.11:f0c8a0|P:1.07:ff8000|S:1.05:ffff30|Cl:1.02:1ff01f|Ar:1.06:80d1e3|K:2.03:8f40d4|Ca:1.76:3dff00|' +
  'Sc:1.7:e6e6e6|Ti:1.6:bfc2c7|V:1.53:a6a6ab|Cr:1.39:8a99c7|Mn:1.39:9c7ac7|Fe:1.32:e06633|Co:1.26:f090a0|Ni:1.24:50d050|Cu:1.32:c88033|Zn:1.22:7d80b0|' +
  'Ga:1.22:c28f8f|Ge:1.2:668f8f|As:1.19:bd80e3|Se:1.2:ffa100|Br:1.2:a62929|Kr:1.16:5cb8d1|Rb:2.2:702eb0|Sr:1.95:00ff00|Y:1.9:94ffff|Zr:1.75:94e0e0|' +
  'Nb:1.64:73c2c9|Mo:1.54:54b5b5|Tc:1.47:3b9e9e|Ru:1.46:248f8f|Rh:1.42:0a7d8c|Pd:1.39:006985|Ag:1.45:c0c0c0|Cd:1.44:ffd98f|In:1.42:a67573|Sn:1.39:668080|' +
  'Sb:1.39:9e63b5|Te:1.38:d47a00|I:1.39:940094|Xe:1.4:429eb0|Cs:2.44:57178f|Ba:2.15:00c900|La:2.07:70d4ff|Ce:2.04:ffffc7|Pr:2.03:d9ffc7|Nd:2.01:c7ffc7|' +
  'Pm:1.99:a3ffc7|Sm:1.98:8fffc7|Eu:1.98:61ffc7|Gd:1.96:45ffc7|Tb:1.94:30ffc7|Dy:1.92:1fffc7|Ho:1.92:00ff9c|Er:1.89:00e675|Tm:1.9:00d452|Yb:1.87:00bf38|' +
  'Lu:1.87:00ab24|Hf:1.75:4dc2ff|Ta:1.7:4da6ff|W:1.62:2194d6|Re:1.51:267dab|Os:1.44:266696|Ir:1.41:175487|Pt:1.36:d0d0e0|Au:1.36:ffd123|Hg:1.32:b8b8d0|' +
  'Tl:1.45:a6544d|Pb:1.46:575961|Bi:1.48:9e4fb5|Po:1.4:ab5c00|At:1.5:754f45|Rn:1.5:428296|Fr:2.6:420066|Ra:2.21:42d046|Ac:2.15:70abfa|Th:2.06:00baff|' +
  'Pa:2.0:00a1ff|U:1.96:008fff|Np:1.9:0080ff|Pu:1.87:006bff|Am:1.8:545cf2|Cm:1.69:785ce3|Bk:1.68:8a4fe3|Cf:1.68:a136d4|Es:1.65:b31fd4|Fm:1.67:b31fba|' +
  'Md:1.73:b30da6|No:1.76:bd0d87|Lr:1.61:c70066|Rf:1.57:cc0059|Db:1.49:d1004f|Sg:1.43:d90045|Bh:1.41:e00038|Hs:1.34:e6002e|Mt:1.29:eb0026|Ds:1.28:ef1b1b|' +
  'Rg:1.21:f02617|Cn:1.22:f02e12|Nh:1.36:f23a0d|Fl:1.43:f24608|Mc:1.62:f05205|Lv:1.75:ed6000|Ts:1.65:e86e00|Og:1.57:e17b00';

interface MatEntry {
  m: number;
  r: number;
  s: number;
  e: [number, number, number];
  ei: number;
}

const NOBLE_SET = new Set([2, 10, 18, 36, 54, 86, 118]);
const ALKALI_SET = new Set([3, 11, 19, 37, 55, 87]);
const ALK_EARTH_SET = new Set([4, 12, 20, 38, 56, 88]);
const HALOGEN_SET = new Set([9, 17, 35, 53, 85, 117]);
const TRANS_WARM = new Set([26, 27, 28, 29]);
const TRANS_COOL = new Set([21, 22, 39, 40, 44, 45, 46, 47, 72, 77, 78]);
const TRANS_DULL = new Set([23, 24, 25, 30, 41, 42, 43, 73, 74, 75, 76]);
const POST_TRANS = new Set([13, 31, 49, 50, 81, 82, 83, 84, 113, 114, 115, 116]);
const METALLOID_SET = new Set([5, 14, 32, 33, 51, 52]);
const NONMETAL_SET = new Set([6, 7, 8, 15, 16, 34]);

const HERO_MAT_OVERRIDES: Record<number, MatEntry> = {
  6: { m: 0.0, r: 0.70, s: 0.0, e: [0, 0, 0], ei: 0 },
  8: { m: 0.0, r: 0.18, s: 0.70, e: [0, 0, 0], ei: 0 },
  13: { m: 0.85, r: 0.35, s: 0.0, e: [0, 0, 0], ei: 0 },
  14: { m: 0.20, r: 0.15, s: 0.60, e: [0, 0, 0], ei: 0 },
  22: { m: 0.95, r: 0.20, s: 0.0, e: [0, 0, 0], ei: 0 },
  26: { m: 0.90, r: 0.40, s: 0.0, e: [0, 0, 0], ei: 0 },
  27: { m: 0.92, r: 0.32, s: 0.0, e: [0, 0, 0], ei: 0 },
  28: { m: 0.93, r: 0.25, s: 0.0, e: [0, 0, 0], ei: 0 },
  29: { m: 0.95, r: 0.22, s: 0.0, e: [0, 0, 0], ei: 0 },
  46: { m: 0.95, r: 0.18, s: 0.0, e: [0, 0, 0], ei: 0 },
  47: { m: 0.98, r: 0.12, s: 0.0, e: [0, 0, 0], ei: 0 },
  78: { m: 0.96, r: 0.15, s: 0.0, e: [0, 0, 0], ei: 0 },
  79: { m: 0.98, r: 0.15, s: 0.0, e: [0, 0, 0], ei: 0 },
  88: { m: 0.70, r: 0.45, s: 0.0, e: [0.2, 0.85, 0.4], ei: 0.30 },
  92: { m: 0.85, r: 0.40, s: 0.0, e: [0.3, 0.6, 1.0], ei: 0.25 },
  94: { m: 0.85, r: 0.40, s: 0.0, e: [1.0, 0.4, 0.2], ei: 0.25 },
};

function resolveMatProfile(z: number): MatEntry {
  if (HERO_MAT_OVERRIDES[z]) return HERO_MAT_OVERRIDES[z];
  if (z === 1) return { m: 0.0, r: 0.15, s: 0.85, e: [0, 0, 0], ei: 0 };
  if (NOBLE_SET.has(z)) return { m: 0.0, r: 0.18, s: 0.75, e: [0, 0, 0], ei: 0 };
  if (ALKALI_SET.has(z)) return { m: 0.55, r: 0.55, s: 0.05, e: [0, 0, 0], ei: 0 };
  if (ALK_EARTH_SET.has(z)) return { m: 0.70, r: 0.45, s: 0.0, e: [0, 0, 0], ei: 0 };
  if (HALOGEN_SET.has(z)) return { m: 0.0, r: 0.25, s: 0.65, e: [0, 0, 0], ei: 0 };
  if (TRANS_WARM.has(z)) return { m: 0.92, r: 0.28, s: 0.0, e: [0, 0, 0], ei: 0 };
  if (TRANS_COOL.has(z)) return { m: 0.95, r: 0.18, s: 0.0, e: [0, 0, 0], ei: 0 };
  if (TRANS_DULL.has(z) || (z >= 104 && z <= 112)) return { m: 0.85, r: 0.60, s: 0.0, e: [0, 0, 0], ei: 0 };
  if (POST_TRANS.has(z)) return { m: 0.80, r: 0.40, s: 0.0, e: [0, 0, 0], ei: 0 };
  if (METALLOID_SET.has(z)) return { m: 0.10, r: 0.20, s: 0.55, e: [0, 0, 0], ei: 0 };
  if (NONMETAL_SET.has(z)) return { m: 0.05, r: 0.50, s: 0.20, e: [0, 0, 0], ei: 0 };
  if ((z >= 57 && z <= 71) || (z >= 89 && z <= 103)) {
    return { m: 0.90, r: 0.35, s: 0.0, e: [0.15, 0.55, 0.45], ei: 0.18 };
  }
  return { m: 0.30, r: 0.50, s: 0.10, e: [0, 0, 0], ei: 0 };
}

const ELEMENT_BY_Z: Record<number, ElementSpec> = {};
const Z_BY_SYMBOL: Record<string, number> = {};

RAW_118_PACKED.split('|').forEach((entry, idx) => {
  const z = idx + 1;
  const [symbol, radStr, hexRaw] = entry.split(':');
  const radius = Number(radStr);
  const color = `#${hexRaw}`;
  const srgb = hexToRgb(color);
  const linear = srgbToLinear(srgb);
  const mat = resolveMatProfile(z);
  ELEMENT_BY_Z[z] = {
    z,
    symbol,
    radius,
    displayRadius: ballAndStickRadius(radius),
    color,
    srgb,
    linear,
    metalness: mat.m,
    roughness: mat.r,
    subsurface: mat.s,
    emission: mat.e,
    emissionIntensity: mat.ei,
  };
  Z_BY_SYMBOL[symbol] = z;
});

const FALLBACK_SPEC: ElementSpec = {
  z: 0,
  symbol: 'X',
  radius: 1.40,
  displayRadius: ballAndStickRadius(1.40),
  color: '#99a3a3',
  srgb: [0.6, 0.64, 0.64],
  linear: srgbToLinear([0.6, 0.64, 0.64]),
  metalness: 0.30,
  roughness: 0.50,
  subsurface: 0.10,
  emission: [0, 0, 0],
  emissionIntensity: 0,
};

export function getElementSpec(z: number): ElementSpec {
  const iz = Math.trunc(z);
  return ELEMENT_BY_Z[iz] ?? { ...FALLBACK_SPEC, z: iz, symbol: iz > 0 ? `X${iz}` : 'X' };
}

export function getAtomicNumberBySymbol(sym: string | undefined | null): number | undefined {
  if (!sym) return undefined;
  const trimmed = sym.trim();
  if (Z_BY_SYMBOL[trimmed] !== undefined) return Z_BY_SYMBOL[trimmed];
  const cap = trimmed.slice(0, 1).toUpperCase() + trimmed.slice(1).toLowerCase();
  return Z_BY_SYMBOL[cap];
}

/**
 * Extract ordered atomic numbers from a single symbol or compound/alloy formula
 * such as "Fe", "LiCl", "VCrTi", or "CuAu".
 */
export function parseFormulaElements(symbolOrFormula: string | undefined | null, fallbackZ: number): number[] {
  if (symbolOrFormula) {
    const tokens = symbolOrFormula.match(/[A-Z][a-z]?/g);
    if (tokens && tokens.length > 0) {
      const out: number[] = [];
      for (const tok of tokens) {
        const z = Z_BY_SYMBOL[tok];
        if (z !== undefined) out.push(z);
      }
      if (out.length > 0) return out;
    }
  }
  return [fallbackZ > 0 ? fallbackZ : 26];
}

/** 256-entry display radius lookup Float32Array (indexed by Z 0..255). */
export const RADIUS_PALETTE_256: Float32Array = (() => {
  const arr = new Float32Array(256);
  for (let z = 0; z < 256; z++) {
    arr[z] = z === 0 ? 0 : getElementSpec(z).displayRadius;
  }
  return arr;
})();
