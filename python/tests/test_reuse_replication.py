"""Compare reuse decisions with independent assemblies from the pinned VIF/GLN study."""

import importlib.util
import json
import sys
from pathlib import Path

import numpy as np
import pytest
from lupine_distill.response.reuse import Operator, ReuseEngine

pytestmark = pytest.mark.integration
ARCHIVE = Path(__file__).resolve().parents[2] / "replication" / "vif-gln"


@pytest.fixture
def springs(monkeypatch):
    # Archive scripts import each other by bare names. Scope aliases to this fixture
    # and keep the evidence tree read-only, even when pytest was started without -B.
    monkeypatch.setattr(sys, "dont_write_bytecode", True)
    for name in ("model", "reuse", "stress"):
        spec = importlib.util.spec_from_file_location(name, ARCHIVE / "framework" / f"{name}.py")
        module = importlib.util.module_from_spec(spec)
        monkeypatch.setitem(sys.modules, name, module)
        spec.loader.exec_module(module)
    return sys.modules["stress"]


def counts(scan):
    return [[answer.below for answer in row] for row in scan.rows]


def test_irmof_replan_and_rebuild(springs):
    # Exercise structural reuse even on a machine where timings favor direct solves.
    engine = ReuseEngine(policy="reuse")
    base = springs.irmof()
    grid = np.indices((4, 4, 4)).reshape(3, -1).T / 4
    original = engine.scan(Operator.from_springs(base), grid, springs.THRESHOLDS)
    saved = json.loads((ARCHIVE / "framework" / "results.json").read_text())
    assert counts(original) == saved["count_rows"]

    qs = np.array(springs.NUMERATORS) / 17
    short = springs.extend(base, 3.0)
    long = springs.extend(base, 3.1)
    assert (len(short.i), len(long.i)) == (398, 422)
    before = engine.scan(Operator.from_springs(short), qs, springs.THRESHOLDS)
    expected = [springs.full_reference(short, q)[1] for q in qs]
    np.testing.assert_array_equal(counts(before), expected)

    # The 24 additional contacts are all within the cell, yet change winding.
    op = Operator.from_springs(long)
    stress = engine.scan(op, qs, springs.THRESHOLDS)
    assert not stress.report["partition_reused"]
    assert stress.report["plan"] == "schur"
    assert stress.report["interior_solves"] == 1
    assert any(a.method == "schur" for row in stress.rows for a in row)
    assert np.count_nonzero(np.array(counts(stress)) != counts(before)) == 14

    # Replay the review's 32 archive and 448 held-out pairs using F†F.
    new_q = np.random.default_rng(32120261230).integers(1, 997, (32, 3)) / 997
    all_q = np.vstack((qs, new_q))
    thresholds = (*springs.THRESHOLDS, 0.0049, 0.0051, 0.0196, 0.0204, 0.075, 0.15, 0.30, 0.75)
    levels = np.stack([springs.full_reference(long, q)[0] for q in all_q])
    assert np.min(abs(levels[:, :, None] - thresholds)) > 1e-9
    reference = np.sum(levels[:, :, None] < thresholds, axis=1)
    np.testing.assert_array_equal(counts(stress), reference[:8, :4])
    repeat = engine.scan(op, all_q, thresholds)
    assert repeat.report["operator_reused"] and repeat.report["interior_solves"] == 0
    np.testing.assert_array_equal(counts(repeat), reference)
    # One rejected threshold can answer the rest of a row with one full solve.
    assert repeat.report["full_solves"] == repeat.report["fallback_q"]
    for row in repeat.rows:
        assert sum(a.rejected_margin is not None for a in row) <= 1

    # Only numerical coefficients changed. The old snapshot must stay coherent.
    long.stiffness[:] *= 1.02
    assert engine.scan(op, qs[:1], [0.020]).rows[0][0].below == 53
    changed = engine.scan(Operator.from_springs(long), qs, springs.THRESHOLDS)
    assert changed.report["partition_reused"] and not changed.report["operator_reused"]
    assert not changed.report["interior_reused"] and changed.report["interior_solves"] == 1
    assert changed.rows[0][1].below == 52
    np.testing.assert_array_equal(counts(changed), [springs.full_reference(long, q)[1] for q in qs])


