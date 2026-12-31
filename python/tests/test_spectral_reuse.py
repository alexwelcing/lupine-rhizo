"""Small synthetic problems exercise the decision rules without a material identifier."""

from dataclasses import replace

import numpy as np
import pytest
from lupine_distill.response.reuse import Operator, ReuseEngine
from lupine_distill.response.reuse.partition import partition

pytestmark = pytest.mark.unit
Q = [[0.0, 0, 0], [0.25, 0, 0], [0.5, 0, 0]]


def fixture(a=3.0, b=0.5, c=2.0):
    # A translated self interaction forces site 0. One interior coordinate
    # triplet at site 1. Each eigenvalue of the scalar 2x2 problem is tripled.
    edges = [
        (0, 0, 0, 0, 0),
        (0, 0, 1, 0, 0),
        (0, 0, -1, 0, 0),
        (0, 1, 0, 0, 0),
        (1, 0, 0, 0, 0),
        (1, 1, 0, 0, 0),
    ]
    blocks = np.array([a, 0.25, 0.25, b, b, c])[:, None, None] * np.eye(3)
    return Operator.from_blocks(2, edges, blocks, units="u", guard=1e-9)


def test_exact_gauge_parallel_images_and_even_winding():
    # A winding of two is invisible to a parity-only test.
    good = ((0, 1, 3, 0, 0), (1, 2, -1, 0, 0), (0, 2, 2, 0, 0))
    assert not partition(4, good).interface
    for extra in [(0, 2, 4, 0, 0), (2, 0, 0, 0, 0)]:
        edges = (*good, extra)
        p = partition(4, edges)
        assert p.interface and p == partition(4, tuple(reversed(edges)))
        for i, j, *r in edges:
            if i not in p.interface and j not in p.interface:
                np.testing.assert_array_equal(np.subtract(p.gauge[j], p.gauge[i]), r)


def test_fixed_operator_source_mutation_and_relabel():
    blocks = np.array([np.eye(3), np.eye(3)])
    op = Operator.from_blocks(
        2, [(0, 1, 7, 2, 0), (1, 0, -7, -2, 0)], blocks, units="u", guard=1e-9
    )
    blocks[:] = 0
    with pytest.raises(ValueError):
        op.blocks.setflags(write=True)
    scan = ReuseEngine().scan(op, Q, [-0.5, 0.5, 1.5])
    assert scan.report["plan"] == "interior" and scan.report["interior_solves"] == 1
    assert scan.report["full_solves"] == 0
    for row in scan.rows:
        assert [r.below for r in row] == [3, 3, 6]


def test_update_only_what_depends_on_changes():
    engine = ReuseEngine()
    old = engine.scan(fixture(), Q, [2.6])
    assert old.report["plan"] == "schur"
    assert old.rows[0][0].below == 3
    # A changes. C's basis stays valid, but a previous full spectrum must expire.
    engine.scan(fixture(), Q, [2.0])
    change = engine.scan(fixture(a=1.1), Q, [2.6])
    assert change.rows[0][0].below == 6
    assert change.report["interior_reused"] and change.report["interior_solves"] == 0
    assert change.report["spectrum_hits"] == 0 and not change.report["operator_reused"]
    # B changes. Reproject B even though the choice of basis has not changed.
    cross = engine.scan(fixture(a=1.1, b=2.0), Q, [2.6])
    assert cross.rows[0][0].below == 3 and cross.report["interior_reused"]
    center = engine.scan(fixture(c=4.0), Q, [2.6])
    assert center.report["partition_reused"] and center.report["interior_solves"] == 1
    assert center.rows[0][0].below == 0
    for field in ({"units": "different"}, {"guard": 1e-6}):
        changed = engine.scan(replace(fixture(c=4.0), **field), Q, [2.6])
        assert not changed.report["operator_reused"] and not changed.report["interior_reused"]


