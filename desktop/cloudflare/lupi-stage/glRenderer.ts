/**
 * Low-level WebGL2 GPU Pipeline for Lupi Stage:
 * Compiles all 7 GLSL ES 3.00 shader programs, manages indexed VAO/VBO layer slots,
 * R32F radius palette texture, RGBA8 8-neighbor contact occlusion texture, and
 * single-viewport / dual-viewport (gl.scissor + gl.viewport split_lockstep) passes.
 */

import { RADIUS_PALETTE_256 } from './elements.ts';
import type { ContactTextureData } from './chemistry.ts';
import {
  ATOM_FS,
  ATOM_VS,
  BACKDROP_FS,
  BACKDROP_VS,
  BOND_FS,
  BOND_VS,
  GLYPH_FS,
  GLYPH_VS,
  HALO_FS,
  HALO_VS,
  MESH_FS,
  MESH_VS,
  RIBBON_FS,
  RIBBON_VS,
} from './shaders.ts';

// Slot indices in RenderLayerData.buffers / counts:
export const SLOT_ATOM_OP = 0;   // 16 floats/inst
export const SLOT_ATOM_GH = 1;   // 16 floats/inst
export const SLOT_BOND_OP = 2;   // 16 floats/inst
export const SLOT_BOND_TR = 3;   // 16 floats/inst
export const SLOT_HALO = 4;      // 6 floats/inst
export const SLOT_GLYPH = 5;     // 8 floats/inst
export const SLOT_RIBBON = 6;    // 16 floats/inst
export const SLOT_MESH_OP = 7;   // 10 floats/vert
export const SLOT_MESH_TR = 8;   // 10 floats/vert

const SLOT_STRIDES = [16, 16, 16, 16, 6, 8, 16, 10, 10] as const;

export interface RenderLayerData {
  buffers: Float32Array[]; // length 9
  counts: number[];        // length 9 (instance count for 0..6, vertex count for 7..8)
  contact: ContactTextureData | null;
  bondStubRadius: number;
  bondStubReach: number;
  junctionRadius: number;
}

export function emptyRenderLayer(): RenderLayerData {
  const e = new Float32Array(0);
  return {
    buffers: [e, e, e, e, e, e, e, e, e],
    counts: [0, 0, 0, 0, 0, 0, 0, 0, 0],
    contact: null,
    bondStubRadius: 0.14,
    bondStubReach: 2.9,
    junctionRadius: 0.45,
  };
}

function compileShader(gl: WebGL2RenderingContext, type: number, src: string, label: string): WebGLShader {
  const sh = gl.createShader(type);
  if (!sh) throw new Error(`Alloc ${label}`);
  gl.shaderSource(sh, src);
  gl.compileShader(sh);
  if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
    const log = gl.getShaderInfoLog(sh) || 'compile error';
    gl.deleteShader(sh);
    throw new Error(`GLSL ${label}: ${log}`);
  }
  return sh;
}

function linkProgram(gl: WebGL2RenderingContext, vsSrc: string, fsSrc: string, label: string): WebGLProgram {
  const vs = compileShader(gl, gl.VERTEX_SHADER, vsSrc, `${label}:V`);
  const fs = compileShader(gl, gl.FRAGMENT_SHADER, fsSrc, `${label}:F`);
  const prog = gl.createProgram();
  if (!prog) throw new Error(`Prog ${label}`);
  gl.attachShader(prog, vs);
  gl.attachShader(prog, fs);
  gl.linkProgram(prog);
  gl.deleteShader(vs);
  gl.deleteShader(fs);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
    const log = gl.getProgramInfoLog(prog) || 'link error';
    gl.deleteProgram(prog);
    throw new Error(`Link ${label}: ${log}`);
  }
  return prog;
}

