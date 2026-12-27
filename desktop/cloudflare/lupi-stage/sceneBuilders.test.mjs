import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { decodeLpt1 } from './lptraj.ts';
import { buildLpt1StageScene } from './sceneBuilders.ts';

const preset = readFileSync(new URL('../../research/trajectories/lammps-fe-dumbbell-zbl-relax.lptraj', import.meta.url));

function scene(traj, selected_atom = null, show_trails = true) {
  return buildLpt1StageScene(traj, '', { step: 10.5, mode: 'active_only', selected_atom, show_trails });
}

test('playback reuses the trajectory ranking without retaining a previous selection', () => {
  const traj = decodeLpt1(preset);
  // Only the ranking needs the final positions this early in playback.
  const last = traj.active.at(-1);
  const positions = last.pos;
  let reads = 0;
  Object.defineProperty(last, 'pos', { get() { reads++; return positions; } });

  const initial = scene(traj);
  assert.ok(!initial.frameExport.defectPocketIndices.includes(5));
  assert.ok(scene(traj, 5).frameExport.defectPocketIndices.includes(5));
  const cleared = scene(traj);
  assert.deepEqual(cleared.frameExport, initial.frameExport);
  assert.deepEqual(cleared.primary.buffers, initial.primary.buffers);
  assert.equal(reads, 1);
});

test('a replacement with the same initial state gets its own ranking even with trails off', () => {
  const original = decodeLpt1(preset);
  const replacement = decodeLpt1(preset);
  // Atom 5 only moves far from its initial site in the replacement's final frame.
  replacement.active.at(-1).pos[3 * 5] = replacement.active[0].pos[3 * 5] + 5;
  assert.ok(!scene(original, null, false).frameExport.defectPocketIndices.includes(5));
  assert.ok(scene(replacement, null, false).frameExport.defectPocketIndices.includes(5));
});