def test_pole_unresolved_and_full_spectrum_shared_once():
    e = ReuseEngine()
    # At Gamma the two scalar levels are (5.5 ± sqrt(3.25))/2.
    level = (5.5 - np.sqrt(3.25)) / 2
    result = e.scan(fixture(), Q[:1], [2.0, level, level + 1e-10, level + 1e-6])
    assert result.report["fallback_q"] == result.report["full_solves"] == 1
    a, b, c, d = result.rows[0]
    assert a.reason == "interior-pole" and a.rejected_margin == 0 and a.below == 3
    assert b.below is c.below is None and b.method == "unresolved"
    assert d.below == 3 and d.reason == "shared-spectrum"
    again = e.scan(fixture(), Q[:1], [level])
    assert again.report["spectrum_hits"] == 1 and again.rows[0][0].below is None


def test_budget_reversal_duplicates_and_bounded_eviction():
    e = ReuseEngine(spectrum_capacity=1, projection_bytes=0)
    r = e.scan(fixture(), [Q[1], Q[0], Q[1], [-0.25, 0, 0]], [1.9, 1.9])
    assert r.report["reason"] == "projection-budget"
    assert r.report["full_solves"] == 2 and r.report["conjugate_or_repeat_hits"] == 2
    assert r.rows[0] == r.rows[2] == r.rows[3]
    # Pin last batch's hit even though the first miss would otherwise evict it.
    again = e.scan(fixture(), Q[:2], [1.9])
    assert again.report["spectrum_hits"] == 1 and again.report["full_solves"] == 1
    assert e.scan(fixture(), Q[:1], [1.9]).report["full_solves"] == 1


def test_dense_response_and_sparse_assembly_agree():
    phi = np.zeros((8, 1, 1, 3, 3))
    phi[0, 0, 0] = np.eye(3)
    phi[1, 0, 0] = phi[-1, 0, 0] = np.eye(3) * 0.125
    for k in (2, 3):
        phi[k, 0, 0] = phi[-k, 0, 0] = np.eye(3) * 0.0625
    op = Operator.from_grid(phi, units="u", guard=1e-8)
    points = [[k / 8, 0, 0] for k in range(8)]
    dense = ReuseEngine().scan(op, points, [0.9, 1.0])
    sparse = ReuseEngine(projection_bytes=0).scan(op, points, [0.9, 1.0])
    assert dense.report["used_grid_fft"] and not sparse.report["used_grid_fft"]
    for i, (d, s) in enumerate(zip(dense.rows, sparse.rows, strict=True)):
        theta = 2 * np.pi * i / 8
        level = 1 + 0.25 * np.cos(theta) + 0.125 * (np.cos(2 * theta) + np.cos(3 * theta))
        for a, b, t in zip(d, s, [0.9, 1.0], strict=True):
            assert a.below == b.below == (None if abs(t - level) <= 1e-8 else 3 * int(level < t))
    with pytest.raises(ValueError, match="Off-grid"):
        ReuseEngine().scan(op, [[np.nextafter(0.25, 0.5), 0, 0]], [1.0])


def test_reject_bad_inputs_before_reuse():
    e = ReuseEngine()
    with pytest.raises(ValueError):
        e.scan(fixture(), Q, [np.nan])
    with pytest.raises(ValueError):
        e.scan(fixture(), [[0, np.inf, 0]], [1.0])
    with pytest.raises(ValueError):
        Operator.from_grid(np.ones((2, 1, 1, 3, 3), complex), units="u", guard=1e-8)
    broken = np.eye(3)
    broken[1, 2] = 1
    op = Operator.from_grid(broken[None, None, None], units="u", guard=1e-9)
    with pytest.raises(ValueError, match="Nonreciprocal"):
        e.scan(op, Q[:1], [1.0])


