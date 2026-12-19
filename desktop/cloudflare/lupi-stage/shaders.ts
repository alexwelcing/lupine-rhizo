/**
 * WebGL2 GLSL ES 3.00 shaders ported directly from Lupi's TSL pipeline:
 * - packages/scene/src/tsl/impostorKit.ts (raySphere, rayCappedCylinder, sphereOcclusion,
 *   5-panel ANALYTIC_SOFTBOX_RIG, Cook-Torrance GGX + clearcoat + Burley wrap + subsurface BRDF)
 * - packages/scene/src/tsl/atomImpostorMaterial.ts (tangent-plane quad, 8-neighbor contact occlusion,
 *   analytic [hkl] half-space/slab slicer with solid lit cross-section disc capping,
 *   ghost Fresnel translucency, selection/PTX spotlight rim glow, exact gl_FragDepth)
 * - packages/scene/src/tsl/bondImpostorMaterial.ts (view-space right-handed box, solid/dashed/dotted +
 *   tapered AQUA->APRICOT->RUST displacement filaments, junction sphere occlusion, [hkl] clip, exact gl_FragDepth)
 * - <AtomHalos /> CALM gamma radial corona halos (AQUA / APRICOT / pulsing RUST)
 * - <VectorGlyphs /> instanced 3D cylindrical shaft + cone arrowhead glyphs
 * - Screen-space anti-aliased 3D line ribbons (<SimulationCell />, <AtomTrails />, lock cages, collision chords)
 * - Translucent/lit 3D triangle overlays (PS4 tetrahedra, Marching-Tetrahedra isosurfaces, NEB arches, Born shells)
 */

export interface ClipSliceUniforms {
  enabled: boolean;
  normalWorld: [number, number, number];
  offsetWorld: number;
  slabThickness: number;
  capCrossSection: boolean;
}

const CLIP_SLICE_GLSL = `
uniform float u_clipEnabled;
uniform vec3 u_clipNormal;
uniform float u_clipOffset;
uniform float u_clipSlab;

bool lupiOutsideClip(vec3 worldP) {
  if (u_clipEnabled < 0.5) return false;
  float d = dot(worldP, u_clipNormal);
  if (d > u_clipOffset) return true;
  if (u_clipSlab > 0.0 && d < u_clipOffset - u_clipSlab) return true;
  return false;
}
`;