/** 10-sided 3D shaft + cone arrowhead template mesh. */
function buildArrowTemplate(): { verts: Float32Array; indices: Uint16Array } {
  const sides = 10;
  const shaftEnd = 0.62;
  const rShaft = 0.36;
  const verts: number[] = [];
  const indices: number[] = [];
  const pushV = (x: number, y: number, z: number, u: number, nx: number, ny: number, nz: number) => {
    const idx = verts.length / 7;
    verts.push(x, y, z, u, nx, ny, nz);
    return idx;
  };

  const bot: number[] = [];
  const top: number[] = [];
  for (let s = 0; s < sides; s++) {
    const a = (s / sides) * Math.PI * 2;
    const cx = Math.cos(a), sy = Math.sin(a);
    bot.push(pushV(cx * rShaft, sy * rShaft, 0, 0, cx, sy, 0));
    top.push(pushV(cx * rShaft, sy * rShaft, shaftEnd, shaftEnd, cx, sy, 0));
  }
  for (let s = 0; s < sides; s++) {
    const n = (s + 1) % sides;
    indices.push(bot[s], bot[n], top[n], bot[s], top[n], top[s]);
  }

  const slopeZ = 1.0 / (1.0 - shaftEnd);
  const ns = 1.0 / Math.hypot(1.0, slopeZ);
  const center = pushV(0, 0, shaftEnd, shaftEnd, 0, 0, -1);
  const rim: number[] = [];
  const sideB: number[] = [];
  const tips: number[] = [];
  for (let s = 0; s < sides; s++) {
    const a = (s / sides) * Math.PI * 2;
    const cx = Math.cos(a), sy = Math.sin(a);
    rim.push(pushV(cx, sy, shaftEnd, shaftEnd, 0, 0, -1));
    sideB.push(pushV(cx, sy, shaftEnd, shaftEnd, cx * ns, sy * ns, slopeZ * ns));
    const am = ((s + 0.5) / sides) * Math.PI * 2;
    tips.push(pushV(0, 0, 1, 1, Math.cos(am) * ns, Math.sin(am) * ns, slopeZ * ns));
  }
  for (let s = 0; s < sides; s++) {
    const n = (s + 1) % sides;
    indices.push(center, rim[n], rim[s], sideB[s], sideB[n], tips[s]);
  }
  return { verts: new Float32Array(verts), indices: new Uint16Array(indices) };
}

export interface LayerGpuBuffers {
  vbos: WebGLBuffer[];
  vaos: WebGLVertexArrayObject[];
  counts: number[];
  contactTex: WebGLTexture;
  hasContact: boolean;
  contactRange: number;
  bondStubRadius: number;
  bondStubReach: number;
  junctionRadius: number;
}

export class LupiGlPipeline {
  readonly gl: WebGL2RenderingContext;
  private readonly progs: WebGLProgram[];
  private readonly staticBufs: WebGLBuffer[];
  private readonly emptyVao: WebGLVertexArrayObject;
  private readonly arrowIdxCount: number;
  private readonly radiusTex: WebGLTexture;
  private readonly uLocs: Map<WebGLProgram, Record<string, WebGLUniformLocation | null>> = new Map();

  readonly primaryLayer: LayerGpuBuffers;
  readonly secondaryLayer: LayerGpuBuffers;

  constructor(gl: WebGL2RenderingContext) {
    this.gl = gl;
    const pBack = linkProgram(gl, BACKDROP_VS, BACKDROP_FS, 'bg');
    const pAtom = linkProgram(gl, ATOM_VS, ATOM_FS, 'atom');
    const pBond = linkProgram(gl, BOND_VS, BOND_FS, 'bond');
    const pHalo = linkProgram(gl, HALO_VS, HALO_FS, 'halo');
    const pGlyph = linkProgram(gl, GLYPH_VS, GLYPH_FS, 'glyph');
    const pRibbon = linkProgram(gl, RIBBON_VS, RIBBON_FS, 'rib');
    const pMesh = linkProgram(gl, MESH_VS, MESH_FS, 'mesh');
    this.progs = [pBack, pAtom, pBond, pHalo, pGlyph, pRibbon, pMesh];

    for (const p of this.progs) {
      const n = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS) as number;
      const map: Record<string, WebGLUniformLocation | null> = {};
      for (let i = 0; i < n; i++) {
        const info = gl.getActiveUniform(p, i);
        if (info) map[info.name] = gl.getUniformLocation(p, info.name);
      }
      this.uLocs.set(p, map);
    }

    this.emptyVao = gl.createVertexArray()!;

    const makeStatic = (target: number, data: BufferSource) => {
      const b = gl.createBuffer()!;
      gl.bindBuffer(target, b);
      gl.bufferData(target, data, gl.STATIC_DRAW);
      return b;
    };

