// The animation is purely illustrative. It contains no simulation or measurements.
const W = 384, H = 216, FRAMES = 60, TAU = 2 * Math.PI;

// One shared palette. Indices 0–95 run from midnight blue to ice white,
// and 96–127 light the central cell in amber.
function palette() {
  const colors: number[] = [];
  function ramp(n: number, a: number[], b: number[]) {
    for (let i = 0; i < n; i++) {
      for (let k = 0; k < 3; k++) colors.push(Math.round(a[k] + (b[k] - a[k]) * i / n));
    }
  }
  ramp(32, [2, 6, 19], [10, 54, 85]);
  ramp(40, [10, 54, 85], [24, 216, 243]);
  ramp(24, [24, 216, 243], [255, 255, 255]);
  ramp(16, [93, 40, 26], [255, 180, 71]);
  ramp(16, [255, 180, 71], [255, 255, 255]);
  return colors;
}

// GIF89a, 7-bit indexed pixels, full frames. Each LZW dictionary entry is
// addressed by (prefix code, next pixel). Reuse its 1 MiB across frames.
const FRAME_HEADER = [0x21, 0xf9, 4, 4, 10, 0, 0, 0, 0x2c, 0, 0, 0, 0, W & 255, W >> 8, H, 0, 0, 7];

function writeFrame(file: Uint8Array, offset: number, pixels: Uint8Array, table: Uint16Array) {
  file.set(FRAME_HEADER, offset);
  offset += FRAME_HEADER.length;
  let bits = 0, pending = 0, width = 8, next = 130;
  let block = offset++; // Each sub-block starts with its byte count, initially zero.
  function emit(code: number) {
    bits |= code << pending;
    pending += width;
    while (pending >= 8) {
      if (file[block] === 255) block = offset++;
      file[block]++;
      file[offset++] = bits & 255;
      bits >>>= 8;
      pending -= 8;
    }
  }
  table.fill(0);
  emit(128); // clear
  let prefix = pixels[0];
  for (let i = 1; i < pixels.length; i++) {
    const key = (prefix << 7) | pixels[i];
    if (table[key]) {
      prefix = table[key];
      continue;
    }
    emit(prefix);
    if (next === 4096) {
      emit(128);
      table.fill(0);
      width = 8;
      next = 130;
    } else {
      if (next === 1 << width) width++;
      table[key] = next++;
    }
    prefix = pixels[i];
  }
  emit(prefix);
  if (next === 1 << width && width < 12) width++;
  emit(129); // end of information
  if (pending) {
    width = 8 - pending;
    emit(0);
  }
  if (offset + 1 >= file.length) throw new Error("Lattice GIF exceeds 2 MiB");
  file[offset++] = 0;
  return offset;
}

type Point = { x: number; y: number; z: number; r: number; light: number; core: boolean };

function atom(pixels: Uint8Array, p: Point) {
  const { x, y, r, light, core } = p;
  const shade = .79 + .09 * p.z;
  for (let j = Math.floor(y - r); j <= y + r; j++) {
    for (let i = Math.floor(x - r); i <= x + r; i++) {
      const a = (i - x) / r, b = (j - y) / r;
      const d = a * a + b * b;
      if (d > 1) continue;
      const c = Math.sqrt(1 - d);
      const diffuse = Math.max(0, .45 * c - .48 * a - .75 * b);
      const glint = Math.max(0, .86 * c - .25 * a - .44 * b) ** 30;
      const value = Math.min(1, shade * (.14 + .5 * diffuse + glint + .45 * d ** 3 + .21 * light));
      pixels[j * W + i] = core ? 96 + 31 * value : 17 + 78 * value;
    }
  }
}

function glow(pixels: Uint8Array, p: Point) {
  const x = Math.round(p.x), y = Math.round(p.y);
  const strength = (11 + p.z * 2) * p.light;
  for (let j = -15; j <= 15; j++) {
    for (let i = -15; i <= 15; i++) {
      const k = (y + j) * W + x + i;
      const falloff = Math.max(0, 1 - (i * i + j * j) / 225);
      pixels[k] = Math.min(72, pixels[k] + strength * falloff * falloff);
    }
  }
}