const SHARED_BRDF_GLSL = `
vec3 toViewDir(mat4 viewMat, vec3 worldDir) {
  return normalize((viewMat * vec4(worldDir, 0.0)).xyz);
}

float sphereOcclusion(vec3 p, vec3 n, vec3 c, float r) {
  vec3 v = c - p;
  float d = max(length(v), 1e-4);
  float h = dot(n, v);
  float horizon = clamp((h + r) / (d + r), 0.0, 1.0);
  float rd = r / d;
  return min(rd * rd, 1.0) * horizon;
}

vec3 analyticEnvironment(vec3 dir, float roughness, vec3 upView) {
  float up = dot(dir, upView);
  vec3 sky = vec3(0.86, 0.90, 0.97);
  vec3 horizon = vec3(0.62, 0.62, 0.64);
  vec3 ground = vec3(0.30, 0.28, 0.27);
  vec3 base = up >= 0.0 ? mix(horizon, sky, up) : mix(horizon, ground, -up);
  float band = smoothstep(0.35, 0.95, up) * (1.0 - roughness * 0.7);
  return base + vec3(0.55) * band;
}

float softboxPanel(vec3 dir, vec3 toPanel, vec3 upView, float halfW, float halfH, float roughness) {
  float z = dot(dir, toPanel);
  if (z <= 0.0) return 0.0;
  vec3 side = normalize(cross(upView, toPanel) + vec3(0.0, 0.0, 1e-4));
  vec3 lift = cross(toPanel, side);
  float invZ = 1.0 / max(z, 1e-3);
  float x = abs(dot(dir, side) * invZ);
  float y = abs(dot(dir, lift) * invZ);
  float grow = roughness * roughness * 1.25;
  float w = grow + halfW;
  float h = grow + halfH;
  float fx = 1.0 - smoothstep(0.16, 1.0, x / w);
  float fy = 1.0 - smoothstep(0.16, 1.0, y / h);
  float energy = (halfW * halfH) / (w * h);
  return fx * fy * energy;
}

vec3 analyticSoftboxSpecular(
  vec3 dir,
  float roughness,
  vec3 upView,
  vec3 keyView,
  vec3 fillView,
  vec3 stripView,
  vec3 rimView,
  vec3 floorView
) {
  vec3 c = vec3(0.0);
  c += vec3(1.000, 0.949, 0.886) * 22.0 * softboxPanel(dir, keyView, upView, 0.45, 0.30, roughness);
  c += vec3(0.867, 0.902, 0.969) * 4.5  * softboxPanel(dir, fillView, upView, 0.50, 0.35, roughness);
  c += vec3(0.957, 0.969, 0.984) * 10.0 * softboxPanel(dir, stripView, upView, 0.65, 0.1125, roughness);
  c += vec3(0.933, 0.953, 1.000) * 7.0  * softboxPanel(dir, rimView, upView, 0.25, 0.175, roughness);
  c += vec3(0.969, 0.925, 0.867) * 0.9  * softboxPanel(dir, floorView, upView, 0.60, 0.40, roughness);
  return c;
}

vec3 lupiShadeSurface(
  vec3 Nrm,
  vec3 baseColor,
  float metalIn,
  float roughIn,
  float subsurfIn,
  float openness,
  vec3 emission,
  float pixelRadius,
  mat4 viewMat
) {
  vec3 V = vec3(0.0, 0.0, 1.0);
  vec3 upView    = toViewDir(viewMat, vec3(0.0, 1.0, 0.0));
  vec3 L         = toViewDir(viewMat, vec3(0.45451948, 0.70710678, 0.54167522));  // az 40, el 45
  vec3 fillDir   = toViewDir(viewMat, vec3(-0.85286853, 0.17364818, -0.49240388)); // az -120, el 10
  vec3 rimDir    = toViewDir(viewMat, vec3(0.29619813, 0.50000000, -0.81379768));  // az 160, el 30
  vec3 stripView = toViewDir(viewMat, vec3(-0.08682409, 0.98480775, 0.15038373));  // az -30, el 80
  vec3 floorView = toViewDir(viewMat, vec3(0.14454396, -0.90630779, 0.39713126));  // az 20, el -65

  vec3 H = normalize(L + V);
  float NoL = max(dot(Nrm, L), 0.0);
  float NoV = max(dot(Nrm, V), 0.0);
  float NoH = max(dot(Nrm, H), 0.0);
  float LoH = max(dot(L, H), 0.0);

  float metalness = clamp(metalIn, 0.0, 1.0);
  float aaRoughness = clamp(1.6 / max(pixelRadius, 1.0), 0.0, 0.6);
  float roughness = max(clamp(roughIn, 0.04, 1.0), aaRoughness);

  float alpha = roughness * roughness;
  float a2 = alpha * alpha;
  float dDen = NoH * NoH * (a2 - 1.0) + 1.0;
  float D = a2 / max(dDen * dDen * 3.14159265, 1e-6);
  float k = ((alpha + 1.0) * (alpha + 1.0)) * 0.125;
  float G = (NoV / (NoV * (1.0 - k) + k)) * (NoL / (NoL * (1.0 - k) + k));
  vec3 F0 = mix(vec3(0.04), baseColor, metalness);
  float fresnelRamp = pow(1.0 - LoH, 5.0);
  vec3 F = F0 + (vec3(1.0) - F0) * fresnelRamp;
  vec3 specular = (F * (D * G)) / max(4.0 * NoL * NoV, 1e-6);

  // Subtle dielectric clearcoat polish (tier 2)
  float clearcoat = 0.18 * (1.0 - metalness * 0.65);
  float ccRough = max(0.10, aaRoughness);
  float ccAlpha = ccRough * ccRough;
  float ccA2 = ccAlpha * ccAlpha;
  float ccDen = NoH * NoH * (ccA2 - 1.0) + 1.0;
  float ccD = ccA2 / max(ccDen * ccDen * 3.14159265, 1e-6);
  float ccK = ((ccAlpha + 1.0) * (ccAlpha + 1.0)) * 0.125;
  float ccG = (NoV / (NoV * (1.0 - ccK) + ccK)) * (NoL / (NoL * (1.0 - ccK) + ccK));
  vec3 ccF = vec3(0.04) + vec3(0.96) * fresnelRamp;
  vec3 ccSpec = (ccF * (ccD * ccG)) / max(4.0 * NoL * NoV, 1e-6);
  specular = specular * (vec3(1.0) - ccF * clearcoat) + ccSpec * clearcoat;

  float wrapNoL = max((dot(Nrm, L) + 0.5) / 1.5, 0.0);
  float backLight = pow(max(dot(-Nrm, L), 0.0), 3.0) * subsurfIn;
  vec3 kD = (vec3(1.0) - F) * (1.0 - metalness);
  float wrapNoL2 = max((dot(Nrm, fillDir) + 0.5) / 1.5, 0.0) * 0.30;
  float ambientFloor = 0.15 + subsurfIn * 0.15 + metalness * 0.25;
  float directOcc = mix(1.0, openness, 0.5);

  float rim = pow(1.0 - NoV, 4.0);
  float rimDirMask = max(dot(Nrm, rimDir), 0.0);
  float rimBase = mix(0.15, 0.50, metalness) + subsurfIn * 0.40;
  vec3 rimColor = (mix(vec3(1.0), baseColor, metalness) * rim * rimBase + vec3(0.85, 0.96, 0.92) * rim * 0.22 * rimDirMask) * openness;

  vec3 R = reflect(-V, Nrm);
  float specRough = max(roughness, 0.18);
  vec3 envSpec = analyticEnvironment(R, specRough, upView) +
                 analyticSoftboxSpecular(R, specRough, upView, L, fillDir, stripView, rimDir, floorView);
  vec3 envAvg = analyticEnvironment(Nrm, 1.0, upView) * 0.80;

  vec3 fillLinear = vec3(0.246, 0.246, 1.0);
  vec3 envIrr = envAvg * (ambientFloor + 0.40) * openness;
  vec3 diffIrr = envIrr + vec3(1.0) * (wrapNoL * 0.70 * directOcc) + fillLinear * (wrapNoL2 * openness);

  vec3 color = kD * baseColor * diffIrr
    + F0 * envSpec * ((1.0 - roughness) * 0.5 + 0.5) * openness
    + specular * (NoL * 1.5 * directOcc)
    + baseColor * (backLight * 0.60)
    + rimColor
    + emission;

  return max(color, baseColor * 0.08 * openness);
}

// Khronos PBR Neutral tone mapper + linear -> sRGB transfer
vec3 toneMapAndEncodeSrgb(vec3 color) {
  vec3 x = max(color, vec3(0.0));
  const float startCompression = 0.76;
  const float desaturation = 0.15;
  float peak = max(x.r, max(x.g, x.b));
  if (peak >= startCompression) {
    float d = 1.0 - startCompression;
    float newPeak = 1.0 - (d * d) / (peak + d - startCompression);
    x *= newPeak / max(peak, 1e-6);
    float g = 1.0 - 1.0 / (desaturation * (peak - newPeak) + 1.0);
    x = mix(x, vec3(newPeak), g);
  }
  vec3 lo = x * 12.92;
  vec3 hi = 1.055 * pow(clamp(x, 0.0, 1.0), vec3(1.0 / 2.4)) - 0.055;
  return clamp(mix(lo, hi, step(vec3(0.0031308), x)), 0.0, 1.0);
}
`;

export const BACKDROP_VS = `#version 300 es
precision highp float;
out vec2 v_uv;
void main() {
  vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
  v_uv = p;
  gl_Position = vec4(p * 2.0 - 1.0, 0.9999, 1.0);
}
`;

