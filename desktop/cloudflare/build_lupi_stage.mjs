#!/usr/bin/env node
/**
 * Reproducible zero-dependency ESM bundler & minifier for Lupi.live WebGL2 Stage.
 * Compiles desktop/cloudflare/lupi-stage/*.ts -> desktop/cloudflare/assets/lupi-stage.js
 */

import { createHash } from 'node:crypto';
import fs from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const SRC_DIR = path.join(HERE, 'lupi-stage');
const ENTRY_FILE = path.join(SRC_DIR, 'index.ts');
const OUT_DIR = path.join(HERE, 'assets');
const OUT_FILE = path.join(OUT_DIR, 'lupi-stage.js');

const PUBLIC_EXPORTS = [
  'registerLupiStage',
  'createLupiStageInstance',
  'decodeLpt1',
  'sampleLpt1AtStep',
  'verifyLpt1InitialSha',
];

const RESERVED_AND_GLOBALS = new Set([
  ...PUBLIC_EXPORTS,
  // JS keywords & literals
  'await', 'break', 'case', 'catch', 'class', 'const', 'continue', 'debugger', 'default', 'delete',
  'do', 'else', 'enum', 'export', 'extends', 'false', 'finally', 'for', 'function', 'if', 'import',
  'in', 'instanceof', 'let', 'new', 'null', 'return', 'super', 'switch', 'this', 'throw', 'true',
  'try', 'typeof', 'var', 'void', 'while', 'with', 'yield', 'async', 'of', 'from', 'as', 'get',
  'set', 'static', 'constructor', 'prototype', 'arguments', 'undefined', 'NaN', 'Infinity',
  // Standard ECMAScript / Web / Node globals
  'globalThis', 'window', 'document', 'navigator', 'location', 'performance', 'console',
  'Math', 'Number', 'String', 'Boolean', 'Object', 'Array', 'Map', 'Set', 'WeakMap', 'WeakSet',
  'Promise', 'Symbol', 'Error', 'TypeError', 'RangeError', 'SyntaxError', 'RegExp', 'Date', 'JSON',
  'DataView', 'ArrayBuffer', 'SharedArrayBuffer', 'Uint8Array', 'Uint8ClampedArray', 'Uint16Array',
  'Uint32Array', 'Int8Array', 'Int16Array', 'Int32Array', 'Float32Array', 'Float64Array', 'Buffer',
  'URL', 'URLSearchParams', 'WebSocket', 'ResizeObserver', 'MutationObserver', 'HTMLElement',
  'Element', 'Node', 'Event', 'CustomEvent', 'PointerEvent', 'MouseEvent', 'WheelEvent', 'DragEvent',
  'WebGL2RenderingContext', 'WebGLRenderingContext', 'CanvasRenderingContext2D',
  'HTMLCanvasElement', 'OffscreenCanvas', 'ImageData', 'Blob', 'MediaRecorder', 'FileReader',
  'TextEncoder', 'TextDecoder',
  'installLupineGlobalFileDrop', 'encodeBase64Bytes', 'parseOnSiteLoopbackSpec', 'sampleLpt1HermiteAtStep',
  'requestAnimationFrame', 'cancelAnimationFrame', 'setTimeout', 'clearTimeout', 'setInterval',
  'clearInterval', 'queueMicrotask', 'fetch', 'atob', 'btoa', 'parseInt', 'parseFloat', 'isNaN',
  'isFinite', 'encodeURIComponent', 'decodeURIComponent',
]);