function bond(pixels: Uint8Array, a: Point, b: Point) {
  const dx = b.x - a.x, dy = b.y - a.y;
  const length = Math.hypot(dx, dy);
  const strength = 18 + 16 * (a.light + b.light) + 2 * (a.z + b.z);
  // Cut back both endpoints to the surface of their respective spheres.
  for (let s = a.r - .5; s <= length - b.r + .5; s++) {
    const x = a.x + dx * s / length, y = a.y + dy * s / length;
    const k = Math.floor(y) * W + Math.floor(x);
    const u = x - Math.floor(x), v = y - Math.floor(y);
    for (let n = 0; n < 4; n++) {
      const index = k + (n & 1) + (n >> 1) * W;
      const energy = strength * (n & 1 ? u : 1 - u) * (n & 2 ? v : 1 - v);
      if (pixels[index] < 72) pixels[index] = Math.min(72, pixels[index] + energy);
    }
  }
}

/** Six-second loop. A day-specific seed varies the lighting and viewing angles. */
export function renderLatticeGif(seed = 0): Uint8Array {
  const file = new Uint8Array(2 * 1024 * 1024);
  const header = [
    71, 73, 70, 56, 57, 97, W & 255, W >> 8, H, 0, 0xf6, 0, 0, ...palette(),
    0x21, 0xff, 11, ...Array.from("NETSCAPE2.0", c => c.charCodeAt(0)), 3, 1, 0, 0, 0,
  ];
  file.set(header);
  let offset = header.length;
  const table = new Uint16Array(4096 * 128);
  const field = new Uint8Array(W * H);
  const pixels = new Uint8Array(W * H);
  let state = seed >>> 0;
  const random = () => (state = (Math.imul(state, 1664525) + 1013904223) >>> 0) / 2 ** 32;
  for (let i = 0; i < field.length; i++) {
    const u = (i % W - W / 2) / 104, v = (Math.floor(i / W) - H / 2) / 84;
    field[i] = 1 + 22 * Math.exp(-u * u - v * v) + (random() < .004 ? random() * 40 : 0);
  }
  const start = TAU * random(), slope = .25 + .2 * random(), phase = TAU * random();
  for (let frame = 0; frame < FRAMES; frame++) {
    const t = TAU * frame / FRAMES;
    pixels.set(field);
    // A quarter turn closes the loop by the fourfold symmetry of the cube.
    const yaw = start + t / 4, pitch = slope + .13 * Math.sin(phase + t);
    const cy = Math.cos(yaw), sy = Math.sin(yaw), cp = Math.cos(pitch), sp = Math.sin(pitch);
    const roll = .11 * Math.cos(t + start), cr = Math.cos(roll), sr = Math.sin(roll);
    for (let i = 0; i < 180; i++) {
      const theta = TAU * i / 180;
      const u = 149 * Math.cos(theta), v = 126 * sp * Math.sin(theta);
      const px = Math.round(W / 2 + cr * u - sr * v), py = Math.round(H / 2 + sr * u + cr * v);
      pixels[py * W + px] = 31 + 21 * Math.cos(theta - t);
    }
    const points: Point[] = [];
    const edges: [number, number][] = [];
    for (let i = 0; i < 64; i++) {
      const x = (i & 3) - 1.5, y = ((i >> 2) & 3) - 1.5, z = (i >> 4) - 1.5;
      const core = x * x + y * y + z * z < 1;
      const u = x * cy - z * sy, v = x * sy + z * cy;
      const wave = 1.6 * u + y - t + phase;
      const level = y + .16 * Math.sin(wave);
      const depth = cp * v - sp * level, scale = 32 / (1 - depth * .087);
      const height = cp * level + sp * v;
      points.push({
        x: W / 2 + (cr * u - sr * height) * scale, y: H / 2 + (sr * u + cr * height) * scale,
        z: depth, r: scale * (core ? .217 : .17), light: .5 + .5 * Math.cos(wave), core,
      });
      if (x > -1.5) edges.push([i - 1, i]);
      if (y > -1.5) edges.push([i - 4, i]);
      if (z > -1.5) edges.push([i - 16, i]);
    }
    for (const p of points) glow(pixels, p);
    for (const [a, b] of edges) bond(pixels, points[a], points[b]);
    for (const p of points.sort((a, b) => a.z - b.z)) atom(pixels, p);
    offset = writeFrame(file, offset, pixels, table);
  }
  file[offset++] = 0x3b;
  return file.slice(0, offset);
}