export const BACKDROP_FS = `#version 300 es
precision highp float;
in vec2 v_uv;
out vec4 fragColor;
void main() {
  vec2 c = v_uv - vec2(0.5, 0.54);
  float r2 = dot(c, c);
  vec3 center = vec3(0.068, 0.108, 0.155); // obsidian mineral core #111b27
  vec3 mid    = vec3(0.043, 0.075, 0.106); // GOHOME Obsidian #0b131b
  vec3 edge   = vec3(0.024, 0.042, 0.062); // archival dark plate #060b10
  vec3 col = mix(center, mid, smoothstep(0.0, 0.34, r2));
  col = mix(col, edge, smoothstep(0.22, 0.78, r2));
  // Subtle overhead studio ambient sheen
  col += vec3(0.014, 0.026, 0.046) * smoothstep(0.35, 1.0, v_uv.y);
  fragColor = vec4(col, 1.0);
}
`;

export const ATOM_VS = `#version 300 es
precision highp float;
precision highp int;

layout(location = 0) in vec2 a_quadCorner;
layout(location = 1) in vec4 a_centerRadius; // xyz = world center, w = radius
layout(location = 2) in vec4 a_colorAlpha;   // rgb = linear baseColor, a = opacity
layout(location = 3) in vec4 a_material;     // x = metalness, y = roughness, z = subsurface, w = atomIndex
layout(location = 4) in vec4 a_emission;     // rgb = linear emission, w = modeFlags (1 = ghost, 2 = spotlight)

uniform mat4 u_view;
uniform mat4 u_proj;
uniform vec2 u_viewportSize;
uniform float u_selectedAtom;
uniform float u_hoverAtom;
uniform float u_glowWeight;
uniform float u_clipEnabled;
uniform vec3 u_clipNormal;
uniform float u_clipOffset;
uniform float u_clipSlab;

out vec3 v_viewCenter;
out vec3 v_worldCenter;
out vec3 v_proxy;
out float v_radius;
out vec3 v_color;
out float v_alpha;
out float v_pixelRadius;
out vec3 v_mat;
out float v_atomIndex;
out vec3 v_emission;
out float v_flags;
out float v_glow;

void main() {
  float atomIdx = a_material.w;
  bool isSel = (u_selectedAtom >= 0.0 && abs(atomIdx - u_selectedAtom) < 0.5);
  bool isHov = (u_hoverAtom >= 0.0 && abs(atomIdx - u_hoverAtom) < 0.5);
  float uiScale = clamp(u_glowWeight, 0.0, 1.0);
  float swell = 1.0 + (isSel ? 0.07 : (isHov ? 0.05 : 0.0)) * uiScale;
  float radius = a_centerRadius.w * swell;

  if (radius <= 0.0 || a_colorAlpha.a <= 0.001) {
    gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
    return;
  }

  // Conservative world-space sphere cull against active [hkl] half-space / slab
  if (u_clipEnabled > 0.5) {
    float dc = dot(a_centerRadius.xyz, u_clipNormal);
    if (dc - radius > u_clipOffset) {
      gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
      return;
    }
    if (u_clipSlab > 0.0 && dc + radius < u_clipOffset - u_clipSlab) {
      gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
      return;
    }
  }

  vec3 viewCenter = (u_view * vec4(a_centerRadius.xyz, 1.0)).xyz;
  float viewDepth = max(-viewCenter.z, 1e-4);
  float pixelScale = abs(u_proj[1][1]) * u_viewportSize.y * 0.5;
  float pixelRadius = (radius * pixelScale) / viewDepth;

  if (pixelRadius < 0.35) {
    gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
    return;
  }

  // Perspective-aligned tangent-plane quad so off-axis sliced discs never parallax-clip
  float qz = min(viewCenter.z + radius, -0.065);
  vec2 qCenter = viewCenter.xy * (qz / min(viewCenter.z, -1e-4));
  vec3 quadView = vec3(
    qCenter + a_quadCorner * (radius * 1.38),
    qz
  );

  v_viewCenter = viewCenter;
  v_worldCenter = a_centerRadius.xyz;
  v_proxy = quadView;
  v_radius = radius;
  v_color = a_colorAlpha.rgb;
  v_alpha = a_colorAlpha.a;
  v_pixelRadius = pixelRadius;
  v_mat = a_material.xyz;
  v_atomIndex = atomIdx;
  v_emission = a_emission.rgb;
  v_flags = a_emission.w;
  v_glow = (isSel ? 1.15 : (isHov ? 0.65 : 0.0)) * u_glowWeight;

  gl_Position = u_proj * vec4(quadView, 1.0);
}
`;

