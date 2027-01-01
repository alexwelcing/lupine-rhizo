"""Small synthetic problems exercise the decision rules without a material identifier."""

from dataclasses import replace

import numpy as np
import pytest
from lupine_distill.response.reuse import Operator, ReuseEngine, Springs
from lupine_distill.response.reuse.cost import History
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
    scan = ReuseEngine(policy="reuse").scan(op, Q, [-0.5, 0.5, 1.5])
    assert scan.report["plan"] == "interior" and scan.report["interior_solves"] == 1
    assert scan.report["full_solves"] == 0
    for row in scan.rows:
        assert [r.below for r in row] == [3, 3, 6]


def test_update_only_what_depends_on_changes():
    engine = ReuseEngine(policy="reuse")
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
    e = ReuseEngine(policy="reuse")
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
    e = ReuseEngine(policy="reuse", spectrum_capacity=1, projection_bytes=0)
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
    engine = ReuseEngine(policy="reuse")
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
    answer = ReuseEngine(policy="reuse").scan(op, Q[1:2], [9e-8]).rows[0][0]
    assert answer.below == 3
    other = replace(
        fixture(), edges=tuple((i, j, x * r, y, z) for i, j, x, y, z in fixture().edges)
    )
    reduced = ReuseEngine(policy="reuse").scan(other, Q[1:2], [2.5 + np.sqrt(0.5) + 3e-9])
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


def check_clock(report):
    total = report["total_s"]
    assert total == pytest.approx(report["setup_s"] + report["query_s"])
    assert total == pytest.approx(sum(report["elapsed_s"].values()))
    assert 0 <= report["snapshot_s"] <= report["setup_s"]


def test_price_prior_work_and_short_circuit_after_fallback():
    h = History()
    # A two-shift attempt followed by a first-shift failure and a full solve.
    ts = (0.7, 0.9)
    h.observe(
        {"direct": 0.25, "fft": 0.125, "blocks": 0.02, "reduction": 0.06, "prepare": 0.3},
        {
            "full_solves": 1,
            "attempts": 3,
            "reduction_rows": 2,
            "fallback_q": 1,
            "interior_solves": 1,
        },
        ts,
    )
    options = {
        "n": 12,
        "b": 3,
        "edges": 6,
        "offsets": 2,
        "misses": 2,
        "thresholds": ts,
        "ready": False,
        "basis_available": False,
        "common_s": 2.0,
        "discovery_s": 0.2,
    }
    cost = h.forecast(**options)
    assert cost["direct_per_q_s"] >= 0.375
    assert cost["attempts_per_q"] == 1.5 and cost["fallback_fraction"] == 0.5
    assert cost["reuse_s"] == pytest.approx(2.5 + 2 * 0.04 + cost["expected_fallback_s"])
    assert cost["direct_s"] - cost["direct_without_discovery_s"] == pytest.approx(0.2)
    assert cost["remaining_break_even_misses"] < cost["break_even_misses"]
    warm = h.forecast(**{**options, "ready": True})
    assert warm["setup_s"] == 0 and warm["reuse_s"] < warm["direct_s"]
    assert not h.forecast(**{**options, "thresholds": ts[::-1]})["learned_fallback"]
    edited = h.for_new_values().forecast(**options)
    assert not edited["learned_fallback"] and edited["learned_setup"]


def test_no_discovery_when_no_avoidable_work(monkeypatch):
    def forbidden(*args, **kwargs):
        raise AssertionError("Unexpected partition or interior solve")

    monkeypatch.setattr("lupine_distill.response.reuse.engine.partition", forbidden)
    monkeypatch.setattr(np.linalg, "eigh", forbidden)
    e = ReuseEngine()
    scan = e.scan(fixture(), [Q[1], [-0.25, 0, 0]], [2.6, 2.6])
    assert scan.report["decision"] == "cold-single"
    assert scan.report["full_solves"] == scan.report["unique_thresholds"] == 1
    assert scan.rows[0] == scan.rows[1]
    hit = e.scan(fixture(), Q[1:2], [2.0])
    assert hit.report["decision"] == "cache-only" and hit.report["spectrum_hits"] == 1
    control = ReuseEngine(policy="direct").scan(fixture(), Q, [2.6])
    assert control.report["full_solves"] == 3
    for item in (scan, hit, control):
        check_clock(item.report)
    with pytest.raises(ValueError):
        ReuseEngine(policy="unknown")
    with pytest.raises(ValueError):
        ReuseEngine(answer_capacity=-1)


