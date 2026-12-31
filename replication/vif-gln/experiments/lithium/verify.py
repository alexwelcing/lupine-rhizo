"""Replay sealed predictions offline and report both integrity and scientific decisions."""

import csv
import json
from io import StringIO
from math import isclose

import numpy as np
from scipy.stats import spearmanr

from controls import challenges, independent_augmented, invariants
from diagnostics import profile, swaps
from extract import ROOT, require
from predict import RANKS, digest, immutable, ledger, load, schedule, score, targets

K = 15
D = ROOT / "data"


def count_split(inventory, data):
    parents = inventory["parents"]
    reserved = {m for ids in inventory["excluded"].values() for m in ids}
    blocked = {parents[m]["system"] for m in reserved}
    by_split = {}
    systems = {}
    for s in ("train", "val", "test"):
        all_p = {m for m, r in parents.items() if r["split"] == s}
        available = all_p - reserved
        selected = {r["parent"] for r in data.values() if r["split"] == s}
        require(available == selected, "Incomplete or leaking selection")
        systems[s] = {parents[m]["system"] for m in selected}
        by_split[s] = dict(
            source_parents=len(all_p),
            source_edges=sum(len(parents[m]["edges"]) for m in all_p),
            kept_edges=sum(len(parents[m]["edges"]) for m in available),
            selected_parents=len(selected),
            systems=len(systems[s]),
            common_reserved_systems=len(systems[s] & blocked),
        )
    return dict(
        splits=by_split,
        excluded_parents=len(reserved),
        excluded_systems=len(blocked),
        system_overlap_train_test=len(systems["train"] & systems["test"]),
        system_overlap_val_test=len(systems["val"] & systems["test"]),
    ), blocked


def ordinal(scores):
    # Input is ordered by edge ID. A stable sort resolves all ties.
    return np.argsort(np.argsort(scores, kind="stable")) + 1


def coverage(pred, truth, q):
    lo, hi = np.maximum(0, pred - q), pred + q
    other = ~np.eye(len(lo), dtype=bool)
    best = 1 + np.sum((hi[None, :] < lo[:, None]) & other, axis=1)
    worst = 1 + np.sum((lo[None, :] <= hi[:, None]) & other, axis=1)
    return dict(
        half_width_ev=q,
        mean_width_ev=float((hi - lo).mean()),
        covered=int(((lo <= truth) & (truth <= hi)).sum()),
        in_if_all_cover=int((worst <= K).sum()),
        out_if_all_cover=int((best > K).sum()),
        ambiguous=int(((best <= K) & (worst > K)).sum()),
    )


def paired(truth, ranks):
    samples = np.random.default_rng(1729).integers(0, len(truth), size=(10000, len(truth)))
    estimates = {}
    for key in ("augmented", "base", "bvse"):
        first = np.argsort(ranks[key][samples], axis=1)[:, :K]
        estimates[key] = truth[np.take_along_axis(samples, first, axis=1)].mean(axis=1)
    diffs = {}
    for key in ("base", "bvse"):
        delta = estimates["augmented"] - estimates[key]
        observed = truth[ranks["augmented"] <= K].mean() - truth[ranks[key] <= K].mean()
        diffs[key] = dict(
            observed_ev=float(observed), ci_ev=np.quantile(delta, [0.025, 0.975]).tolist()
        )
    return diffs


def evaluate(edges, data, pred, q, truth, system):
    require(sorted(edges) == edges, "Tie order")
    estimates = {key: np.array([pred[e][key] for e in edges]) for key in pred[edges[0]]}

    def direct(e):
        r = data[e]
        if "failed" in r:
            return (np.inf,) * 3
        return r["fourier"][0], -r["geometry"][2], -r["geometry"][3]

    controls = dict(zip(RANKS, np.array([direct(e) for e in edges]).T, strict=True))
    scores = dict(oracle=truth, **estimates, **controls)
    ranks = {key: ordinal(v) for key, v in scores.items()}
    oracle = ranks["oracle"] <= K
    optimum = truth[oracle].mean()
    useful = truth <= 0.4
    summary = {}
    for key, v in scores.items():
        chosen = ranks[key] <= K
        mean = truth[chosen].mean()
        row = dict(
            mean_ev=float(mean),
            regret_ev=float(mean - optimum),
            hits=int(sum(chosen & oracle)),
            below_or_at_04_ev=int(sum(chosen & useful)),
            rho=float(spearmanr(v, truth).statistic) if np.ptp(v) > 0 else None,
        )
        if key in estimates:
            row["mae_ev"] = float(np.mean(np.abs(v - truth)))
            if q:
                row["intervals"] = coverage(v, truth, q[key])
        summary[key] = row
    paired_ev = paired(truth, ranks)
    text = StringIO()
    out = csv.writer(text, lineterminator="\n")
    out.writerow(
        [
            "edge",
            "system",
            "range_ev",
            *[k + "_ev" for k in estimates],
            *RANKS,
            *[k + "_rank" for k in ranks],
        ]
    )
    for i, e in enumerate(edges):
        out.writerow(
            [
                e,
                system[e],
                f"{truth[i]:.8f}",
                *[f"{a[i]:.9f}" for a in estimates.values()],
                *[f"{abs(a[i]):.10f}" for a in controls.values()],
                *[a[i] for a in ranks.values()],
            ]
        )
    return dict(
        n_test=len(edges),
        budget=K,
        below_or_at_04_ev=int(useful.sum()),
        random_expected=dict(
            mean_ev=float(truth.mean()),
            hits=K * K / len(edges),
            below_or_at_04_ev=float(K * useful.mean()),
        ),
        augmented_minus=paired_ev,
        models=summary,
        diagnostics=swaps(edges, ranks["augmented"], ranks["base"], ranks["real"], pred, truth, K),
    ), text.getvalue()