export const ATOM_FS = `#version 300 es
precision highp float;
precision highp int;
precision highp sampler2D;

in vec3 v_viewCenter;
in vec3 v_worldCenter;
in vec3 v_proxy;
in float v_radius;
in vec3 v_color;
in float v_alpha;
in float v_pixelRadius;
in vec3 v_mat;
in float v_atomIndex;
in vec3 v_emission;
in float v_flags;
in float v_glow;

uniform mat4 u_view;
uniform mat4 u_invView;
uniform mat4 u_proj;
uniform sampler2D u_contactTex;
uniform sampler2D u_radiusTex;
uniform float u_hasContact;
uniform float u_contactRange;
uniform float u_contactStrength;
uniform float u_bondStubRadius;
uniform float u_bondStubReach;
uniform float u_capCrossSection;
uniform float u_glowWeight;

${CLIP_SLICE_GLSL}

out vec4 fragColor;

${SHARED_BRDF_GLSL}

void main() {
  vec3 rd = normalize(v_proxy);
  vec3 oc = -v_viewCenter;
  float b = dot(oc, rd);
  float c = dot(oc, oc) - v_radius * v_radius;
  float disc = b * b - c;
  if (disc < 0.0) discard;

  float sq = sqrt(max(disc, 0.0));
  float tSphereNear = -b - sq;
  float tSphereFar = -b + sq;
  if (tSphereFar <= 0.0) discard;

  float tNear = tSphereNear;
  float tFar = tSphereFar;
  bool frontSliced = false;

  if (u_clipEnabled > 0.5) {
    vec3 roW = u_invView[3].xyz;
    vec3 rdW = mat3(u_invView) * rd;
    float s0 = dot(roW, u_clipNormal);
    float sd = dot(rdW, u_clipNormal);

    // Upper half-space: dot(worldP, u_clipNormal) <= u_clipOffset
    if (abs(sd) <= 1e-7) {
      if (s0 > u_clipOffset) discard;
    } else {
      float tHi = (u_clipOffset - s0) / sd;
      if (sd < 0.0) {
        if (tHi > tFar) discard;
        if (tHi > tNear) {
          tNear = tHi;
          frontSliced = true;
        }
      } else {
        if (tHi < tNear) discard;
        if (tHi < tFar) tFar = tHi;
      }
    }

    // Optional finite slab: dot(worldP, u_clipNormal) >= u_clipOffset - u_clipSlab
    if (u_clipSlab > 0.0) {
      float loOffset = u_clipOffset - u_clipSlab;
      if (abs(sd) <= 1e-7) {
        if (s0 < loOffset) discard;
      } else {
        float tLo = (loOffset - s0) / sd;
        if (sd > 0.0) {
          if (tLo > tFar) discard;
          if (tLo > tNear) {
            tNear = tLo;
            frontSliced = true;
          }
        } else {
          if (tLo < tNear) discard;
          if (tLo < tFar) tFar = tLo;
        }
      }
    }

    if (tNear > tFar || tFar <= 0.0) discard;
  }

  float t = tNear;
  bool isCap = false;
  bool isBackShell = false;

  if (frontSliced) {
    if (u_capCrossSection > 0.5) {
      if (tNear <= 0.0) discard;
      t = tNear;
      isCap = true;
    } else {
      if (tFar < tSphereFar - 1e-5 || tFar <= 0.0) discard;
      t = tFar;
      isBackShell = true;
    }
  } else {
    if (t <= 0.0) discard;
  }

  vec3 hitView = rd * t;
  vec4 clipHit = u_proj * vec4(hitView, 1.0);
  if (clipHit.w <= 0.0) discard;
  float ndcZ = clipHit.z / clipHit.w;
  if (ndcZ < -1.0 || ndcZ > 1.0) discard;
  gl_FragDepth = ndcZ * 0.5 + 0.5;

  vec3 toEye = normalize(-hitView);
  vec3 normal;
  if (isCap) {
    vec3 planeN = toViewDir(u_view, -u_clipNormal);
    if (dot(planeN, toEye) < 0.0) planeN = -planeN;
    normal = planeN;
  } else {
    normal = normalize(hitView - v_viewCenter);
    if (isBackShell) normal = -normal;
  }

  float facing = clamp(dot(normal, toEye), 0.0, 1.0);

  // Translucent APRICOT/X-ray ghost sphere mode (ghost_diff / xray_bulk / ghost_shell)
  if (v_flags > 0.5 && v_flags < 1.5) {
    float fresnel = pow(1.0 - facing, 2.35);
    vec3 keyView = toViewDir(u_view, vec3(0.4545, 0.7071, 0.5417));
    float keyLit = max(dot(normal, keyView) * 0.5 + 0.5, 0.0);
    vec3 ghostLin = v_color * (0.45 + 0.75 * keyLit) + v_color * (1.45 * fresnel) + vec3(1.0, 0.82, 0.62) * (0.55 * pow(1.0 - facing, 4.0));
    vec3 ghostSrgb = toneMapAndEncodeSrgb(ghostLin);
    float alpha = clamp(v_alpha * (0.62 + 1.15 * fresnel), 0.04, 0.72);
    fragColor = vec4(ghostSrgb, alpha);
    return;
  }

  // 8-nearest-neighbor Quilez analytic sphere contact occlusion
  float openness = 1.0;
  if (u_hasContact > 0.5 && v_atomIndex >= 0.0) {
    float occ = 0.0;
    int baseIdx = int(v_atomIndex + 0.5) * 8;
    float toModelUnits = u_contactRange / 127.0;
    for (int k = 0; k < 8; k++) {
      int idx = baseIdx + k;
      ivec2 coord = ivec2(idx % 2048, idx / 2048);
      vec4 texel = texelFetch(u_contactTex, coord, 0);
      vec3 offsetBytes = floor(texel.xyz * 255.0 + 0.5) - 128.0;
      float valid = step(0.5, dot(offsetBytes, offsetBytes));
      if (valid > 0.5) {
        vec3 offsetModel = offsetBytes * toModelUnits;
        int nZ = int(floor(texel.w * 255.0 + 0.5));
        float nRadius = texelFetch(u_radiusTex, ivec2(nZ, 0), 0).r;
        float clipWeight = 1.0;
        if (u_clipEnabled > 0.5) {
          vec3 nWorld = v_worldCenter + offsetModel;
          float nd = dot(nWorld, u_clipNormal);
          clipWeight = 1.0 - smoothstep(u_clipOffset - nRadius * 0.25, u_clipOffset + nRadius * 0.55, nd);
          if (u_clipSlab > 0.0) {
            float lo = u_clipOffset - u_clipSlab;
            clipWeight *= smoothstep(lo - nRadius * 0.55, lo + nRadius * 0.25, nd);
          }
        }
        if (clipWeight > 0.01) {
          vec3 offsetView = (u_view * vec4(offsetModel, 0.0)).xyz;
          vec3 nCenter = v_viewCenter + offsetView;
          occ += clipWeight * sphereOcclusion(hitView, normal, nCenter, nRadius);

          float distModel = length(offsetModel);
          if (!isCap && distModel <= u_bondStubReach && nRadius > 1e-4 && u_bondStubRadius > 1e-4) {
            vec3 stubDir = offsetView / max(length(offsetView), 1e-6);
            vec3 stubCenter = v_viewCenter + stubDir * (v_radius + u_bondStubRadius * 0.6);
            occ += clipWeight * sphereOcclusion(hitView, normal, stubCenter, u_bondStubRadius * 1.4);
          }
        }
      }
    }
    openness = 1.0 - min(occ * u_contactStrength, 0.82);
    if (isCap) openness = mix(openness, 1.0, 0.55);
  }

  vec3 baseCol = v_color;
  float rough = v_mat.y;
  if (isCap) {
    // Analytic cross-section disc radial coordinate uDisc in [0, 1] -> concentric mineral section rings & cortical rim
    vec3 rel = hitView - v_viewCenter;
    float dPlane = dot(rel, normal);
    vec3 inPlane = rel - normal * dPlane;
    float rDiscMax = sqrt(max(v_radius * v_radius - dPlane * dPlane, 1e-6));
    float uDisc = clamp(length(inPlane) / rDiscMax, 0.0, 1.0);
    float rings = 0.5 + 0.5 * cos(uDisc * 18.849556);
    float ringFade = (1.0 - smoothstep(0.84, 0.96, uDisc)) * smoothstep(0.05, 0.22, uDisc);
    float outerBevel = smoothstep(0.87, 0.965, uDisc);
    float innerGroove = exp(-pow((uDisc - 0.84) / 0.035, 2.0));
    baseCol = baseCol * (0.94 + 0.11 * rings * ringFade - 0.14 * innerGroove) + mix(baseCol, vec3(1.0), 0.28) * (0.20 * outerBevel);
    rough = mix(rough, 0.20, 0.45);
  }

  vec3 lit = lupiShadeSurface(
    normal,
    baseCol,
    v_mat.x,
    rough,
    isCap ? v_mat.z * 0.35 : v_mat.z,
    openness,
    v_emission,
    v_pixelRadius,
    u_view
  );

  // Selection / hover / PTX spotlight rim glow (atomGlow.ts: #d5ef9c / #79e6c2)
  if (v_glow > 0.0) {
    float rim = pow(1.0 - facing, 2.2);
    vec3 glowCol = vec3(0.66, 0.92, 0.36); // linear #d5ef9c
    lit += glowCol * (rim * 1.25 + 0.12) * v_glow;
  }
  if (v_flags > 1.5) {
    float ptxRim = pow(1.0 - facing, 3.0);
    lit += vec3(0.20, 0.80, 0.56) * ptxRim * 0.45 * clamp(u_glowWeight, 0.25, 1.5);
  }

  fragColor = vec4(toneMapAndEncodeSrgb(lit), v_alpha);
}
`;

