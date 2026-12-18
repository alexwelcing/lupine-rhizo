/**
 * Quaternion orbit/pan/zoom camera with withCameraGlide spring damping,
 * perspective frustum fitting (Lupi cameraFit.ts), and 0-FPS idle FrameDemandDriver.
 */

import type { CameraPresetName } from './types.ts';

export type Vec3 = [number, number, number];
export type Quat = [number, number, number, number]; // [x, y, z, w]

export function vec3Norm(v: Vec3): Vec3 {
  const len = Math.hypot(v[0], v[1], v[2]);
  if (len < 1e-12) return [0, 0, 1];
  return [v[0] / len, v[1] / len, v[2] / len];
}

export function vec3Cross(a: Vec3, b: Vec3): Vec3 {
  return [
    a[1] * b[2] - a[2] * b[1],
    a[2] * b[0] - a[0] * b[2],
    a[0] * b[1] - a[1] * b[0],
  ];
}

export function vec3Dot(a: Vec3, b: Vec3): number {
  return a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
}

export function quatNormalize(q: Quat): Quat {
  const len = Math.hypot(q[0], q[1], q[2], q[3]);
  if (len < 1e-12) return [0, 0, 0, 1];
  return [q[0] / len, q[1] / len, q[2] / len, q[3] / len];
}

export function quatMultiply(a: Quat, b: Quat): Quat {
  return [
    a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
    a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
    a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
    a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
  ];
}

export function quatFromAxisAngle(axis: Vec3, rad: number): Quat {
  const n = vec3Norm(axis);
  const half = rad * 0.5;
  const s = Math.sin(half);
  return quatNormalize([n[0] * s, n[1] * s, n[2] * s, Math.cos(half)]);
}

export function quatRotateVec3(q: Quat, v: Vec3): Vec3 {
  const qx = q[0], qy = q[1], qz = q[2], qw = q[3];
  const tx = 2 * (qy * v[2] - qz * v[1]);
  const ty = 2 * (qz * v[0] - qx * v[2]);
  const tz = 2 * (qx * v[1] - qy * v[0]);
  return [
    v[0] + qw * tx + (qy * tz - qz * ty),
    v[1] + qw * ty + (qz * tx - qx * tz),
    v[2] + qw * tz + (qx * ty - qy * tx),
  ];
}

export function quatSlerp(a: Quat, bIn: Quat, t: number): Quat {
  let bx = bIn[0], by = bIn[1], bz = bIn[2], bw = bIn[3];
  let cosom = a[0] * bx + a[1] * by + a[2] * bz + a[3] * bw;
  if (cosom < 0) {
    cosom = -cosom;
    bx = -bx; by = -by; bz = -bz; bw = -bw;
  }
  let s0: number;
  let s1: number;
  if (1.0 - cosom > 1e-5) {
    const omega = Math.acos(Math.min(1, cosom));
    const sinom = Math.sin(omega);
    s0 = Math.sin((1.0 - t) * omega) / sinom;
    s1 = Math.sin(t * omega) / sinom;
  } else {
    s0 = 1.0 - t;
    s1 = t;
  }
  return quatNormalize([
    s0 * a[0] + s1 * bx,
    s0 * a[1] + s1 * by,
    s0 * a[2] + s1 * bz,
    s0 * a[3] + s1 * bw,
  ]);
}

/** Build unit quaternion from right-handed orthonormal basis columns (right, up, back). */
export function quatFromBasis(right: Vec3, up: Vec3, back: Vec3): Quat {
  const m00 = right[0], m01 = up[0], m02 = back[0];
  const m10 = right[1], m11 = up[1], m12 = back[1];
  const m20 = right[2], m21 = up[2], m22 = back[2];
  const trace = m00 + m11 + m22;
  let q: Quat;
  if (trace > 0) {
    const s = 0.5 / Math.sqrt(trace + 1.0);
    q = [(m21 - m12) * s, (m02 - m20) * s, (m10 - m01) * s, 0.25 / s];
  } else if (m00 > m11 && m00 > m22) {
    const s = 2.0 * Math.sqrt(1.0 + m00 - m11 - m22);
    q = [0.25 * s, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s];
  } else if (m11 > m22) {
    const s = 2.0 * Math.sqrt(1.0 + m11 - m00 - m22);
    q = [(m01 + m10) / s, 0.25 * s, (m12 + m21) / s, (m02 - m20) / s];
  } else {
    const s = 2.0 * Math.sqrt(1.0 + m22 - m00 - m11);
    q = [(m02 + m20) / s, (m12 + m21) / s, 0.25 * s, (m10 - m01) / s];
  }
  return quatNormalize(q);
}