def test_auto_can_reprice_without_discarding_a_verified_basis(monkeypatch):
    # Inject reproducible kernel observations. Never assert elapsed-time ratios in CI.
    from itertools import count

    import lupine_distill.response.reuse.engine as module

    monkeypatch.setattr(module, "perf_counter", count(step=1e-6).__next__)

    monkeypatch.setattr(
        module, "History", lambda: History(direct=0.01, blocks=0.0001, shift=0.001, setup=0.011)
    )
    engine = ReuseEngine(spectrum_capacity=0, answer_capacity=0)
    op = fixture()
    wide = engine.scan(op, Q, np.linspace(0.1, 1.5, 24))
    assert wide.report["decision"] == "estimated-direct" and wide.report["interior_solves"] == 0
    narrow = engine.scan(op, Q, [2.6] * 30)
    assert narrow.report["decision"] == "estimated-reuse"
    assert narrow.report["attempts"] == 3 and narrow.report["interior_solves"] == 1
    assert all(a.below == 3 for row in narrow.rows for a in row)
    pole = engine.scan(op, Q, [2.0])
    assert pole.report["decision"] == "known-pole" and pole.report["full_solves"] == 3
    assert pole.report["attempts"] == 0
    warm = engine.scan(op, Q, [2.6])
    assert warm.report["interior_reused"] and warm.report["interior_solves"] == 0
    for item in (wide, narrow, pole, warm):
        check_clock(item.report)


def test_bounded_reduced_answer_cache_has_exact_dependencies():
    engine = ReuseEngine(policy="reuse", answer_capacity=2)
    cold = engine.scan(fixture(), Q, [2.6, 2.6])
    assert cold.report["cached_answers"] == 2 and cold.report["evictions"] == 1
    repeated = engine.scan(fixture(), Q, [2.6])
    assert repeated.report["answer_hits"] == 2 and repeated.report["attempts"] == 1
    assert repeated.report["misses"] == 1
    assert engine.scan(fixture(), Q, [2.7]).report["answer_hits"] == 0
    edit = engine.scan(fixture(a=1.1), Q, [2.7])
    assert edit.report["answer_hits"] == 0 and edit.rows[0][0].below == 6
    again = engine.scan(fixture(a=1.1), [[-0.25, 0, 0]], [2.7])
    assert again.report["decision"] == "cache-only" and again.report["attempts"] == 0


def test_direct_shortcuts_preserve_guard_validation_and_order():
    phi = np.array([1.0, 1e8, 1.0, 1e8])[:, None, None, None, None] * np.eye(3)
    qs = np.indices(phi.shape[:3]).reshape(3, -1).T / phi.shape[:3]
    ts = [5e-9, 1e-5, 5e-9]
    kw = {"units": "u", "guard": 1e-9}
    raw = ReuseEngine().scan_grid(phi, qs, ts, **kw)
    assert raw.report["snapshot_s"] == 0 and raw.report["unique_thresholds"] == 2
    assert [a.below for a in raw.rows[1]] == [None, 3, None]
    assert raw.report["effective_guard"] > kw["guard"]
    check_clock(raw.report)
    general = ReuseEngine(projection_bytes=0).scan_grid(phi, qs[::-1], ts, **kw)
    assert general.report["effective_guard"] == raw.report["effective_guard"]
    assert [[a.below for a in row] for row in general.rows[::-1]] == [
        [a.below for a in row] for row in raw.rows
    ]
    phi[1, 0, 0, 0, 1] = 1.0
    with pytest.raises(ValueError, match="Nonreciprocal"):
        ReuseEngine().scan_grid(phi, qs, ts, **kw)

    model = Springs(
        ("X", "Y"), np.ones(2), np.array([0]), np.array([1]), np.array([[1, 0, 0]]), np.eye(3)[None]
    )
    e = ReuseEngine()
    single = e.scan_springs(model, Q[1:2], [0, 1, 2, 1])
    assert single.report["snapshot_s"] == 0
    assert [a.below for a in single.rows[0]] == [None, 3, None, 3]
    check_clock(single.report)
    model.stiffness[:] *= 0.25
    assert e.scan_springs(model, Q[1:2], [1]).rows[0][0].below == 6
    parallel = Springs(*model[:2], *(np.repeat(a, 2, axis=0) for a in model[2:]))
    combined = e.scan_springs(parallel, Q[1:2], [1])
    assert combined.report["snapshot_s"] > 0 and combined.rows[0][0].below is None


def test_search_quote_depends_on_work_and_cost_already_paid():
    from lupine_distill.response.reuse.cost import search_quote

    shifts = (0.005, 0.02, 0.1, 0.5)

    def quote(q=2, ts=shifts, raw=True):
        return search_quote(106, 950, q, ts, needs_snapshot=raw)

    pair = quote()
    assert pair["action"] == "direct"
    assert pair["search_s"] == pytest.approx(
        pair["best_sample_s"] + pair["conversion_s"] + pair["partition_s"]
    )
    assert pair["search_s"] < pair["direct_s"] <= pair["search_s"] + pair["reserve_s"]
    assert quote(raw=False)["conversion_s"] == 0
    assert (
        quote(raw=False)["action"]
        == quote(3)["action"]
        == quote(ts=shifts[:1])["action"]
        == "search"
    )
    # A different scale can amortize preparation even with two missing orbits.
    assert search_quote(300, 2700, 2, shifts, needs_snapshot=True)["action"] == "search"