export const BOND_VS = `#version 300 es
precision highp float;

layout(location = 0) in vec3 a_boxPos;        // unit box [-1, 1]^3
layout(location = 1) in vec4 a_startRadius;   // xyz = start world, w = radiusStart
layout(location = 2) in vec4 a_endRadius;     // xyz = end world, w = radiusEnd
layout(location = 3) in vec4 a_colorAStyle;   // rgb = linear colorStart, w = style (3=solid,2=dashed,1=dotted,4=filament)
layout(location = 4) in vec4 a_colorBOpacity; // rgb = linear colorEnd, w = opacity

uniform mat4 u_view;
uniform mat4 u_proj;
uniform vec2 u_viewportSize;

out vec3 v_viewA;
out vec3 v_viewB;
out float v_rA;
out float v_rB;
out vec3 v_viewPos;
out vec3 v_colorA;
out vec3 v_colorB;
out float v_style;
out float v_opacity;
out float v_pixelRadius;

void main() {
  vec3 viewA = (u_view * vec4(a_startRadius.xyz, 1.0)).xyz;
  vec3 viewB = (u_view * vec4(a_endRadius.xyz, 1.0)).xyz;
  vec3 axis = viewB - viewA;
  float len = length(axis);
  float maxR = max(a_startRadius.w, a_endRadius.w);

  if (len <= 1e-5 || maxR <= 1e-5 || a_colorBOpacity.w <= 0.001) {
    gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
    return;
  }

  vec3 mid = (viewA + viewB) * 0.5;
  float viewDepth = max(-mid.z, 1e-4);
  float pixelScale = abs(u_proj[1][1]) * u_viewportSize.y * 0.5;
  float pixelRadius = (maxR * pixelScale) / viewDepth;

  if (pixelRadius < 0.25 || viewDepth > 260.0) {
    gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
    return;
  }

  vec3 dir = axis / len;
  vec3 refAxis = abs(dir.y) < 0.99 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0);
  vec3 bu = normalize(cross(dir, refAxis));
  vec3 bv = cross(bu, dir); // Right-handed basis (bu, dir, bv)
  float expand = maxR * 1.08;

  vec3 corner = mix(viewA, viewB, a_boxPos.y * 0.5 + 0.5)
    + bu * (a_boxPos.x * expand)
    + bv * (a_boxPos.z * expand);

  v_viewA = viewA;
  v_viewB = viewB;
  v_rA = a_startRadius.w;
  v_rB = a_endRadius.w;
  v_viewPos = corner;
  v_colorA = a_colorAStyle.rgb;
  v_colorB = a_colorBOpacity.rgb;
  v_style = a_colorAStyle.w;
  v_opacity = a_colorBOpacity.w;
  v_pixelRadius = pixelRadius;

  gl_Position = u_proj * vec4(corner, 1.0);
}
`;