export function presetQuaternion(preset: Exclude<CameraPresetName, 'fit'>): Quat {
  if (preset === 'xy') {
    return [0, 0, 0, 1];
  }
  if (preset === 'xz') {
    // Eye looks along +Y onto XZ plane, X right, Z up -> back = -Y
    return quatFromBasis([1, 0, 0], [0, 0, 1], [0, -1, 0]);
  }
  if (preset === 'yz') {
    // Eye looks along -X onto YZ plane, Y right, Z up -> back = +X
    return quatFromBasis([0, 1, 0], [0, 0, 1], [1, 0, 0]);
  }
  // 'iso': Lupi scientific studio hero isometric angle
  const back = vec3Norm([0.62, 0.46, 0.64]);
  const right = vec3Norm(vec3Cross([0, 1, 0], back));
  const up = vec3Norm(vec3Cross(back, right));
  return quatFromBasis(right, up, back);
}

export function mat4Multiply(out: Float32Array, a: Float32Array, b: Float32Array): Float32Array {
  const a00 = a[0], a01 = a[1], a02 = a[2], a03 = a[3];
  const a10 = a[4], a11 = a[5], a12 = a[6], a13 = a[7];
  const a20 = a[8], a21 = a[9], a22 = a[10], a23 = a[11];
  const a30 = a[12], a31 = a[13], a32 = a[14], a33 = a[15];
  for (let c = 0; c < 4; c++) {
    const b0 = b[c * 4], b1 = b[c * 4 + 1], b2 = b[c * 4 + 2], b3 = b[c * 4 + 3];
    out[c * 4] = b0 * a00 + b1 * a10 + b2 * a20 + b3 * a30;
    out[c * 4 + 1] = b0 * a01 + b1 * a11 + b2 * a21 + b3 * a31;
    out[c * 4 + 2] = b0 * a02 + b1 * a12 + b2 * a22 + b3 * a32;
    out[c * 4 + 3] = b0 * a03 + b1 * a13 + b2 * a23 + b3 * a33;
  }
  return out;
}

export function mat4Perspective(out: Float32Array, fovYRad: number, aspect: number, near: number, far: number): Float32Array {
  const f = 1.0 / Math.tan(fovYRad * 0.5);
  const nf = 1.0 / (near - far);
  out.fill(0);
  out[0] = f / Math.max(1e-4, aspect);
  out[5] = f;
  out[10] = (far + near) * nf;
  out[11] = -1;
  out[14] = 2 * far * near * nf;
  return out;
}

export interface SceneBounds {
  min: Vec3;
  max: Vec3;
  atomPadRadius: number;
}

export class QuaternionCamera {
  quat: Quat = presetQuaternion('iso');
  target: Vec3 = [0, 0, 0];
  distance = 14.0;
  fovDeg = 44.0;

  private goalQuat: Quat = [...this.quat];
  private goalTarget: Vec3 = [0, 0, 0];
  private goalDistance = 14.0;
  private gliding = false;

  readonly viewMatrix = new Float32Array(16);
  readonly projMatrix = new Float32Array(16);
  readonly viewProjMatrix = new Float32Array(16);

  eyePosition(): Vec3 {
    const back = quatRotateVec3(this.quat, [0, 0, 1]);
    return [
      this.target[0] + back[0] * this.distance,
      this.target[1] + back[1] * this.distance,
      this.target[2] + back[2] * this.distance,
    ];
  }

  basis(): { right: Vec3; up: Vec3; back: Vec3 } {
    return {
      right: quatRotateVec3(this.quat, [1, 0, 0]),
      up: quatRotateVec3(this.quat, [0, 1, 0]),
      back: quatRotateVec3(this.quat, [0, 0, 1]),
    };
  }

  fitBoundsDistance(bounds: SceneBounds, aspect: number): { center: Vec3; distance: number; radius: number } {
    const center: Vec3 = [
      (bounds.min[0] + bounds.max[0]) * 0.5,
      (bounds.min[1] + bounds.max[1]) * 0.5,
      (bounds.min[2] + bounds.max[2]) * 0.5,
    ];
    const halfDiag = Math.hypot(
      (bounds.max[0] - bounds.min[0]) * 0.5,
      (bounds.max[1] - bounds.min[1]) * 0.5,
      (bounds.max[2] - bounds.min[2]) * 0.5,
    );
    const contentRadius = Math.max(0.9, (halfDiag + Math.max(0.3, bounds.atomPadRadius)) * 1.16);
    const vHalf = (this.fovDeg * Math.PI) / 360;
    const hHalf = Math.atan(Math.tan(vHalf) * Math.max(0.25, aspect));
    const lim = Math.max(0.08, Math.min(vHalf, hHalf));
    const distance = Math.max(1.8, contentRadius / Math.sin(lim));
    return { center, distance, radius: contentRadius };
  }