/** Internal GLSL helper/local names (never uniforms or attributes) safe to shorten inside shader strings. */
const GLSL_INTERNAL_RENAMES = [
  ['analyticSoftboxSpecular', '_sbs'],
  ['toneMapAndEncodeSrgb', '_tme'],
  ['analyticEnvironment', '_aev'],
  ['lupiShadeSurface', '_lss'],
  ['sphereOcclusion', '_soc'],
  ['softboxPanel', '_sbp'],
  ['toViewDir', '_tvd'],
  ['startCompression', '_sc'],
  ['desaturation', '_ds'],
  ['ambientFloor', '_af'],
  ['aaRoughness', '_ar'],
  ['fresnelRamp', '_fr'],
  ['toModelUnits', '_tmu'],
  ['offsetBytes', '_ob'],
  ['offsetModel', '_om'],
  ['offsetView', '_ov'],
  ['pixelRadius', '_pr'],
  ['pixelScale', '_ps'],
  ['viewCenter', '_vc'],
  ['viewDepth', '_vd'],
  ['v_viewCenter', 'v_vc'],
  ['v_pixelRadius', 'v_pr'],
  ['v_atomIndex', 'v_ai'],
  ['v_emission', 'v_em'],
  ['v_viewNormal', 'v_vn'],
  ['v_dashPeriod', 'v_dp'],
  ['a_quadCorner', '_a0'],
  ['a_centerRadius', '_a1'],
  ['a_colorAlpha', '_a2'],
  ['a_material', '_a3'],
  ['a_emission', '_a4'],
  ['a_boxPos', '_b0'],
  ['a_startRadius', '_b1'],
  ['a_endRadius', '_b2'],
  ['a_colorAStyle', '_b3'],
  ['a_colorBOpacity', '_b4'],
  ['a_haloCenterRadius', '_h1'],
  ['a_haloGammaPulse', '_h2'],
  ['a_tmplPosPart', '_g0'],
  ['a_tmplNormal', '_g1'],
  ['a_glyphOriginWidth', '_g2'],
  ['a_glyphVecNorm', '_g3'],
  ['a_ribbonCorner', '_r0'],
  ['a_segAWidth', '_r1'],
  ['a_segBDash', '_r2'],
  ['a_segColorA', '_r3'],
  ['a_segColorB', '_r4'],
];