export const BOND_FS = `#version 300 es
precision highp float;

in vec3 v_viewA;
in vec3 v_viewB;
in float v_rA;
in float v_rB;
in vec3 v_viewPos;
in vec3 v_colorA;
in vec3 v_colorB;
in float v_style;
in float v_opacity;
in float v_pixelRadius;

uniform mat4 u_view;
uniform mat4 u_invView;
uniform mat4 u_proj;
uniform float u_junctionRadius;
uniform float u_junctionStrength;

${CLIP_SLICE_GLSL}

out vec4 fragColor;

${SHARED_BRDF_GLSL}

void main() {
  vec3 rd = normalize(v_viewPos);
  vec3 seg = v_viewB - v_viewA;
  float segLen = length(seg);
  if (segLen <= 1e-6) discard;
  vec3 ax = seg / segLen;

  vec3 oc = -v_viewA; // ro = 0
  float card = dot(ax, rd);
  float caoc = dot(ax, oc);
  vec3 dPerp = rd - ax * card;
  vec3 ocPerp = oc - ax * caoc;

  // Linearly tapered cylinder / cone frustum radius: R(y) = v_rA + slope * y
  float slope = (v_rB - v_rA) / segLen;
  float r0 = v_rA + slope * caoc;
  float r1 = slope * card;

  float qa = dot(dPerp, dPerp) - r1 * r1;
  float qb = dot(dPerp, ocPerp) - r0 * r1;
  float qc = dot(ocPerp, ocPerp) - r0 * r0;

  float t = -1.0;
  float flag = -1.0;

  if (abs(qa) > 1e-8) {
    float h = qb * qb - qa * qc;
    if (h >= 0.0) {
      float sq = sqrt(h);
      float t1 = (-qb - sq) / qa;
      float y1 = caoc + t1 * card;
      if (t1 > 0.0 && y1 >= 0.0 && y1 <= segLen) {
        t = t1;
        flag = 0.0;
      } else {
        float t2 = (-qb + sq) / qa;
        float y2 = caoc + t2 * card;
        if (t2 > 0.0 && y2 >= 0.0 && y2 <= segLen) {
          t = t2;
          flag = 0.0;
        }
      }
    }
  }

  if (flag < 0.0 && abs(card) > 1e-6) {
    float t0 = -caoc / card;
    float tEnd = (segLen - caoc) / card;
    bool first0 = t0 < tEnd;
    float tNear = first0 ? t0 : tEnd;
    float tFar = first0 ? tEnd : t0;
    float yNear = first0 ? 0.0 : segLen;
    float yFar = first0 ? segLen : 0.0;
    float rNear = first0 ? v_rA : v_rB;
    float rFar = first0 ? v_rB : v_rA;

    vec3 relNear = rd * tNear - v_viewA - ax * yNear;
    vec3 relFar = rd * tFar - v_viewA - ax * yFar;
    if (tNear > 0.0 && dot(relNear, relNear) <= rNear * rNear) {
      t = tNear;
      flag = 1.0;
    } else if (tFar > 0.0 && dot(relFar, relFar) <= rFar * rFar) {
      t = tFar;
      flag = 1.0;
    }
  }

  if (flag < 0.0 || t <= 0.0) discard;

  vec3 hitView = rd * t;
  if (lupiOutsideClip((u_invView * vec4(hitView, 1.0)).xyz)) discard;

  float axial = clamp(dot(hitView - v_viewA, ax), 0.0, segLen);
  float u = axial / segLen;

  // Dash / dot pattern (style 2 = dashed coordination, style 1 = dotted ionic)
  float st = floor(v_style + 0.5);
  if (st < 2.5) {
    float fromEnd = max(min(axial, segLen - axial), 0.0);
    float period = st < 1.5 ? 0.16 : 0.30;
    float duty = st < 1.5 ? 0.45 : 0.60;
    if (fract(fromEnd / period) > duty) discard;
  }

  vec4 clipHit = u_proj * vec4(hitView, 1.0);
  if (clipHit.w <= 0.0) discard;
  float ndcZ = clipHit.z / clipHit.w;
  if (ndcZ < -1.0 || ndcZ > 1.0) discard;
  gl_FragDepth = ndcZ * 0.5 + 0.5;

  vec3 normal;
  if (flag > 0.5) {
    normal = u < 0.5 ? -ax : ax;
  } else {
    vec3 radial = normalize(hitView - v_viewA - ax * axial);
    normal = normalize(radial - ax * slope);
  }

  vec3 baseColor;
  vec3 emission = vec3(0.0);
  float metalness = 0.35;
  float roughness = 0.42;

  if (st > 3.5) {
    // Style 4: Tapered AQUA (#79e6c2) -> APRICOT (#ffb16f) -> RUST (#a94714) displacement filament
    vec3 cAqua    = vec3(0.191, 0.791, 0.539);
    vec3 cApricot = vec3(1.000, 0.439, 0.158);
    vec3 cRust    = vec3(0.397, 0.063, 0.007);
    vec3 ramp = u < 0.5 ? mix(cAqua, cApricot, u * 2.0) : mix(cApricot, cRust, (u - 0.5) * 2.0);
    baseColor = mix(ramp, v_colorB, 0.35);
    emission = baseColor * 0.28;
    metalness = 0.20;
    roughness = 0.26;
  } else {
    // Two-tone midpoint CPK split
    baseColor = u < 0.5 ? v_colorA : v_colorB;
  }

  float junction = 1.0;
  if (u_junctionRadius > 0.0 && u_junctionStrength > 0.0 && st < 3.5) {
    float occ = sphereOcclusion(hitView, normal, v_viewA, u_junctionRadius)
              + sphereOcclusion(hitView, normal, v_viewB, u_junctionRadius);
    junction = 1.0 - min(occ * u_junctionStrength, 0.82);
  }

  vec3 lit = lupiShadeSurface(
    normal,
    baseColor,
    metalness,
    roughness,
    0.0,
    junction,
    emission,
    v_pixelRadius,
    u_view
  );

  float fade = 1.0 - smoothstep(80.0, 250.0, -hitView.z);
  fragColor = vec4(toneMapAndEncodeSrgb(lit), v_opacity * fade);
}
`;