  applyPreset(preset: CameraPresetName, bounds: SceneBounds, aspect: number, immediate = false): void {
    const fit = this.fitBoundsDistance(bounds, aspect);
    const nextQuat = preset === 'fit' ? [...this.goalQuat] as Quat : presetQuaternion(preset);
    this.withCameraGlide(nextQuat, fit.center, fit.distance, immediate);
  }

  withCameraGlide(quat: Quat, target: Vec3, distance: number, immediate = false): void {
    this.goalQuat = quatNormalize(quat);
    this.goalTarget = [...target];
    this.goalDistance = Math.max(0.8, Math.min(2500, distance));
    if (immediate) {
      this.quat = [...this.goalQuat];
      this.target = [...this.goalTarget];
      this.distance = this.goalDistance;
      this.gliding = false;
    } else {
      this.gliding = true;
    }
  }

  orbit(dxPx: number, dyPx: number, viewportHeightPx: number): void {
    const scale = (Math.PI * 1.65) / Math.max(160, viewportHeightPx);
    const right = quatRotateVec3(this.goalQuat, [1, 0, 0]);
    const up = quatRotateVec3(this.goalQuat, [0, 1, 0]);
    const qYaw = quatFromAxisAngle(up, -dxPx * scale);
    const qPitch = quatFromAxisAngle(right, -dyPx * scale);
    this.goalQuat = quatNormalize(quatMultiply(qYaw, quatMultiply(qPitch, this.goalQuat)));
    // Responsive direct tracking with micro-glide damping
    this.quat = quatSlerp(this.quat, this.goalQuat, 0.72);
    this.gliding = true;
  }

  pan(dxPx: number, dyPx: number, viewportHeightPx: number): void {
    const fovRad = (this.fovDeg * Math.PI) / 180;
    const worldPerPx = (2 * this.goalDistance * Math.tan(fovRad * 0.5)) / Math.max(64, viewportHeightPx);
    const right = quatRotateVec3(this.goalQuat, [1, 0, 0]);
    const up = quatRotateVec3(this.goalQuat, [0, 1, 0]);
    this.goalTarget = [
      this.goalTarget[0] - right[0] * dxPx * worldPerPx + up[0] * dyPx * worldPerPx,
      this.goalTarget[1] - right[1] * dxPx * worldPerPx + up[1] * dyPx * worldPerPx,
      this.goalTarget[2] - right[2] * dxPx * worldPerPx + up[2] * dyPx * worldPerPx,
    ];
    this.target = [
      this.target[0] + (this.goalTarget[0] - this.target[0]) * 0.75,
      this.target[1] + (this.goalTarget[1] - this.target[1]) * 0.75,
      this.target[2] + (this.goalTarget[2] - this.target[2]) * 0.75,
    ];
    this.gliding = true;
  }

  zoom(wheelDeltaY: number): void {
    const clamped = Math.max(-240, Math.min(240, wheelDeltaY));
    const factor = Math.exp(clamped * 0.0014);
    this.goalDistance = Math.max(0.8, Math.min(2500, this.goalDistance * factor));
    this.gliding = true;
  }

  stepGlide(dtSec: number): boolean {
    if (!this.gliding) return false;
    const dt = Math.min(0.06, Math.max(0.001, dtSec));
    const alpha = 1.0 - Math.exp(-16.0 * dt);

    this.quat = quatSlerp(this.quat, this.goalQuat, alpha);
    this.target[0] += (this.goalTarget[0] - this.target[0]) * alpha;
    this.target[1] += (this.goalTarget[1] - this.target[1]) * alpha;
    this.target[2] += (this.goalTarget[2] - this.target[2]) * alpha;
    this.distance += (this.goalDistance - this.distance) * alpha;

    const qDot = Math.abs(
      this.quat[0] * this.goalQuat[0] +
      this.quat[1] * this.goalQuat[1] +
      this.quat[2] * this.goalQuat[2] +
      this.quat[3] * this.goalQuat[3],
    );
    const tErr = Math.hypot(
      this.goalTarget[0] - this.target[0],
      this.goalTarget[1] - this.target[1],
      this.goalTarget[2] - this.target[2],
    );
    const dErr = Math.abs(this.goalDistance - this.distance) / Math.max(1, this.goalDistance);

    if (1.0 - qDot < 1e-5 && tErr < 1e-4 && dErr < 1e-4) {
      this.quat = [...this.goalQuat];
      this.target = [...this.goalTarget];
      this.distance = this.goalDistance;
      this.gliding = false;
      return false;
    }
    return true;
  }

  isGliding(): boolean {
    return this.gliding;
  }