def sensitivity(split, blocked, system, dev, data):
    test = [e for e in split["test"] if system[e] not in blocked]
    held = {system[e] for e in test}
    train = [e for e in split["train"] if system[e] not in held | blocked]
    require((len(train), len(test), len(held)) == (344, 53, 39), "Stress split")
    pred = score(data, train, targets(dev, train)[0], test)
    return train, test, pred


def check(left, right):
    if isinstance(left, dict):
        require(left.keys() == right.keys(), "Ledger fields")
        for k in left:
            check(left[k], right[k])
    elif isinstance(left, list):
        for x, y in zip(left, right, strict=True):
            check(x, y)
    elif isinstance(left, float):
        require(isclose(left, right, rel_tol=0, abs_tol=1e-8), "Numeric drift")
    else:
        require(left == right, "Ledger change")


def analysis():
    for name, item in (
        ("PROTOCOL", "PROTOCOL.md"),
        ("TEST", "data/test.json"),
        ("SENSITIVITY", "SENSITIVITY.md"),
    ):
        require(
            digest(ROOT / item) == (ROOT / (name + ".sha256")).read_text().split()[0],
            "Digest " + name,
        )
    immutable(D)
    inventory, data, dev, frozen = [
        load(D / (key + ".json")) for key in ("inventory", "inputs", "development", "predictions")
    ]
    check(frozen, ledger(inventory, data, dev))
    split = schedule(inventory, data)
    invariants()
    challenges(inventory, data, dev, split)
    sample, blocked = count_split(inventory, data)
    system = {e: inventory["parents"][r["parent"]]["system"] for e, r in data.items()}
    train, test, pred = sensitivity(split, blocked, system, dev, data)
    independent_augmented(train, test, data, dev, pred)
    independent_augmented(split["train"], split["test"], data, dev, frozen["test_predictions"])
    records = load(D / "test.json")
    require(set(records) == set(split["test"]) and not set(dev) & set(records), "Test leakage")
    truth, errors = targets(records, split["test"])
    main, table = evaluate(
        split["test"], data, frozen["test_predictions"], frozen["q"], truth, system
    )
    stress, table2 = evaluate(test, data, pred, None, targets(records, test)[0], system)
    stress["n_train"] = len(train)
    stress["test_systems"] = len(set(system[e] for e in test))
    discrepancies = {**errors, **frozen["development_errors"]}
    advance = not discrepancies and all(
        d["observed_ev"] < 0 and d["ci_ev"][1] < 0 for d in main["augmented_minus"].values()
    )
    max_difference = max(r["peak_error"] for r in data.values() if "failed" not in r)
    report = dict(
        passed=True,
        advance=advance,
        cohort=sample,
        primary=main,
        system_stress=stress,
        discrepancies=discrepancies,
        feature_failures=frozen["failures"],
        max_density_difference_per_A3=max_difference,
        negative_li_peaks=sum(int(r["fourier"][0] < 0) for r in data.values() if "failed" not in r),
        post_hoc=profile(records, frozen["test_predictions"], K),
    )

    def peak_ranking(key):
        return sorted(records, key=lambda e: (data[e][key][0], e))

    fit = sorted(records, key=lambda e: (frozen["test_predictions"][e]["augmented"], e))
    real = sorted(records, key=lambda e: (frozen["test_predictions"][e]["real"], e))
    require(fit == real, "Unexpected augmented rank change")
    trunc, exact = peak_ranking("fourier"), peak_ranking("direct")
    report["post_hoc"]["density_only"] = {
        "positions_changed": sum(i != j for i, j in zip(trunc, exact, strict=True)),
        "choices_changed": len(set(trunc[:K]) - set(exact[:K])),
        "direct_mean_ev": float(targets(records, exact[:K])[0].mean()),
        "augmented_positions_changed": sum(i != j for i, j in zip(fit, real, strict=True)),
    }
    return report, {"primary.csv": table, "system_stress.csv": table2}


if __name__ == "__main__":
    report, tables = analysis()
    for file, content in tables.items():
        require((ROOT / file).read_text() == content, "Mismatch in " + file)
    check(load(ROOT / "report.json"), report)
    print(json.dumps(report, sort_keys=True, allow_nan=False))