export const HALO_VS = `#version 300 es
precision highp float;

layout(location = 0) in vec2 a_quadCorner;
layout(location = 1) in vec4 a_haloCenterRadius; // xyz = world center, w = atom radius
layout(location = 2) in vec2 a_haloGammaPulse;   // x = calm_gamma, y = phase

uniform mat4 u_view;
uniform mat4 u_proj;

out vec2 v_uv;
out float v_gamma;
out float v_pulse;
out vec3 v_viewPos;

void main() {
  float gamma = a_haloGammaPulse.x;
  if (gamma <= 0.01 || a_haloCenterRadius.w <= 0.0) {
    gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
    return;
  }
  vec3 viewCenter = (u_view * vec4(a_haloCenterRadius.xyz, 1.0)).xyz;
  float scale = a_haloCenterRadius.w * (gamma >= 2.5 ? 2.85 : (gamma >= 1.0 ? 2.45 : 2.15));
  vec3 quadView = vec3(viewCenter.xy + a_quadCorner * scale, viewCenter.z);

  v_uv = a_quadCorner;
  v_gamma = gamma;
  v_pulse = a_haloGammaPulse.y;
  v_viewPos = quadView;
  gl_Position = u_proj * vec4(quadView, 1.0);
}
`;

export const HALO_FS = `#version 300 es
precision highp float;

in vec2 v_uv;
in float v_gamma;
in float v_pulse;
in vec3 v_viewPos;

uniform mat4 u_invView;

${CLIP_SLICE_GLSL}

out vec4 fragColor;

void main() {
  if (lupiOutsideClip((u_invView * vec4(v_viewPos, 1.0)).xyz)) discard;

  float r = length(v_uv);
  if (r > 1.0 || r < 0.34) discard;

  vec3 aqua    = vec3(0.475, 0.902, 0.761); // #79e6c2
  vec3 apricot = vec3(1.000, 0.694, 0.435); // #ffb16f
  vec3 rust    = vec3(0.880, 0.310, 0.110); // luminous #a94714 / #e04f1c

  vec3 col;
  float strength;
  if (v_gamma < 1.0) {
    col = aqua;
    strength = 0.24 + 0.24 * clamp(v_gamma, 0.0, 1.0);
  } else if (v_gamma < 2.5) {
    float t = (v_gamma - 1.0) / 1.5;
    col = mix(apricot, mix(apricot, rust, 0.35), t);
    strength = 0.44 + 0.24 * t;
  } else {
    float wave = 0.85 + 0.15 * sin(v_pulse * 6.28318);
    col = mix(rust, apricot, 0.22 * (1.0 - smoothstep(0.42, 0.85, r)));
    strength = 0.78 * wave;
  }

  // Crisp inner corona ring at r ~ 0.52 + soft outer radial decay
  float ring = exp(-pow((r - 0.52) / 0.095, 2.0));
  float corona = pow(clamp(1.0 - (r - 0.38) / 0.62, 0.0, 1.0), 2.3) * 0.48;
  float alpha = clamp((ring * 0.85 + corona) * strength, 0.0, 0.88);
  if (alpha < 0.01) discard;

  fragColor = vec4(col, alpha);
}
`;

export const GLYPH_VS = `#version 300 es
precision highp float;

layout(location = 0) in vec4 a_tmplPosPart; // xyz = unit arrow mesh (z along [0,1]), w = axial u [0,1]
layout(location = 1) in vec3 a_tmplNormal;  // unit normal in local arrow frame
layout(location = 2) in vec4 a_glyphOriginWidth; // xyz = world origin, w = radiusScale
layout(location = 3) in vec4 a_glyphVecNorm;     // xyz = scaled world vector, w = magNorm [0..1]

uniform mat4 u_view;
uniform mat4 u_proj;

out vec3 v_viewNormal;
out vec3 v_worldPos;
out float v_axialU;
out float v_magNorm;

void main() {
  vec3 vecWorld = a_glyphVecNorm.xyz;
  float len = length(vecWorld);
  if (len <= 1e-5 || a_glyphOriginWidth.w <= 1e-5) {
    gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
    return;
  }

  vec3 dir = vecWorld / len;
  vec3 refAxis = abs(dir.y) < 0.98 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0);
  vec3 bx = normalize(cross(refAxis, dir));
  vec3 by = cross(dir, bx);

  float rad = a_glyphOriginWidth.w;
  vec3 worldPos = a_glyphOriginWidth.xyz
    + bx * (a_tmplPosPart.x * rad)
    + by * (a_tmplPosPart.y * rad)
    + dir * (a_tmplPosPart.z * len);

  vec3 worldNormal = normalize(
    bx * (a_tmplNormal.x / max(rad, 1e-4)) +
    by * (a_tmplNormal.y / max(rad, 1e-4)) +
    dir * (a_tmplNormal.z / max(len, 1e-4))
  );

  v_viewNormal = normalize((u_view * vec4(worldNormal, 0.0)).xyz);
  v_worldPos = worldPos;
  v_axialU = a_tmplPosPart.w;
  v_magNorm = a_glyphVecNorm.w;
  gl_Position = u_proj * (u_view * vec4(worldPos, 1.0));
}
`;

export const GLYPH_FS = `#version 300 es
precision highp float;

in vec3 v_viewNormal;
in vec3 v_worldPos;
in float v_axialU;
in float v_magNorm;

uniform mat4 u_view;

${CLIP_SLICE_GLSL}

out vec4 fragColor;

${SHARED_BRDF_GLSL}

void main() {
  if (lupiOutsideClip(v_worldPos)) discard;

  // APRICOT (#ffb16f) shaft -> RUST (#a94714) arrowhead tip
  vec3 cApricot = vec3(1.000, 0.439, 0.158);
  vec3 cRust    = vec3(0.460, 0.075, 0.010);
  float tipMix = smoothstep(0.48, 0.85, v_axialU);
  vec3 baseCol = mix(cApricot, cRust, clamp(tipMix * 0.8 + v_magNorm * 0.25, 0.0, 1.0));

  vec3 nrm = normalize(v_viewNormal);
  vec3 lit = lupiShadeSurface(
    nrm,
    baseCol,
    0.25,
    0.30,
    0.10,
    1.0,
    baseCol * (0.18 + 0.16 * v_magNorm),
    18.0,
    u_view
  );
  fragColor = vec4(toneMapAndEncodeSrgb(lit), 1.0);
}
`;