  updateMatrices(aspect: number): { near: number; far: number } {
    const { right, up, back } = this.basis();
    const eye = this.eyePosition();
    const vm = this.viewMatrix;
    // Column-major view matrix with rows = right, up, back
    vm[0] = right[0]; vm[4] = right[1]; vm[8] = right[2]; vm[12] = -vec3Dot(right, eye);
    vm[1] = up[0];    vm[5] = up[1];    vm[9] = up[2];    vm[13] = -vec3Dot(up, eye);
    vm[2] = back[0];  vm[6] = back[1];  vm[10] = back[2]; vm[14] = -vec3Dot(back, eye);
    vm[3] = 0;        vm[7] = 0;        vm[11] = 0;       vm[15] = 1;

    const near = Math.max(0.08, this.distance * 0.03);
    const far = Math.max(150.0, this.distance * 8.0);
    const fovRad = (this.fovDeg * Math.PI) / 180;
    mat4Perspective(this.projMatrix, fovRad, aspect, near, far);
    mat4Multiply(this.viewProjMatrix, this.projMatrix, this.viewMatrix);
    return { near, far };
  }

  /** Project a world-space point into CSS pixel coordinates inside a pane [paneX, paneY, paneW, paneH]. */
  projectToPane(
    world: readonly [number, number, number],
    paneX: number,
    paneY: number,
    paneW: number,
    paneH: number,
  ): { x: number; y: number; visible: boolean } {
    const m = this.viewProjMatrix;
    const x = world[0], y = world[1], z = world[2];
    const cx = m[0] * x + m[4] * y + m[8] * z + m[12];
    const cy = m[1] * x + m[5] * y + m[9] * z + m[13];
    const cz = m[2] * x + m[6] * y + m[10] * z + m[14];
    const cw = m[3] * x + m[7] * y + m[11] * z + m[15];
    if (cw <= 1e-5) return { x: 0, y: 0, visible: false };
    const ndcX = cx / cw;
    const ndcY = cy / cw;
    const ndcZ = cz / cw;
    const visible = ndcZ >= -1.0 && ndcZ <= 1.0 && ndcX >= -1.08 && ndcX <= 1.08 && ndcY >= -1.08 && ndcY <= 1.08;
    return {
      x: paneX + (ndcX * 0.5 + 0.5) * paneW,
      y: paneY + (0.5 - ndcY * 0.5) * paneH,
      visible,
    };
  }

  /** Construct world-space pick ray from pane-local normalized coordinates ndcX, ndcY in [-1, 1]. */
  unprojectRay(ndcX: number, ndcY: number, aspect: number): { ro: Vec3; rd: Vec3; pixelsPerRad: number; paneH: number } {
    const fovRad = (this.fovDeg * Math.PI) / 180;
    const tanHalf = Math.tan(fovRad * 0.5);
    const { right, up, back } = this.basis();
    const eye = this.eyePosition();
    const vx = ndcX * aspect * tanHalf;
    const vy = ndcY * tanHalf;
    const vz = -1.0;
    const dx = right[0] * vx + up[0] * vy + back[0] * vz;
    const dy = right[1] * vx + up[1] * vy + back[1] * vz;
    const dz = right[2] * vx + up[2] * vy + back[2] * vz;
    return {
      ro: eye,
      rd: vec3Norm([dx, dy, dz]),
      pixelsPerRad: 1.0 / Math.max(1e-4, tanHalf),
      paneH: 1,
    };
  }
}

/**
 * FrameDemandDriver: 0 fps / 0% GPU when stationary.
 * Schedules requestAnimationFrame ONLY when invalidated or while camera spring glide is active.
 */
export class FrameDemandDriver {
  private rafId: number | null = null;
  private lastTs = 0;
  private destroyed = false;
  renderedFrames = 0;

  private readonly onDraw: (dtSec: number) => boolean;

  constructor(onDraw: (dtSec: number) => boolean) {
    this.onDraw = onDraw;
  }

  requestRender(): void {
    if (this.destroyed || this.rafId !== null) return;
    if (typeof requestAnimationFrame !== 'function') {
      this.onDraw(1 / 60);
      this.renderedFrames++;
      return;
    }
    this.rafId = requestAnimationFrame((ts) => this.tick(ts));
  }

  private tick(ts: number): void {
    this.rafId = null;
    if (this.destroyed) return;
    const dtSec = this.lastTs > 0 ? Math.min(0.05, Math.max(0.001, (ts - this.lastTs) * 0.001)) : 1 / 60;
    this.lastTs = ts;
    this.renderedFrames++;
    const keepGoing = this.onDraw(dtSec);
    if (keepGoing && !this.destroyed) {
      this.rafId = requestAnimationFrame((nextTs) => this.tick(nextTs));
    } else {
      this.lastTs = 0;
    }
  }

  isIdle(): boolean {
    return this.rafId === null;
  }

  destroy(): void {
    this.destroyed = true;
    if (this.rafId !== null && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
  }
}