def test_alloy_grids_use_direct_spectra():
    records = ARCHIVE / "periodic"
    structures = json.loads((records / "structures.json").read_text())["structures"]
    engine = ReuseEngine()
    tau, eps = -0.0025, 1e-5
    raw_engine = ReuseEngine()
    matrices = topology_hits = 0
    for case, geometry in structures.items():
        for path in sorted((records / "records").glob(f"{case}_*_*.npz")):
            with np.load(path, allow_pickle=False) as data:
                phi = data["phi"]
            grid = np.array(list(np.ndindex(phi.shape[:3]))) / phi.shape[:3]
            fft = np.fft.fftn(phi, axes=(0, 1, 2))
            adjoint = fft.conj().swapaxes(-2, -1)
            assert np.max(np.linalg.norm((fft - adjoint) / 2, ord=2, axis=(-2, -1))) <= eps
            hermitian = (fft + adjoint) / 2
            # Scalar site phases cannot change a diagonal site block. Compare Γ to X.
            change = hermitian[0, 0, 0] - hermitian[phi.shape[0] // 2, 0, 0]
            for i in range(0, len(change), 3):
                assert np.linalg.norm(change[i : i + 3, i : i + 3], ord=2) > 2 * eps
            levels = np.linalg.eigvalsh(hermitian).reshape(len(grid), -1)
            assert np.min(abs(levels - tau)) > eps
            op = Operator.from_grid(phi, units="THz²", guard=eps)
            trial = engine.scan(op, grid, [tau])
            assert trial.report["plan"] == "direct"
            assert sorted(trial.report["forced_sites"]) == list(range(len(geometry["symbols"])))
            # The two displacement sizes share support but have distinct responses.
            assert trial.report["partition_reused"] == path.stem.endswith("_1")
            topology_hits += int(trial.report["partition_reused"])
            assert not trial.report["operator_reused"]
            assert trial.report["interior_solves"] == 0
            # Real response coefficients give one spectrum per {q,-q} pair.
            fixed = np.sum(np.all(np.mod(2 * grid, 1) == 0, axis=1))
            assert trial.report["full_solves"] == (len(grid) + fixed) // 2
            np.testing.assert_array_equal(
                counts(trial), np.sum(levels < tau, axis=1, keepdims=True)
            )
            raw = raw_engine.scan_grid(phi, grid, [tau], units=op.units, guard=eps)
            assert raw.report["decision"] == "structural-direct"
            assert raw.report["snapshot_s"] == 0.0
            assert raw.report["partition_searches"] == trial.report["partition_searches"] == 0
            assert raw.report["screen"]["action"] == "direct"
            assert 1 <= raw.report["screen"]["images_checked"] <= 6
            assert raw.report["screen"]["forced_count"] == len(geometry["symbols"])
            assert raw.report["elapsed_s"]["screen"] <= raw.report["preflight_s"]
            assert raw.report["preflight_s"] <= raw.report["setup_s"]
            assert raw.report["full_solves"] == trial.report["full_solves"]
            np.testing.assert_array_equal(counts(raw), counts(trial))
            matrices += len(grid)

            # A direct spectrum can still serve a different threshold at this q.
            again = engine.scan(op, grid[-1:], [levels[-1, 0], tau])
            assert again.report["spectrum_hits"] == 1 and again.report["full_solves"] == 0
            assert again.rows[0][0].below is None
            assert again.rows[0][1].below == trial.rows[-1][0].below
    assert (len(structures), topology_hits, matrices) == (4, 6, 20480)


def test_irmof_auto_prices_each_batch_and_learns_from_rejections(springs):
    model = springs.extend(springs.irmof(), 3.1)
    qs = np.array(springs.NUMERATORS) / 17
    engine = ReuseEngine()
    ts = springs.THRESHOLDS
    first = engine.scan_springs(model, qs, ts)
    assert first.report["decision"] == "estimated-reuse"
    assert first.report["cost"]["common_s"] >= first.report["snapshot_s"] > 0
    assert first.report["interior_solves"] == 1
    assert first.report["attempts"] == 32 and not first.report["full_solves"]
    repeated = engine.scan_springs(model, qs, ts)
    assert repeated.report["answer_hits"] == 8 and repeated.report["misses"] == 0
    assert repeated.report["attempts"] == repeated.report["full_solves"] == 0
    np.testing.assert_array_equal(counts(first), counts(repeated))
    np.testing.assert_array_equal(counts(first), [springs.full_reference(model, q)[1] for q in qs])
    dense = np.linspace(0.001, 0.55, 48)
    wide = ReuseEngine().scan_springs(model, qs, dense)
    assert wide.report["decision"] == "estimated-direct"
    assert wide.report["interior_solves"] == wide.report["attempts"] == 0
    assert wide.report["full_solves"] == 8

    # Diagnostic chosen after observing the dense panel. A safety rejection
    # costs both the attempt and a direct solve. Use new q for the second batch.
    t = dense[5]
    engine = ReuseEngine()
    op = Operator.from_springs(model)
    rejected = engine.scan(op, qs, [t])
    assert rejected.report["fallback_q"] == rejected.report["full_solves"] == 8
    assert rejected.report["attempts"] == 8
    unseen = np.random.default_rng(32120261230).integers(1, 997, (8, 3)) / 997
    second = engine.scan(op, unseen, [t])
    assert second.report["decision"] == "estimated-direct"
    assert second.report["cost"]["learned_fallback"]
    assert second.report["cost"]["fallback_fraction"] == 1
    assert second.report["attempts"] == second.report["spectrum_hits"] == 0
    assert second.report["full_solves"] == 8
    for scan, batch in ((rejected, qs), (second, unseen)):
        expected = [[int(np.sum(springs.full_reference(model, q)[0] < t))] for q in batch]
        np.testing.assert_array_equal(counts(scan), expected)


def test_irmof_cold_screen_skips_discovery_but_allows_larger_batches(springs, monkeypatch):
    model = springs.extend(springs.irmof(), 3.1)
    qs = np.array(springs.NUMERATORS) / 17
    ts = springs.THRESHOLDS
    ref = [springs.full_reference(model, q)[1] for q in qs[:3]]

    def forbidden(*args, **kwargs):
        raise AssertionError("Cold pair paid for discovery")

    engine = ReuseEngine()
    with monkeypatch.context() as mp:
        mp.setattr(Operator, "from_springs", forbidden)
        mp.setattr("lupine_distill.response.reuse.engine.partition", forbidden)
        mp.setattr(np.linalg, "eigh", forbidden)
        pair = engine.scan_springs(model, qs[:2], ts)
    np.testing.assert_array_equal(counts(pair), ref[:2])
    r = pair.report
    assert r["screen"]["action"] == "direct" and r["decision"] == "screened-direct"
    assert (
        r["full_solves"] == 2
        and r["attempts"] == r["partition_searches"] == r["interior_solves"] == 0
    )
    assert r["snapshot_s"] == 0 and r["cache_bytes"] == 0
    assert r["elapsed_s"]["screen"] <= r["preflight_s"] <= r["setup_s"]
    more = engine.scan_springs(model, qs[:3], ts)
    np.testing.assert_array_equal(counts(more), ref)
    assert more.report["screen"]["action"] == "search" and more.report["partition_searches"] == 1
    assert more.report["interior_solves"] == 1
    warm = engine.scan_springs(model, qs[:2], ts)
    assert warm.report["decision"] == "cache-only" and warm.report["answer_hits"] == 2
    assert warm.report["screen"] is None and warm.report["partition_searches"] == 0
