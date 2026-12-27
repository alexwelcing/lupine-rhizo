import {
  buildObservedManifoldMatrix, covarianceParticipationRatio,
  type ManifoldRecord, type ManifoldSelection,
} from "./observedManifoldMatrix";

const PERMUTATIONS = 5000;
const SEED = 0x42c11c44;
const ALPHA = 0.05;

export interface NoiseBaseline {
  method: "independent-column-permutation";
  seed: number;
  permutations: number;
  pr_p05: number;
  p_value: number;
  below_noise: boolean;
}

/**
 * Matched-n independence baseline. Holding column 0 fixed and independently
 * shuffling columns 1 and 2 preserves each marginal (including unequal variances).
 * Only the off-diagonal entries of the covariance change. This descriptive
 * screen does not model elastic coupling, prove independence or test universality.
 */
function permutationBaseline(centered: number[][], covariance: number[][], pr: number): NoiseBaseline | null {
  let seed = SEED;
  const shuffle = (column: number[]) => {
    for (let i = column.length - 1; i > 0; i--) {
      // xorshift32, restarted per analysis for reproducibility.
      seed ^= seed << 13;
      seed ^= seed >>> 17;
      seed ^= seed << 5;
      const j = Math.floor((seed >>> 0) / 2 ** 32 * (i + 1));
      [column[i], column[j]] = [column[j], column[i]];
    }
  };
  const [x, y, z] = centered;
  const cov = covariance.map(row => [...row]);
  const values: number[] = [];
  let lowerTail = 0;
  for (let p = 0; p < PERMUTATIONS; p++) {
    shuffle(y);
    shuffle(z);
    let xy = 0, xz = 0, yz = 0;
    for (let i = 0; i < x.length; i++) {
      xy += x[i] * y[i];
      xz += x[i] * z[i];
      yz += y[i] * z[i];
    }
    cov[0][1] = cov[1][0] = xy / (x.length - 1);
    cov[0][2] = cov[2][0] = xz / (x.length - 1);
    cov[1][2] = cov[2][1] = yz / (x.length - 1);
    const value = covarianceParticipationRatio(cov);
    if (value === null) return null;
    values.push(value);
    // Treat round-off ties conservatively.
    if (value <= pr + 1e-12) lowerTail++;
  }
  values.sort((a, b) => a - b);
  const pr_p05 = values[Math.ceil(PERMUTATIONS * ALPHA) - 1];
  const p_value = (lowerTail + 1) / (PERMUTATIONS + 1);
  return {
    method: "independent-column-permutation", seed: SEED, permutations: PERMUTATIONS,
    pr_p05, p_value, below_noise: pr < pr_p05 && p_value <= ALPHA,
  };
}

/** Symmetric Jacobi rotations on a 3×3 covariance. Unlike random power
 * iteration this keeps repeated eigenvalues and resolves rank-deficient inputs. */
function spectrum(covariance: number[][]) {
  const a = covariance.map(row => [...row]);
  // Track the columns of the orthogonal change of basis as separate vectors.
  const axes = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
  const tolerance = Number.EPSILON * (a[0][0] + a[1][1] + a[2][2]);
  for (let sweep = 0; sweep < 12; sweep++) {
    let changed = false;
    for (const [i, j, k] of [[0, 1, 2], [0, 2, 1], [1, 2, 0]]) {
      if (Math.abs(a[i][j]) <= tolerance) continue;
      changed = true;
      const theta = Math.atan2(2 * a[i][j], a[i][i] - a[j][j]) / 2;
      const c = Math.cos(theta), s = Math.sin(theta);
      for (let d = 0; d < axes.length; d++) {
        const u = axes[i][d], v = axes[j][d];
        axes[i][d] = c * u + s * v;
        axes[j][d] = c * v - s * u;
      }
      const x = a[i][i], y = a[j][j], xy = a[i][j];
      a[i][i] = c * c * x + s * s * y + 2 * c * s * xy;
      a[j][j] = s * s * x + c * c * y - 2 * c * s * xy;
      a[i][j] = a[j][i] = 0;
      const ik = a[i][k], jk = a[j][k];
      a[i][k] = a[k][i] = c * ik + s * jk;
      a[j][k] = a[k][j] = c * jk - s * ik;
    }
    if (!changed) break;
  }
  const order = [0, 1, 2].sort((i, j) => a[j][j] - a[i][i]);
  const eigenvalues = order.map(i => a[i][i] <= tolerance ? 0 : a[i][i]);
  // An eigenspace with tied leading modes has no unique principal axis.
  const principalDirection = eigenvalues[0] - eigenvalues[1] > 16 * tolerance ? axes[order[0]] : null;
  return { eigenvalues, principalDirection };
}

export type ElasticAnalysis =
  | { ok: false; error: string; selection?: ManifoldSelection }
  | {
      ok: true;
      selection: ManifoldSelection;
      included_indices: number[];
      means: number[];
      covariance: number[][];
      eigenvalues: number[];
      principalDirection: number[] | null;
      pr: number;
      noiseBaseline: NoiseBaseline;
      hyperRibbon: boolean;
    };

/** One numerical contract for the agent tools, queue RPC and direct /run. */
export function analyzeElasticMatrix(records: readonly ManifoldRecord[]): ElasticAnalysis {
  const observed = buildObservedManifoldMatrix(records);
  if (!observed.ok) return observed;
  const { errors, selection, included_indices } = observed;
  const n = errors.length;
  const means = selection.properties.map((_, j) =>
    errors.reduce((sum, row) => sum + row[j], 0) / n);
  const centered = means.map((mean, j) => errors.map(row => row[j] - mean));
  const covariance = centered.map(x =>
    centered.map(y => x.reduce((sum, xi, i) => sum + xi * y[i], 0) / (n - 1)));
  const pr = covarianceParticipationRatio(covariance);
  if (pr === null) return { ok: false, error: "invalid_observed_covariance", selection };
  const noiseBaseline = permutationBaseline(centered, covariance, pr);
  if (!noiseBaseline) return { ok: false, error: "invalid_noise_baseline", selection };
  return {
    ok: true, selection, included_indices, means, covariance,
    ...spectrum(covariance), pr, noiseBaseline,
    hyperRibbon: pr < 2 && noiseBaseline.below_noise,
  };
}