def test_signed_blocks_multiple_images_and_site_permutation():
    # General real force blocks can be signed, mixed-axis and multiple-image.
    # Construct the reference directly in the unshifted site order.
    rng = np.random.default_rng(814)
    forward = [(0, 1, 1, 0, 0), (1, 2, 0, 1, 0), (2, 3, -1, 0, 1), (0, 3, 0, 1, 0), (0, 3, 0, 1, 1)]
    reverse = [(j, i, -x, -y, -z) for i, j, x, y, z in forward]
    edges = np.array(forward + reverse)
    values = rng.normal(size=(len(forward), 3, 3))
    blocks = np.concatenate([values, values.transpose(0, 2, 1)])
    qs = rng.uniform(-0.5, 0.5, (15, 3))
    ts = [-2.1, -0.1, 0.35, 1.4]
    reference = []
    for q in qs:
        d = np.zeros((12, 12), complex)
        for (i, j, *r), block in zip(edges, blocks, strict=True):
            d[3 * i : 3 * i + 3, 3 * j : 3 * j + 3] += np.exp(2j * np.pi * np.dot(q, r)) * block
        levels = np.linalg.eigvalsh(d)
        assert np.min(abs(levels[:, None] - ts)) > 1e-9
        reference.append(np.sum(levels[:, None] < ts, axis=0))
    engine = ReuseEngine()
    for permutation in (np.arange(4), np.array([2, 3, 0, 1])):
        translated = edges.copy()
        translated[:, :2] = permutation[edges[:, :2]]
        offset = rng.integers(-3, 4, (4, 3))
        translated[:, 2:] += offset[edges[:, 0]] - offset[edges[:, 1]]
        op = Operator.from_blocks(4, translated, blocks, units="u", guard=1e-9)
        result = engine.scan(op, qs, ts)
        assert result.report["plan"] == "schur"
        assert not result.report["partition_reused"]
        np.testing.assert_array_equal([[a.below for a in row] for row in result.rows], reference)


def test_large_lattice_shift_reduces_turns_before_exp():
    r = 1_000_000_001
    op = Operator.from_blocks(
        1, [(0, 0, r, 0, 0), (0, 0, -r, 0, 0)], [np.eye(3), np.eye(3)], units="u", guard=1e-9
    )
    # q.R is exactly a quarter turn modulo one.
    answer = ReuseEngine().scan(op, Q[1:2], [9e-8]).rows[0][0]
    assert answer.below == 3
    other = replace(
        fixture(), edges=tuple((i, j, x * r, y, z) for i, j, x, y, z in fixture().edges)
    )
    reduced = ReuseEngine().scan(other, Q[1:2], [2.5 + np.sqrt(0.5) + 3e-9])
    assert reduced.rows[0][0].below == 6


def test_repeated_terms_preserve_small_remainder_and_resolution():
    for coefficients in ([1e16, 1.0, -1e16], [1e16, -1e16, 1.0]):
        op = Operator.from_blocks(
            1, [(0, 0, 0, 0, 0)] * 3, [k * np.eye(3) for k in coefficients], units="u", guard=1e-9
        )
        assert ReuseEngine().scan(op, Q[:1], [0.5]).rows[0][0].below == 0
    large = Operator.from_blocks(
        1, [(0, 0, 0, 0, 0)], [np.diag([1.0, 2.0, 1e16])], units="u", guard=1e-9
    )
    result = ReuseEngine().scan(large, Q[:1], [1.1])
    assert result.report["effective_guard"] > result.report["guard"]
    assert result.rows[0][0].below is None


def test_mesh_cancellation_is_independent_of_batch_and_cache_history():
    phi = np.array([1.0, 1e8, 1.0, 1e8])[:, None, None, None, None] * np.eye(3)
    op = Operator.from_grid(phi, units="u", guard=1e-9)
    thresholds = [0.0, 5e-9, 1e-5]
    engine = ReuseEngine()
    sparse = engine.scan(op, Q[1:2], thresholds)
    warmed = engine.scan(op, Q, thresholds)
    fresh = ReuseEngine().scan(op, Q, thresholds)
    assert not sparse.report["used_grid_fft"] and fresh.report["used_grid_fft"]
    assert warmed.report["spectrum_hits"] == 1
    for row in [sparse.rows[0], warmed.rows[1], fresh.rows[1]]:
        # Exact zero modes. The middle comparison lies below float64 resolution
        # at this input scale, so both assembly paths must abstain.
        assert [r.below for r in row] == [None, None, 3]