/** Resolve local TypeScript modules in deterministic topological dependency order. */
function collectModules(entryPath) {
  const visited = new Set();
  const visiting = new Set();
  const ordered = [];

  const visit = (filePath) => {
    const abs = path.resolve(filePath);
    if (visited.has(abs)) return;
    if (visiting.has(abs)) {
      throw new Error(`Circular dependency detected at ${path.relative(HERE, abs)}`);
    }
    visiting.add(abs);
    const raw = fs.readFileSync(abs, 'utf8');
    const importRe =
      /^\s*import\s+(?!\()(?:type\s+)?(?:[^'"]*?\s+from\s+)?['"](\.[^'"]+)['"]\s*;?|\bexport\s+(?:type\s+)?(?:\*|\{[^}]*\})\s+from\s+['"](\.[^'"]+)['"]\s*;?/gm;
    let m;
    while ((m = importRe.exec(raw)) !== null) {
      let spec = m[1] || m[2];
      if (!spec.endsWith('.ts')) spec += '.ts';
      visit(path.resolve(path.dirname(abs), spec));
    }
    visiting.delete(abs);
    visited.add(abs);
    ordered.push({ abs, rel: path.relative(SRC_DIR, abs), raw });
  };

  visit(entryPath);
  return ordered;
}

/** Transform a single TypeScript module into flat scope-safe JavaScript. */
function transformModule(mod) {
  const js = stripTypeScriptTypes(mod.raw, { mode: 'strip' });
  let body = js
    .replace(/^\s*import\s+(?!\()(?:[^'"]*?\s+from\s+)?['"]\.[^'"]+['"]\s*;?\s*$/gm, '')
    .replace(/^\s*export\s+(?:\*|\{[^}]*\})\s+from\s+['"]\.[^'"]+['"]\s*;?\s*$/gm, '')
    .replace(/^\s*export\s*\{\s*\}\s*;?\s*$/gm, '')
    .replace(/^\s*export\s+(?=(?:async\s+)?function\b|class\b|const\b|let\b|var\b)/gm, '');
  return body;
}

/** Compact GLSL ES 3.00 template string content while keeping `#` preprocessor directives valid. */
function minifyGlslTemplate(glsl) {
  const lines = glsl.replace(/\r\n/g, '\n').split('\n');
  const outLines = [];
  for (let rawLine of lines) {
    const cIdx = rawLine.indexOf('//');
    if (cIdx >= 0) rawLine = rawLine.slice(0, cIdx);
    const trimmed = rawLine.trim();
    if (!trimmed) continue;
    if (trimmed.startsWith('#')) {
      outLines.push(trimmed.replace(/\s+/g, ' ') + '\n');
    } else {
      let compact = trimmed
        .replace(/\s+/g, ' ')
        .replace(/\s*([=+*/<>!,;?:()[\]{}|&-])\s*/g, '$1');
      for (const [longName, shortName] of GLSL_INTERNAL_RENAMES) {
        compact = compact.replace(new RegExp(`\\b${longName}\\b`, 'g'), shortName);
      }
      outLines.push(compact);
    }
  }
  let joined = '';
  for (let i = 0; i < outLines.length; i++) {
    const piece = outLines[i];
    joined += piece;
    if (!piece.endsWith('\n') && i + 1 < outLines.length && outLines[i + 1].startsWith('#')) {
      joined += '\n';
    }
  }
  return joined;
}

const REGEX_PRECEDING_KEYWORDS = new Set([
  'return', 'throw', 'case', 'delete', 'void', 'typeof', 'yield', 'await', 'in', 'of', 'instanceof', 'else', 'do',
]);

function canStartRegex(prevSigChar, prevWord) {
  if (!prevSigChar) return true;
  if ('([{:;,=!?&|+-*%^~<>'.includes(prevSigChar)) return true;
  if (prevWord && REGEX_PRECEDING_KEYWORDS.has(prevWord)) return true;
  return false;
}

const isIdentStart = (ch) =>
  (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') || ch === '_' || ch === '$';
const isIdentPart = (ch) => isIdentStart(ch) || (ch >= '0' && ch <= '9');

/**
 * Lexical tokenizer that strips comments, compacts GLSL templates, and emits a flat token stream
 * so safe alpha-equivalence identifier minification can operate without regex guesswork.
 */
function tokenizeJs(source) {
  const src = source.replace(/\r\n/g, '\n');
  const n = src.length;
  let i = 0;
  const tokens = [];
  let prevSig = '';
  let prevWord = '';

  const readTemplate = () => {
    const rawChunks = [];
    const exprTokensList = [];
    i++; // consume `
    let cur = '';
    while (i < n) {
      const ch = src[i];
      if (ch === '\\') {
        cur += src.slice(i, i + 2);
        i += 2;
        continue;
      }
      if (ch === '`') {
        i++;
        rawChunks.push(cur);
        break;
      }
      if (ch === '$' && src[i + 1] === '{') {
        rawChunks.push(cur);
        cur = '';
        i += 2;
        let depth = 1;
        let expr = '';
        while (i < n && depth > 0) {
          const ec = src[i];
          if (ec === "'" || ec === '"' || ec === '`') {
            const q = ec;
            expr += ec;
            i++;
            while (i < n) {
              if (src[i] === '\\') {
                expr += src.slice(i, i + 2);
                i += 2;
                continue;
              }
              expr += src[i];
              if (src[i++] === q) break;
            }
            continue;
          }
          if (ec === '{') depth++;
          else if (ec === '}') {
            depth--;
            if (depth === 0) {
              i++;
              break;
            }
          }
          expr += ec;
          i++;
        }
        exprTokensList.push(tokenizeJs(expr));
        continue;
      }
      cur += ch;
      i++;
    }
    const combined = rawChunks.join('');
    const isGlsl = combined.includes('#version 300 es') || combined.includes('vec3 toViewDir(');
    return {
      kind: 'template',
      rawChunks: isGlsl ? rawChunks.map(minifyGlslTemplate) : rawChunks,
      exprTokensList,
    };
  };

  while (i < n) {
    const ch = src[i];

    // Whitespace
    if (ch === ' ' || ch === '\t' || ch === '\n' || ch === '\r') {
      let hasNl = false;
      while (i < n && (src[i] === ' ' || src[i] === '\t' || src[i] === '\n' || src[i] === '\r')) {
        if (src[i] === '\n') hasNl = true;
        i++;
      }
      tokens.push({ kind: 'ws', value: hasNl ? '\n' : ' ' });
      continue;
    }

    // Line comment
    if (ch === '/' && src[i + 1] === '/') {
      i += 2;
      while (i < n && src[i] !== '\n') i++;
      continue;
    }

    // Block comment
    if (ch === '/' && src[i + 1] === '*') {
      i += 2;
      let hasNl = false;
      while (i < n && !(src[i] === '*' && src[i + 1] === '/')) {
        if (src[i] === '\n') hasNl = true;
        i++;
      }
      i += 2;
      tokens.push({ kind: 'ws', value: hasNl ? '\n' : ' ' });
      continue;
    }

    // String
    if (ch === "'" || ch === '"') {
      const quote = ch;
      let lit = quote;
      i++;
      while (i < n) {
        if (src[i] === '\\') {
          lit += src.slice(i, i + 2);
          i += 2;
          continue;
        }
        const c = src[i++];
        lit += c;
        if (c === quote) break;
      }
      tokens.push({ kind: 'string', value: lit });
      prevSig = quote;
      prevWord = '';
      continue;
    }

    // Template
    if (ch === '`') {
      tokens.push(readTemplate());
      prevSig = '`';
      prevWord = '';
      continue;
    }

    // Regex
    if (ch === '/' && src[i + 1] !== '/' && src[i + 1] !== '*' && canStartRegex(prevSig, prevWord)) {
      let rx = '/';
      i++;
      let inClass = false;
      while (i < n) {
        const c = src[i++];
        rx += c;
        if (c === '\\') {
          if (i < n) rx += src[i++];
          continue;
        }
        if (c === '[') inClass = true;
        else if (c === ']') inClass = false;
        else if (c === '/' && !inClass) break;
      }
      while (i < n && isIdentPart(src[i])) rx += src[i++];
      tokens.push({ kind: 'regex', value: rx });
      prevSig = '/';
      prevWord = '';
      continue;
    }

    // Number
    if (ch >= '0' && ch <= '9') {
      let num = '';
      while (i < n && (isIdentPart(src[i]) || src[i] === '.' || ((src[i] === '+' || src[i] === '-') && (num.endsWith('e') || num.endsWith('E'))))) {
        num += src[i++];
      }
      tokens.push({ kind: 'number', value: num });
      prevSig = num[num.length - 1];
      prevWord = '';
      continue;
    }

    // Identifier / keyword
    if (isIdentStart(ch)) {
      let word = '';
      while (i < n && isIdentPart(src[i])) word += src[i++];
      tokens.push({ kind: 'ident', value: word });
      prevSig = word[word.length - 1];
      prevWord = word;
      continue;
    }

    // Multi-char punctuation (`?.`, `...`, `=>`, `===`, `!==`, `<=`, `>=`, `&&`, `||`, `??`)
    if (src.slice(i, i + 3) === '...' || src.slice(i, i + 3) === '===' || src.slice(i, i + 3) === '!==') {
      const p = src.slice(i, i + 3);
      tokens.push({ kind: 'punct', value: p });
      prevSig = p[p.length - 1];
      prevWord = '';
      i += 3;
      continue;
    }
    const two = src.slice(i, i + 2);
    if (['?.', '=>', '<=', '>=', '==', '!=', '&&', '||', '??', '++', '--', '+=', '-=', '*=', '/=', '<<', '>>'].includes(two)) {
      tokens.push({ kind: 'punct', value: two });
      prevSig = two[1];
      prevWord = '';
      i += 2;
      continue;
    }

    tokens.push({ kind: 'punct', value: ch });
    prevSig = ch;
    prevWord = '';
    i++;
  }

  return tokens;
}

/**
 * Pass 1 & 2: Identify identifiers that are 100% pure lexical bindings
 * (never property accesses, object keys, object shorthands/destructuring, class members, globals, or exports)
 * and rename high-byte-saving identifiers to short `$0`, `$1`, ... names.
 */
function buildSafeRenameMap(rootTokens) {
  const forbidden = new Set(RESERVED_AND_GLOBALS);
  const declared = new Set();
  const counts = new Map();

  const scanStream = (tokens) => {
    const sig = [];
    for (const t of tokens) {
      if (t.kind !== 'ws') sig.push(t);
      if (t.kind === 'template') {
        for (const sub of t.exprTokensList) scanStream(sub);
      }
    }

    // Pass A: Collect all explicitly declared lexical bindings (const/let/var lists, array destructuring, catch, params)
    for (let idx = 0; idx < sig.length; idx++) {
      const tok = sig[idx];
      if (tok.kind === 'ident' && (tok.value === 'function' || tok.value === 'class')) {
        if (sig[idx + 1]?.kind === 'ident') declared.add(sig[idx + 1].value);
      } else if (tok.kind === 'ident' && (tok.value === 'const' || tok.value === 'let' || tok.value === 'var')) {
        let p = idx + 1;
        let pDepth = 0, bDepth = 0, cDepth = 0;
        let lhs = true;
        while (p < sig.length) {
          const v = sig[p].value;
          if (pDepth === 0 && bDepth === 0 && cDepth === 0) {
            if (v === ';' || v === 'of' || v === 'in') break;
            if (v === '=') { lhs = false; p++; continue; }
            if (v === ',') { lhs = true; p++; continue; }
          }
          if (v === '(') pDepth++;
          else if (v === ')') { if (pDepth === 0) break; pDepth--; }
          else if (v === '[') bDepth++;
          else if (v === ']') bDepth--;
          else if (v === '{') cDepth++;
          else if (v === '}') cDepth--;
          else if (lhs && pDepth === 0 && cDepth === 0 && sig[p].kind === 'ident') {
            declared.add(v);
          }
          p++;
        }
      } else if (tok.kind === 'ident' && tok.value === 'catch' && sig[idx + 1]?.value === '(' && sig[idx + 2]?.kind === 'ident') {
        declared.add(sig[idx + 2].value);
      } else if (tok.value === '(') {
        const beforeParen = idx > 0 ? sig[idx - 1] : null;
        const twoBefore = idx > 1 ? sig[idx - 2] : null;
        const isFuncParams =
          (beforeParen && beforeParen.value === 'function') ||
          (twoBefore && twoBefore.value === 'function');
        let depth = 1;
        let p = idx + 1;
        const paramIdents = [];
        while (p < sig.length && depth > 0) {
          if (sig[p].value === '(') depth++;
          else if (sig[p].value === ')') depth--;
          else if (depth === 1 && sig[p].kind === 'ident') {
            const prevP = sig[p - 1]?.value;
            if (prevP === '(' || prevP === ',' || prevP === '...') {
              paramIdents.push(sig[p].value);
            }
          }
          p++;
        }
        const afterParen = p < sig.length ? sig[p].value : '';
        if (isFuncParams || afterParen === '=>' || (afterParen === '{' && beforeParen?.kind === 'ident' && !['if', 'for', 'while', 'switch', 'catch'].includes(beforeParen.value))) {
          for (const pid of paramIdents) declared.add(pid);
        }
      }
    }

    // Pass B: Collect all non-variable / property / shorthand / method / class-field names into forbidden
    const delimStack = [];
    for (let idx = 0; idx < sig.length; idx++) {
      const tok = sig[idx];
      if (tok.kind === 'punct') {
        if (tok.value === '{' || tok.value === '(' || tok.value === '[') delimStack.push(tok.value);
        else if (tok.value === '}' || tok.value === ')' || tok.value === ']') delimStack.pop();
        continue;
      }
      if (tok.kind !== 'ident') continue;
      const name = tok.value;
      counts.set(name, (counts.get(name) || 0) + 1);

      const prev = idx > 0 ? sig[idx - 1] : null;
      const next = idx + 1 < sig.length ? sig[idx + 1] : null;
      const prevVal = prev ? prev.value : '';
      const nextVal = next ? next.value : '';
      const enclosing = delimStack.length > 0 ? delimStack[delimStack.length - 1] : '';

      // 1. Property access (`obj.prop` or `obj?.prop`)
      if (prevVal === '.' || prevVal === '?.') {
        forbidden.add(name);
        continue;
      }

      // 2. Object literal key or label (`{ key: val }` or `label:`)
      if (nextVal === ':') {
        forbidden.add(name);
        continue;
      }

      // 3. Object literal shorthand or destructuring (`{ a }`, `{ a, b }`, `const { a = 1 } = x`)
      if (enclosing === '{' && (prevVal === '{' || prevVal === ',') && (nextVal === ',' || nextVal === '}' || (nextVal === '=' && prevVal === ','))) {
        forbidden.add(name);
        continue;
      }

      // 4. Class / object method definition (`foo(...) { ... }`, when not `function foo(...)`)
      if (nextVal === '(' && prevVal !== 'function') {
        let depth = 1;
        let p = idx + 2;
        while (p < sig.length && depth > 0) {
          if (sig[p].value === '(') depth++;
          else if (sig[p].value === ')') depth--;
          p++;
        }
        if (p < sig.length && sig[p].value === '{') {
          forbidden.add(name);
          continue;
        }
      }

      // 5. Unannotated class field (`class C { field = 1; field2; }`)
      if ((prevVal === '{' || prevVal === ';' || prevVal === '}') && (nextVal === '=' || nextVal === ';')) {
        if (!declared.has(name)) {
          forbidden.add(name);
        }
      }
    }
  };

  scanStream(rootTokens);

  const candidates = [];
  for (const name of declared) {
    if (forbidden.has(name)) continue;
    if (name.length < 4 || name.startsWith('$')) continue;
    const freq = counts.get(name) || 1;
    const savings = (name.length - 3) * freq;
    if (savings > 3) {
      candidates.push({ name, savings });
    }
  }
  candidates.sort((a, b) => b.savings - a.savings || a.name.localeCompare(b.name));

  const alphabet = '0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ';
  const makeShort = (idx) => {
    let n = idx;
    let s = '';
    do {
      s = alphabet[n % alphabet.length] + s;
      n = Math.floor(n / alphabet.length) - 1;
    } while (n >= 0);
    return '$' + s;
  };

  const renameMap = new Map();
  candidates.forEach((c, idx) => {
    const short = makeShort(idx);
    if (short.length < c.name.length) {
      renameMap.set(c.name, short);
    }
  });

  return renameMap;
}

function compactTokenStream(tokens) {
  // Strip ws tokens first into an annotated list where each sig token remembers if a newline preceded it
  const sig = [];
  let sawWs = '';
  for (const t of tokens) {
    if (t.kind === 'ws') {
      if (t.value === '\n' || sawWs === '\n') sawWs = '\n';
      else if (!sawWs) sawWs = ' ';
      continue;
    }
    sig.push({ tok: t, ws: sawWs });
    sawWs = '';
  }

  // Track block-level consecutive `const` or `let` declarations to merge `; const b =` -> `, b =`
  // Stack holds current `{` block's active declaration keyword ('const' | 'let' | '') at top level of that block
  const stack = [{ kind: 'block', activeDecl: '', parenDepth: 0 }];
  const out = [];

  for (let i = 0; i < sig.length; i++) {
    const item = sig[i];
    const t = item.tok;
    const prev = out.length > 0 ? out[out.length - 1].tok : null;
    const next = i + 1 < sig.length ? sig[i + 1].tok : null;

    // 1. Drop trailing comma before `)`, `]`, `}`
    if (t.kind === 'punct' && t.value === ',' && next && next.kind === 'punct' && (next.value === ')' || next.value === ']' || next.value === '}')) {
      continue;
    }

    const top = stack[stack.length - 1];

    if (t.kind === 'punct') {
      if (t.value === '{') {
        stack.push({ kind: 'block', activeDecl: '', parenDepth: 0 });
      } else if (t.value === '}') {
        if (stack.length > 1) stack.pop();
      } else if (t.value === '(' || t.value === '[') {
        top.parenDepth++;
      } else if (t.value === ')' || t.value === ']') {
        if (top.parenDepth > 0) top.parenDepth--;
      } else if (t.value === ';' && top.parenDepth === 0) {
        // If next token starts another simple `const <id> =` or `let <id> =` matching activeDecl, merge `; const` -> `,`!
        const n1 = sig[i + 1]?.tok;
        const n2 = sig[i + 2]?.tok;
        const n3 = sig[i + 3]?.tok;
        if (
          top.activeDecl &&
          n1?.kind === 'ident' &&
          n1.value === top.activeDecl &&
          n2?.kind === 'ident' &&
          n3?.kind === 'punct' &&
          n3.value === '='
        ) {
          out.push({ tok: { kind: 'punct', value: ',' }, ws: '' });
          i += 1; // skip the redundant `const` / `let` keyword!
          continue;
        }
        top.activeDecl = '';
      }
    } else if (
      top.parenDepth === 0 &&
      t.kind === 'ident' &&
      (t.value === 'const' || t.value === 'let') &&
      (!prev || (prev.kind === 'punct' && (prev.value === ';' || prev.value === '{' || prev.value === '}')))
    ) {
      // Only mark activeDecl if it's a normal `const x =` (not `for (const x of ...)` which has parenDepth > 0 anyway)
      const n1 = sig[i + 1]?.tok;
      const n2 = sig[i + 2]?.tok;
      if (n1?.kind === 'ident' && n2?.kind === 'punct' && n2.value === '=') {
        top.activeDecl = t.value;
      } else {
        top.activeDecl = '';
      }
    } else if (
      top.parenDepth === 0 &&
      (!prev || (prev.kind === 'punct' && (prev.value === ';' || prev.value === '{' || prev.value === '}')))
    ) {
      top.activeDecl = '';
    }

    out.push(item);
  }

  return out;
}

function serializeTokens(tokens, renameMap) {
  const items = compactTokenStream(tokens);
  let out = '';
  let prevChar = '';

  const needsSpace = (a, b) => {
    if (!a || !b) return false;
    if (isIdentPart(a) && isIdentPart(b)) return true;
    if ((a === '+' && b === '+') || (a === '-' && b === '-')) return true;
    if (a === '!' && isIdentPart(b)) return false;
    return false;
  };

  const canDropNewline = (a, b) => {
    if (!a || !b) return true;
    if (';,{( [=?:+-*/%&|^!~<>'.includes(a)) return true;
    if ('}),];.'.includes(b)) return true;
    return false;
  };

  for (let idx = 0; idx < items.length; idx++) {
    const { tok, ws } = items[idx];
    const prevTok = idx > 0 ? items[idx - 1].tok : null;
    const nextTok = idx + 1 < items.length ? items[idx + 1].tok : null;

    let text;
    if (tok.kind === 'ident') {
      const isProp = prevTok?.value === '.' || prevTok?.value === '?.';
      const isKey = nextTok?.value === ':';
      if (!isProp && !isKey && tok.value === 'true') text = '!0';
      else if (!isProp && !isKey && tok.value === 'false') text = '!1';
      else text = renameMap.get(tok.value) || tok.value;
    } else if (tok.kind === 'number') {
      let v = tok.value;
      if (/^\d+\.\d+$/.test(v)) {
        v = v.replace(/\.0+$/, '').replace(/^0\./, '.');
      }
      text = v;
    } else if (tok.kind === 'template') {
      let built = '`';
      for (let k = 0; k < tok.rawChunks.length; k++) {
        built += tok.rawChunks[k];
        if (k < tok.exprTokensList.length) {
          built += '${' + serializeTokens(tok.exprTokensList[k], renameMap) + '}';
        }
      }
      built += '`';
      text = built;
    } else {
      text = tok.value;
    }

    const firstChar = text[0];
    // Notice `.5` after a number/ident needs no ambiguity check except after an integer digit (rare)
    const dotAfterDigit = firstChar === '.' && prevChar >= '0' && prevChar <= '9';
    if (ws === '\n') {
      if (!canDropNewline(prevChar, firstChar)) out += '\n';
      else if (needsSpace(prevChar, firstChar) || dotAfterDigit) out += ' ';
    } else if (ws === ' ') {
      if (needsSpace(prevChar, firstChar) || dotAfterDigit) out += ' ';
    } else if (dotAfterDigit) {
      out += ' ';
    }

    out += text;
    prevChar = text[text.length - 1];
  }

  return out;
}

function minifyBundleJs(source) {
  const tokens = tokenizeJs(source);
  const renameMap = buildSafeRenameMap(tokens);
  return serializeTokens(tokens, renameMap).trim() + '\n';
}

async function main() {
  const modules = collectModules(ENTRY_FILE);
  const transformed = modules.map(transformModule);

  const combined =
    transformed.join('\n') +
    `\nexport { ${PUBLIC_EXPORTS.join(', ')} };\n`;

  const minified =
    '// Lupi.live WebGL2 Ray-Cast Impostor Stage (self-hosted ESM)\n' +
    minifyBundleJs(combined);

  fs.mkdirSync(OUT_DIR, { recursive: true });
  fs.writeFileSync(OUT_FILE, minified, 'utf8');

  // Verify valid ESM syntax and exported entrypoints via Node dynamic import
  const imported = await import(pathToFileURL(OUT_FILE).href + `?v=${Date.now()}`);
  for (const fnName of PUBLIC_EXPORTS) {
    if (typeof imported[fnName] !== 'function') {
      throw new Error(`Compiled bundle missing exported function ${fnName}`);
    }
  }

  const sizeBytes = Buffer.byteLength(minified, 'utf8');
  const sizeKib = (sizeBytes / 1024).toFixed(2);
  const digest = createHash('sha256').update(minified, 'utf8').digest('hex');

  if (sizeBytes >= 240 * 1024) {
    throw new Error(`Bundle size ${sizeKib} KiB exceeds 240 KiB budget`);
  }

  console.log(
    `Built ${path.relative(process.cwd(), OUT_FILE)} (${sizeKib} KiB, ${modules.length} modules, sha256=${digest.slice(0, 16)}…)`,
  );
}

main().catch((err) => {
  console.error('build_lupi_stage.mjs failed:', err);
  process.exit(1);
});
