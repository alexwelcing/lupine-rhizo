import assert from 'node:assert/strict';
import test from 'node:test';
import { findMinPairDistance, micDelta, parseTriclinicCell } from './chemistry.ts';

function pair(cell, delta, mask) {
  return micDelta(parseTriclinicCell(cell, mask), 0, 0, 0, ...delta);
}

test('the same 16 Å periodic cube keeps its nearest image under integer tilts', () => {
  for (const s of [0, 1, -6, 7, 12]) {
    const cell = [16, 0, 0, 16*s, 16, 0, 0, 16*s, 16];
    const local = pair(cell, [0, 0, 1.25]);
    assert.equal(local.distA, 1.25);
    assert.equal(local.crossed, false);
    const translated = pair(cell, [0, 0, 17.25]);
    assert.equal(translated.distA, 1.25);
    assert.deepEqual(translated.shift, [-(s*s) || 0, s, -1]);
    assert.equal(translated.crossed, true);
  }
});

test('the 4×3×4 Å case preserves its physical image, including partial periodicity', () => {
  const box = [4,0,0, 36,3,0, 0,0,4];
  assert.deepEqual(pair(box, [16, 1.25, 0]).shift, [-4,0,0]);
  assert.equal(pair(box, [16, 1.25, 0]).distA, 1.25);
  assert.deepEqual(pair(box, [16, 1.25, 4], [true,false,true]).shift, [-4,0,-1]);
  assert.deepEqual(pair(box, [36, 3, 4], [false,true,false]).shift, [0,-1,0]);
  assert.equal(pair(box, [36, 3, 4], [false,true,false]).distA, 4);
});

test('FP64 distances retain the side of the 1.45 Å threshold under rotation', () => {
  for (const [c, s] of [[1,0], [0.8,0.6]]) {
    const box = [16*c,16*s,0, -16*s,16*c,0, 0,0,16];
    for (const d of [1.44, 1.44999999, 1.45000001, 1.46]) {
      const measured = pair(box, [c*d, s*d, 0]).distA;
      assert.equal(measured < 1.45, d < 1.45);
      assert.ok(Math.abs(measured - d) < 1e-14);
    }
  }
});

test('keep coincident atoms, break equal distances by indices and wrap half ties symmetrically', () => {
  for (const shear of [0, 7]) {
    const box = [16,0,0, shear*16,16,0, 0,0,16];
    const xyz = new Float32Array([0,0,0, 16,0,0, 0,0,0]);
    const nearest = findMinPairDistance(xyz, 3, box);
    assert.deepEqual([nearest.i, nearest.j, nearest.distA], [0,1,0]);
    assert.deepEqual(pair(box, [8,0,0]).shift, [-1,0,0]);
    assert.deepEqual(pair(box, [-8,0,0]).shift, [1,0,0]);
  }
});

test('reject unsupported periodic layers and unsafe image offsets', () => {
  assert.throws(() => parseTriclinicCell([10,0,0, 1,1e-6,0, 0,0,10]), /periodic layers/);
  assert.throws(() => pair([16,0,0, 16,16,0, 0,0,16], [0,0,1e30]), /image shift/);
});