/**
 * Instanced screen-space anti-aliased 3D line ribbons:
 * Works identically on all WebGL2 drivers where gl.lineWidth is clamped to 1.0.
 */
export const RIBBON_VS = `#version 300 es
precision highp float;

layout(location = 0) in vec2 a_ribbonCorner; // x in [0, 1] along segment, y in [-1, 1] across width
layout(location = 1) in vec4 a_segAWidth;    // xyz = world A, w = widthPx
layout(location = 2) in vec4 a_segBDash;     // xyz = world B, w = dashPeriodA (0 = solid)
layout(location = 3) in vec4 a_segColorA;    // rgba sRGB
layout(location = 4) in vec4 a_segColorB;    // rgba sRGB

uniform mat4 u_view;
uniform mat4 u_proj;
uniform vec2 u_viewportSize;

out vec4 v_color;
out float v_cross;
out float v_alongA;
out float v_dashPeriod;
out vec3 v_viewPos;

void main() {
  vec4 vA = u_view * vec4(a_segAWidth.xyz, 1.0);
  vec4 vB = u_view * vec4(a_segBDash.xyz, 1.0);

  // Near-plane guard so segments crossing near plane don't invert in NDC
  const float nearZ = -0.06;
  if (vA.z > nearZ && vB.z > nearZ) {
    gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
    return;
  }
  if (vA.z > nearZ) {
    float t = (nearZ - vA.z) / (vB.z - vA.z);
    vA = mix(vA, vB, clamp(t, 0.0, 1.0));
  } else if (vB.z > nearZ) {
    float t = (nearZ - vB.z) / (vA.z - vB.z);
    vB = mix(vB, vA, clamp(t, 0.0, 1.0));
  }

  vec4 cA = u_proj * vA;
  vec4 cB = u_proj * vB;
  vec2 ndcA = cA.xy / max(cA.w, 1e-5);
  vec2 ndcB = cB.xy / max(cB.w, 1e-5);

  vec2 screenA = ndcA * u_viewportSize * 0.5;
  vec2 screenB = ndcB * u_viewportSize * 0.5;
  vec2 delta = screenB - screenA;
  float lenPx = length(delta);
  vec2 dir = lenPx > 1e-3 ? delta / lenPx : vec2(1.0, 0.0);
  vec2 perp = vec2(-dir.y, dir.x);

  float u = a_ribbonCorner.x;
  vec4 clip = mix(cA, cB, u);
  float halfWidthPx = max(0.75, a_segAWidth.w * 0.5 + 0.65);
  vec2 offsetNdc = (perp * (a_ribbonCorner.y * halfWidthPx)) / max(u_viewportSize * 0.5, vec2(1.0));
  clip.xy += offsetNdc * clip.w;

  float worldLen = length(a_segBDash.xyz - a_segAWidth.xyz);
  v_color = mix(a_segColorA, a_segColorB, u);
  v_cross = a_ribbonCorner.y;
  v_alongA = u * worldLen;
  v_dashPeriod = a_segBDash.w;
  v_viewPos = mix(vA.xyz, vB.xyz, u);
  gl_Position = clip;
}
`;

export const RIBBON_FS = `#version 300 es
precision highp float;

in vec4 v_color;
in float v_cross;
in float v_alongA;
in float v_dashPeriod;
in vec3 v_viewPos;

uniform mat4 u_invView;

${CLIP_SLICE_GLSL}

out vec4 fragColor;

void main() {
  if (lupiOutsideClip((u_invView * vec4(v_viewPos, 1.0)).xyz)) discard;

  if (v_dashPeriod > 0.001) {
    if (fract(v_alongA / v_dashPeriod) > 0.56) discard;
  }
  float aa = 1.0 - smoothstep(0.58, 1.0, abs(v_cross));
  float alpha = v_color.a * aa;
  if (alpha < 0.01) discard;
  fragColor = vec4(v_color.rgb, alpha);
}
`;

export const MESH_VS = `#version 300 es
precision highp float;

layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_normal;
layout(location = 2) in vec4 a_color; // sRGB + alpha

uniform mat4 u_view;
uniform mat4 u_proj;

out vec3 v_viewPos;
out vec3 v_worldPos;
out vec3 v_viewNormal;
out vec4 v_color;

void main() {
  vec4 vp = u_view * vec4(a_pos, 1.0);
  v_viewPos = vp.xyz;
  v_worldPos = a_pos;
  v_viewNormal = normalize((u_view * vec4(a_normal, 0.0)).xyz);
  v_color = a_color;
  gl_Position = u_proj * vp;
}
`;

export const MESH_FS = `#version 300 es
precision highp float;

in vec3 v_viewPos;
in vec3 v_worldPos;
in vec3 v_viewNormal;
in vec4 v_color;

uniform mat4 u_view;

${CLIP_SLICE_GLSL}

out vec4 fragColor;

void main() {
  if (lupiOutsideClip(v_worldPos)) discard;

  vec3 N = normalize(v_viewNormal);
  if (!gl_FrontFacing) N = -N;
  vec3 V = normalize(-v_viewPos);
  vec3 L = normalize((u_view * vec4(0.4545, 0.7071, 0.5417, 0.0)).xyz);
  vec3 H = normalize(L + V);

  float NoL = max(dot(N, L) * 0.5 + 0.5, 0.0);
  float NoV = clamp(dot(N, V), 0.0, 1.0);
  float spec = pow(max(dot(N, H), 0.0), 36.0) * 0.42;
  float fresnel = pow(1.0 - NoV, 2.6);

  vec3 col = v_color.rgb * (0.46 + 0.58 * NoL) + vec3(0.92, 0.98, 0.96) * spec + v_color.rgb * (0.38 * fresnel);
  float alpha = v_color.a < 0.98
    ? clamp(v_color.a * (0.68 + 0.85 * fresnel), 0.04, 0.92)
    : 1.0;
  fragColor = vec4(clamp(col, 0.0, 1.0), alpha);
}
`;