def test_grid_witness_is_sufficient_and_absence_is_inconclusive():
    # Two different axial translations are needed to cover both sites.
    grid = (5, 4, 3)
    qs = np.indices(grid).reshape(3, -1).T / grid
    phi = np.zeros((*grid, 6, 6))
    phi[0, 0, 0] = np.diag([1, 2, 3, 4, 5, 6])
    phi[1, 0, 0, :3, :3] = phi[-1, 0, 0, :3, :3] = np.eye(3) * 0.125
    phi[0, 0, 1, 3:, 3:] = phi[0, 0, -1, 3:, 3:] = np.eye(3) * 0.25
    kw = {"units": "u", "guard": 1e-9}

    def run():
        result = ReuseEngine().scan_grid(np.asfortranarray(phi), qs, [1.0, 3.75, 4.1], **kw)
        levels = np.linalg.eigvalsh(np.fft.fftn(phi, axes=(0, 1, 2))).reshape(-1, 6)
        for row, spectrum in zip(result.rows, levels, strict=True):
            for answer, t in zip(row, [1.0, 3.75, 4.1], strict=True):
                gap = min(abs(spectrum - t))
                assert answer.below == (None if gap <= kw["guard"] else int(np.sum(spectrum < t)))
        check_clock(result.report)
        return result.report

    full = run()
    assert full["screen"]["forced_count"] == 2 and 1 < full["screen"]["images_checked"] <= 6
    assert full["partition_searches"] == 0 and full["snapshot_s"] == 0
    # Move one witness off the axes. Searching the complete grid must still find it.
    phi[1, 1, 0, 3:, 3:] = phi[-1, -1, 0, 3:, 3:] = phi[0, 0, 1, 3:, 3:]
    phi[0, 0, 1, 3:, 3:] = phi[0, 0, -1, 3:, 3:] = 0.0
    later = run()
    assert later["screen"]["forced_count"] == 1 and later["screen"]["action"] == "search"
    assert later["screen"]["lookup_forced"] and later["snapshot_s"] > 0
    assert later["decision"] == "structural-direct"
    # Remove the last witness. The heuristic cannot certify the remaining site.
    phi[1, 1, 0, 3:, 3:] = phi[-1, -1, 0, 3:, 3:] = 0.0
    partial = run()
    assert not partial["screen"]["lookup_forced"] and partial["partition_searches"] == 1
    assert partial["forced_sites"] == [0]


def test_screened_spring_orbits_and_guards_without_stale_results():
    m = Springs(
        ("A", "B"), np.ones(2), np.array([0]), np.array([1]), np.array([[1, 0, 0]]), np.eye(3)[None]
    )
    qs = [Q[0], Q[1], [-0.25, 0, 0], Q[0]]
    ts = [1, 0, 2, 1]
    e = ReuseEngine()
    a = e.scan_springs(m, qs, ts)
    assert a.report["screen"]["misses"] == a.report["full_solves"] == 2
    assert a.report["unique_thresholds"] == 3
    assert a.report["partition_searches"] == 0
    assert a.report["elapsed_s"]["screen"] <= a.report["preflight_s"] <= a.report["setup_s"]
    assert a.rows[1] == a.rows[2]
    assert all([v.below for v in row] == [3, None, None, 3] for row in a.rows)
    m.stiffness[:] *= 0.25
    b = e.scan_springs(m, qs, ts)
    assert b.rows[1][0].below == 6 and b.report["answer_hits"] == 0
    assert b.report["screen"]["timing_samples"] == 1
    assert b.report["screen"]["priced_batches"] == 1
    assert a.report["operator"] != b.report["operator"]
    direct = ReuseEngine(policy="direct").scan_springs(m, qs, ts)
    assert direct.report["screen"] is None and direct.report["elapsed_s"]["screen"] == 0
    for scan in (a, b, direct):
        check_clock(scan.report)


def test_timing_can_reopen_search_without_reusing_numerical_data():
    from lupine_distill.response.reuse.cost import DirectTiming, search_quote

    shifts = (0.005, 0.02, 0.1, 0.5)
    timing = DirectTiming()

    def quote(identity, ts=shifts):
        return search_quote(
            106, 950, 2, ts, needs_snapshot=True, timing=timing, fingerprint=identity
        )

    initial = quote("first")
    assert initial["action"] == "direct"
    timing.observe(
        {
            "screen": initial,
            "operator": "first",
            "total_s": 0.033,
            "preflight_s": 0.001,
            "elapsed_s": {"direct": 0.030},
            "full_solves": 2,
        }
    )
    same = quote("first")
    assert same["timing_samples"] == 1
    assert same["direct_s"] == pytest.approx(0.032)
    assert same["priced_batches"] == 2 and same["action"] == "search"
    assert same["search_budget_s"] >= same["search_s"] + same["conversion_s"]
    different = quote("edited")
    assert different["priced_batches"] == 1 and different["action"] == "direct"
    assert quote("first", shifts[:1])["timing_samples"] == 0
    # Even a recurring model should keep the direct path if direct is cheap.
    fast = DirectTiming(tuple(initial["shape"]), 0.004, 0.0015, 3, "first")
    assert (
        search_quote(106, 950, 2, shifts, needs_snapshot=True, timing=fast, fingerprint="first")[
            "action"
        ]
        == "direct"
    )