    const quadV = makeStatic(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, 1, 1, -1, 1]));
    const quadI = makeStatic(gl.ELEMENT_ARRAY_BUFFER, new Uint16Array([0, 1, 2, 0, 2, 3]));
    const ribV = makeStatic(gl.ARRAY_BUFFER, new Float32Array([0, -1, 1, -1, 1, 1, 0, 1]));
    const boxV = makeStatic(gl.ARRAY_BUFFER, new Float32Array([
      -1, -1, -1, 1, -1, -1, 1, 1, -1, -1, 1, -1,
      -1, -1,  1, 1, -1,  1, 1, 1,  1, -1, 1,  1,
    ]));
    const boxI = makeStatic(gl.ELEMENT_ARRAY_BUFFER, new Uint16Array([
      4, 5, 6, 4, 6, 7, 1, 0, 3, 1, 3, 2,
      5, 1, 2, 5, 2, 6, 0, 4, 7, 0, 7, 3,
      3, 7, 6, 3, 6, 2, 0, 1, 5, 0, 5, 4,
    ]));
    const arrow = buildArrowTemplate();
    this.arrowIdxCount = arrow.indices.length;
    const arrV = makeStatic(gl.ARRAY_BUFFER, arrow.verts);
    const arrI = makeStatic(gl.ELEMENT_ARRAY_BUFFER, arrow.indices);
    this.staticBufs = [quadV, quadI, ribV, boxV, boxI, arrV, arrI];

    this.radiusTex = this.createTex(gl.R32F, 256, 1, gl.RED, gl.FLOAT, RADIUS_PALETTE_256);
    this.primaryLayer = this.createLayer(quadV, quadI, ribV, boxV, boxI, arrV, arrI);
    this.secondaryLayer = this.createLayer(quadV, quadI, ribV, boxV, boxI, arrV, arrI);
    gl.bindVertexArray(null);
  }

  private createTex(
    internalFmt: number, w: number, h: number, fmt: number, type: number, data: ArrayBufferView,
  ): WebGLTexture {
    const gl = this.gl;
    const t = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_2D, t);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texImage2D(gl.TEXTURE_2D, 0, internalFmt, w, h, 0, fmt, type, data);
    return t;
  }

  private makeVao(
    baseBuf: WebGLBuffer,
    baseAttribs: number[],
    idxBuf: WebGLBuffer | null,
    instBuf: WebGLBuffer | null,
    instAttribs: number[],
  ): WebGLVertexArrayObject {
    const gl = this.gl;
    const vao = gl.createVertexArray()!;
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, baseBuf);
    const baseStride = baseAttribs.reduce((a, b) => a + b, 0) * 4;
    let loc = 0;
    let off = 0;
    for (const comps of baseAttribs) {
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, comps, gl.FLOAT, false, baseStride, off);
      off += comps * 4;
      loc++;
    }
    if (idxBuf) gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, idxBuf);
    if (instBuf && instAttribs.length > 0) {
      gl.bindBuffer(gl.ARRAY_BUFFER, instBuf);
      const instStride = instAttribs.reduce((a, b) => a + b, 0) * 4;
      let ioff = 0;
      for (const comps of instAttribs) {
        gl.enableVertexAttribArray(loc);
        gl.vertexAttribPointer(loc, comps, gl.FLOAT, false, instStride, ioff);
        gl.vertexAttribDivisor(loc, 1);
        ioff += comps * 4;
        loc++;
      }
    }
    return vao;
  }

  private createLayer(
    quadV: WebGLBuffer, quadI: WebGLBuffer, ribV: WebGLBuffer,
    boxV: WebGLBuffer, boxI: WebGLBuffer, arrV: WebGLBuffer, arrI: WebGLBuffer,
  ): LayerGpuBuffers {
    const gl = this.gl;
    const vbos = Array.from({ length: 9 }, () => gl.createBuffer()!);
    const vaos = [
      this.makeVao(quadV, [2], quadI, vbos[0], [4, 4, 4, 4]),
      this.makeVao(quadV, [2], quadI, vbos[1], [4, 4, 4, 4]),
      this.makeVao(boxV, [3], boxI, vbos[2], [4, 4, 4, 4]),
      this.makeVao(boxV, [3], boxI, vbos[3], [4, 4, 4, 4]),
      this.makeVao(quadV, [2], quadI, vbos[4], [4, 2]),
      this.makeVao(arrV, [4, 3], arrI, vbos[5], [4, 4]),
      this.makeVao(ribV, [2], quadI, vbos[6], [4, 4, 4, 4]),
      this.makeVao(vbos[7], [3, 3, 4], null, null, []),
      this.makeVao(vbos[8], [3, 3, 4], null, null, []),
    ];
    const contactTex = this.createTex(gl.RGBA8, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([128, 128, 128, 0]));
    return {
      vbos,
      vaos,
      counts: [0, 0, 0, 0, 0, 0, 0, 0, 0],
      contactTex,
      hasContact: false,
      contactRange: 3.0,
      bondStubRadius: 0.14,
      bondStubReach: 2.9,
      junctionRadius: 0.45,
    };
  }

  uploadLayer(target: LayerGpuBuffers, data: RenderLayerData): void {
    const gl = this.gl;
    for (let s = 0; s < 9; s++) {
      const cnt = data.counts[s] || 0;
      target.counts[s] = cnt;
      if (cnt > 0) {
        gl.bindBuffer(gl.ARRAY_BUFFER, target.vbos[s]);
        gl.bufferData(gl.ARRAY_BUFFER, data.buffers[s].subarray(0, cnt * SLOT_STRIDES[s]), gl.DYNAMIC_DRAW);
      }
    }
    target.bondStubRadius = data.bondStubRadius;
    target.bondStubReach = data.bondStubReach;
    target.junctionRadius = data.junctionRadius;

    if (data.contact) {
      gl.bindTexture(gl.TEXTURE_2D, target.contactTex);
      gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
      gl.texImage2D(
        gl.TEXTURE_2D, 0, gl.RGBA8,
        data.contact.width, data.contact.height, 0,
        gl.RGBA, gl.UNSIGNED_BYTE, data.contact.rgba,
      );
      target.hasContact = true;
      target.contactRange = data.contact.range;
    } else {
      target.hasContact = false;
    }
  }

  drawViewportPass(
    layer: LayerGpuBuffers,
    vpX: number, vpY: number, vpW: number, vpH: number,
    viewMatrix: Float32Array, projMatrix: Float32Array,
    selectedAtom: number, hoverAtom: number,
  ): void {
    const gl = this.gl;
    const [pBack, pAtom, pBond, pHalo, pGlyph, pRibbon, pMesh] = this.progs;
    const setCam = (p: WebGLProgram, withVp = false) => {
      gl.useProgram(p);
      const u = this.uLocs.get(p)!;
      gl.uniformMatrix4fv(u.u_view, false, viewMatrix);
      gl.uniformMatrix4fv(u.u_proj, false, projMatrix);
      if (withVp) gl.uniform2f(u.u_viewportSize, vpW, vpH);
      return u;
    };

    gl.enable(gl.SCISSOR_TEST);
    gl.viewport(vpX, vpY, vpW, vpH);
    gl.scissor(vpX, vpY, vpW, vpH);
    gl.clearColor(0.043, 0.188, 0.208, 1.0);
    gl.depthMask(true);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);

    // 0. Backdrop
    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    gl.depthMask(false);
    gl.useProgram(pBack);
    gl.bindVertexArray(this.emptyVao);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    // 1. Opaque ray-cast sphere impostors
    gl.enable(gl.DEPTH_TEST);
    gl.depthFunc(gl.LEQUAL);
    gl.depthMask(true);
    gl.disable(gl.CULL_FACE);

    if (layer.counts[SLOT_ATOM_OP] > 0) {
      const u = setCam(pAtom, true);
      gl.uniform1f(u.u_selectedAtom, selectedAtom);
      gl.uniform1f(u.u_hoverAtom, hoverAtom);
      gl.uniform1f(u.u_hasContact, layer.hasContact ? 1 : 0);
      gl.uniform1f(u.u_contactRange, layer.contactRange);
      gl.uniform1f(u.u_contactStrength, 0.92);
      gl.uniform1f(u.u_bondStubRadius, layer.bondStubRadius);
      gl.uniform1f(u.u_bondStubReach, layer.bondStubReach);
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, layer.contactTex);
      gl.uniform1i(u.u_contactTex, 0);
      gl.activeTexture(gl.TEXTURE1);
      gl.bindTexture(gl.TEXTURE_2D, this.radiusTex);
      gl.uniform1i(u.u_radiusTex, 1);
      gl.bindVertexArray(layer.vaos[SLOT_ATOM_OP]);
      gl.drawElementsInstanced(gl.TRIANGLES, 6, gl.UNSIGNED_SHORT, 0, layer.counts[SLOT_ATOM_OP]);
    }

    // 2. Opaque ray-cast cylinder bonds
    if (layer.counts[SLOT_BOND_OP] > 0) {
      gl.enable(gl.CULL_FACE);
      gl.cullFace(gl.BACK);
      const u = setCam(pBond, true);
      gl.uniform1f(u.u_junctionRadius, layer.junctionRadius);
      gl.uniform1f(u.u_junctionStrength, 0.72);
      gl.bindVertexArray(layer.vaos[SLOT_BOND_OP]);
      gl.drawElementsInstanced(gl.TRIANGLES, 36, gl.UNSIGNED_SHORT, 0, layer.counts[SLOT_BOND_OP]);
      gl.disable(gl.CULL_FACE);
    }

    // 3. Opaque 3D meshes
    if (layer.counts[SLOT_MESH_OP] > 0) {
      setCam(pMesh);
      gl.bindVertexArray(layer.vaos[SLOT_MESH_OP]);
      gl.drawArrays(gl.TRIANGLES, 0, layer.counts[SLOT_MESH_OP]);
    }

    // 4. Instanced 3D T4 force-error vector cones
    if (layer.counts[SLOT_GLYPH] > 0) {
      setCam(pGlyph);
      gl.bindVertexArray(layer.vaos[SLOT_GLYPH]);
      gl.drawElementsInstanced(gl.TRIANGLES, this.arrowIdxCount, gl.UNSIGNED_SHORT, 0, layer.counts[SLOT_GLYPH]);
    }

    // 5. Translucent passes
    gl.enable(gl.BLEND);
    gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.depthMask(false);

    if (layer.counts[SLOT_RIBBON] > 0) {
      setCam(pRibbon, true);
      gl.bindVertexArray(layer.vaos[SLOT_RIBBON]);
      gl.drawElementsInstanced(gl.TRIANGLES, 6, gl.UNSIGNED_SHORT, 0, layer.counts[SLOT_RIBBON]);
    }
    if (layer.counts[SLOT_MESH_TR] > 0) {
      setCam(pMesh);
      gl.bindVertexArray(layer.vaos[SLOT_MESH_TR]);
      gl.drawArrays(gl.TRIANGLES, 0, layer.counts[SLOT_MESH_TR]);
    }
    if (layer.counts[SLOT_BOND_TR] > 0) {
      gl.enable(gl.CULL_FACE);
      gl.cullFace(gl.BACK);
      const u = setCam(pBond, true);
      gl.uniform1f(u.u_junctionRadius, 0);
      gl.uniform1f(u.u_junctionStrength, 0);
      gl.bindVertexArray(layer.vaos[SLOT_BOND_TR]);
      gl.drawElementsInstanced(gl.TRIANGLES, 36, gl.UNSIGNED_SHORT, 0, layer.counts[SLOT_BOND_TR]);
      gl.disable(gl.CULL_FACE);
    }
    if (layer.counts[SLOT_ATOM_GH] > 0) {
      const u = setCam(pAtom, true);
      gl.uniform1f(u.u_selectedAtom, -1);
      gl.uniform1f(u.u_hoverAtom, -1);
      gl.uniform1f(u.u_hasContact, 0);
      gl.bindVertexArray(layer.vaos[SLOT_ATOM_GH]);
      gl.drawElementsInstanced(gl.TRIANGLES, 6, gl.UNSIGNED_SHORT, 0, layer.counts[SLOT_ATOM_GH]);
    }
    if (layer.counts[SLOT_HALO] > 0) {
      setCam(pHalo);
      gl.bindVertexArray(layer.vaos[SLOT_HALO]);
      gl.drawElementsInstanced(gl.TRIANGLES, 6, gl.UNSIGNED_SHORT, 0, layer.counts[SLOT_HALO]);
    }

    gl.bindVertexArray(null);
    gl.depthMask(true);
    gl.disable(gl.BLEND);
    gl.disable(gl.SCISSOR_TEST);
  }

  destroy(): void {
    const gl = this.gl;
    for (const l of [this.primaryLayer, this.secondaryLayer]) {
      for (const b of l.vbos) gl.deleteBuffer(b);
      for (const v of l.vaos) gl.deleteVertexArray(v);
      gl.deleteTexture(l.contactTex);
    }
    gl.deleteVertexArray(this.emptyVao);
    for (const b of this.staticBufs) gl.deleteBuffer(b);
    gl.deleteTexture(this.radiusTex);
    for (const p of this.progs) gl.deleteProgram(p);
  }
}
