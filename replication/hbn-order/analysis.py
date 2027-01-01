"""Summarize the fixed design. Sampling units are seed blocks, never MD time steps."""

import csv
import json
import math
from collections import defaultdict

import numpy as np
from plan import BATH, DISCARD, INITIAL, INPUTS, PARENTS, A, cases, sha
from scipy.stats import chi2, nct, t


def paired(x, parents, level=0.95):
    vals = np.asarray(x, dtype=float)
    if len(vals) != len(parents) or not np.isfinite(vals).all():
        raise ValueError("contrast")
    groups = [vals[np.array(parents) == code] for code in PARENTS]
    if len(set(map(len, groups))) != 1 or len(groups[0]) < 2:
        raise ValueError("unbalanced parents")
    df = len(vals) - len(PARENTS)
    sd = float(np.sqrt(sum(((g - g.mean()) ** 2).sum() for g in groups) / df))
    half = t.ppf((1 + level) / 2, df) * sd / math.sqrt(len(vals))
    log = vals.mean() + np.array([0, -half, half])
    return {
        "n": len(vals),
        "df": df,
        "confidence": level,
        "within_parent_sd_log_points": sd,
        "gain_pct": (100 * np.expm1(log / 100)).tolist(),
        "positive": int((vals > 0).sum()),
        "by_parent_pct": {
            str(p): float(100 * np.expm1(g.mean() / 100))
            for p, g in zip(PARENTS, groups, strict=True)
        },
    }


def planning():
    with (INPUTS / "runs.csv").open() as f:
        k = {
            (int(row["run"]), row["arm"]): float(row["k"])
            for row in csv.DictReader(f)
            if row["panel"] == "long"
        }
    parents = [PARENTS[r % 4] for r in range(12)]
    out = {}
    for arm in ("random", "mosaic"):
        logs = [100 * math.log(k[r, str(p)] / k[r, arm]) for r, p in enumerate(parents)]
        sd = paired(logs, parents)["within_parent_sd_log_points"]
        out[arm] = {
            "archived_sd_log_points": sd,
            "one_sided_95_upper_sd": sd * math.sqrt(8 / chi2.ppf(0.05, 8)),
        }
    n = 32
    df = n - 4
    crit = t.ppf(0.9875, df)
    power = float(nct.sf(crit, df, math.sqrt(n) * 100 * math.log(1.03 / 1.01) / 3))
    return {
        "archive": out,
        "n": n,
        "within_parent_sd_assumed": 3.0,
        "threshold_pct": 1.0,
        "assumed_true_gain_pct": 3.0,
        "half_width_log_points": float(crit * 3 / math.sqrt(n)),
        "power_per_comparison": power,
        "joint_lower_bound": max(0, 2 * power - 1),
    }


def guard_check(job, log, residual):
    """Verify every block's actual integration time, energy and distance diagnostics."""
    g = np.loadtxt(log)
    n = job.args[10]
    if g.shape != (n, 6) or not np.isfinite(g).all():
        raise ValueError("invalid guard log")
    substeps = np.where(np.arange(n) < INITIAL, 2, 1)
    if (
        not np.array_equal(g[:, 0], np.arange(n))
        or not np.array_equal(g[:, 1], job.args[9] * substeps)
        or not np.array_equal(g[:, 2], job.args[4] / substeps)
        or (np.abs(g[:, 3]) > 2).any()
        or not np.allclose(g[:, 3], residual, atol=1e-8, rtol=0)
        or (g[:, 4] < 1).any()
        or (np.diff(g[:, 4]) < 0).any()
        or (g[:, 5] <= 2).any()
    ):
        raise ValueError("step, energy or neighbor guard mismatch")


def window(x):
    """Descriptive checks for one contiguous window. The two paths are oppositely oriented."""
    hot, cold = x[:, 1:3].sum(axis=0)
    q = hot - cold
    t = x[:, 7:].mean(axis=0)
    mid = len(t) // 2
    left, right = t[BATH:mid], t[mid + BATH :][::-1]
    return {
        "sheet_K": float(t.mean()),
        "path_nW": float(q * 1.602176634e-10 / (4 * len(x) * 12e-12)),
        "net_pct": float(200 * (hot + cold) / q) if q > 0 else None,
        "stored_eV": float(x[:, 3].sum()),
        "contact_hot_K": [float(t[:BATH].mean() - a[0]) for a in (left, right)],
        "contact_cold_K": [float(a[-1] - t[mid : mid + BATH].mean()) for a in (left, right)],
        "path_rms_K": float(np.sqrt(np.mean((left - right) ** 2))),
    }


def settling(x):
    """Compare two overlapping 288 ps windows without changing the primary estimate."""
    result = {}
    for label, start in [("previous_72ps", 8), ("primary_144ps", DISCARD)]:
        z = x[start : start + 24]
        result[label] = dict(**window(z), segments=[window(b) for b in np.split(z, 4)])
    return result


def observe(job, raw, log=None):
    x = np.loadtxt(raw)
    blocks = job.args[10]
    if (
        x.shape != (blocks, 7 + job.nx)
        or not np.isfinite(x).all()
        or not np.array_equal(x[:, 0], np.arange(blocks))
    ):
        raise ValueError("missing, corrupt or nonfinite block")
    if (x[:, 5] >= 1.9).any() or (x[:, 6] <= 2.1).any() or (x[:, 7:] <= 0).any():
        raise ValueError("geometry or temperature")
    residual = x[:, 3] - x[:, 1] - x[:, 2]
    if np.max(abs(residual)) > 2.0 + 1e-9:
        raise ValueError("block energy guard")
    if log is not None:
        guard_check(job, log, residual)
    y = x[DISCARD:]
    hot, cold = y[:, 1:3].sum(axis=0)
    p = (hot - cold) * 0.5
    if not hot > 0 > cold:
        raise ValueError("reversed heat")
    profile = y[:, 7:].mean(axis=0)
    strip = profile[:BATH].mean() - profile[job.nx // 2 : job.nx // 2 + BATH].mean()
    drive = job.args[6] - job.args[7]
    power = p * 1.602176634e-19 / (2 * len(y) * 12e-12)
    gw = power / (job.ny * A * math.sqrt(3) / 2 * 1e-10 * drive)
    k = gw * (job.nx * A / 2) / 3.335
    q = y[:, 1] - y[:, 2]
    halves = np.array_split(q, 2)
    mid = (halves[1].mean() - halves[0].mean()) / q.mean()
    metrics = {
        key: float(val)
        for key, val in {
            "k_app_W_mK": k,
            "G_per_width_W_mK": gw,
            "path_W": power,
            "mean_K": profile.mean(),
            "strip_delta_K": strip,
            "imbalance_pct": 100 * (hot + cold) / p,
            "integration_pct": 100 * residual[DISCARD:].sum() / p,
            "half_change_pct": 100 * mid,
            "first_k": k * halves[0].mean() / q.mean(),
            "last_k": k * halves[1].mean() / q.mean(),
            "maximum_bond_A": x[:, 5].max(),
            "min_inspected_second_A": x[:, 6].min(),
        }.items()
    }

    if job.stage == "pilot":
        metrics["settling"] = settling(x)
    return metrics


def diagnostics(rows):
    flags = []
    groups = defaultdict(list)
    for row in rows:
        k = row["key"]
        if (
            abs(row["integration_pct"]) > 0.5
            or row["strip_delta_K"] <= 0
            or abs(row["mean_K"] - 300) > 10
        ):
            flags.append(k + " energy or temperature")
        groups[row["panel"], row["arm"]].append(row)
    for (panel, arm), sample in groups.items():
        # Sum powers to preserve relative reservoir weighting within each arm.
        weights = [r["path_W"] for r in sample]
        for field, tol in [
            ("imbalance_pct", 5.0),
            ("half_change_pct", 15.0 if len(sample) == 1 else 5.0),
        ]:
            value = np.average([r[field] for r in sample], weights=weights)
            if abs(value) > tol:
                flags.append(f"{panel}/{arm} {field} {value:.4f}")
    return flags


def contrasts(rows):
    panels = defaultdict(dict)
    for row in rows:
        panel = panels[row["panel"]]
        sample = panel.setdefault(row["block"], {})
        if row["arm"] in sample:
            raise ValueError("duplicate observation")
        sample[row["arm"]] = row
    results = {}
    for name, panel in panels.items():
        parents = [v["aligned"]["parent"] for v in panel.values()]
        pairs = [("aligned", arm) for arm in next(iter(panel.values())) if arm != "aligned"]
        if "d16" in next(iter(panel.values())):
            pairs.extend([("d16", "d4"), ("d4", "random"), ("d16", "random")])
        for a, b in pairs:
            level = 0.975 if name == "n512" and a == "aligned" and b in ("random", "d4") else 0.95

            def logdiff(field, a=a, b=b, panel=panel):
                return [100 * math.log(v[a][field] / v[b][field]) for v in panel.values()]

            item = paired(logdiff("k_app_W_mK"), parents, level)
            for field in ("first_k", "last_k"):
                if all(v[s][field] > 0 for v in panel.values() for s in (a, b)):
                    item[field + "_pct"] = paired(logdiff(field), parents, level)["gain_pct"]
                else:
                    item[field + "_pct"] = None
            results[f"{name}/{a}-{b}"] = item
    return results


def summarize(stage, rows):
    expected = list(cases(stage))
    if len(rows) != len(expected) or {r["key"] for r in rows} != {j.key for j in expected}:
        raise ValueError("incomplete stage")
    issues = diagnostics(rows)
    out = {
        "stage": stage,
        "count": len(rows),
        "engineering_ok": not issues,
        "issues": issues,
        "min_M_atom_steps_per_worker_s": min(r["M_atom_steps_per_s"] for r in rows),
    }
    if stage == "pilot":
        out["settling"] = {r["key"]: r["settling"] for r in rows}
        out["decision"] = "review throughput and diagnostics" if not issues else "hold"
    else:
        out["contrasts"] = contrasts(rows)
        out["decision"] = "hold" if issues else "sensitivity only"
        if stage == "core" and not issues:
            lower = min(
                out["contrasts"]["n512/aligned-" + b]["gain_pct"][1] for b in ("random", "d4")
            )
            out["decision"] = (
                "both exceed 1%"
                if lower > 1
                else (
                    "positive below practical gate" if lower > 0 else "joint improvement unresolved"
                )
            )
    return out


def read_stage(stage, folder, identity):
    if (folder / "incomplete.json").exists():
        raise ValueError("incomplete allocation")
    allocation = json.loads((folder / "allocation.json").read_text())
    if allocation["stage"] != stage or allocation["identity"] != identity:
        raise ValueError("allocation mismatch")
    rows = []
    for job in cases(stage):
        path = folder / job.key
        meta = json.loads(path.with_suffix(".json").read_text())
        trace = path.with_suffix(".txt")
        if (
            meta["identity"] != identity
            or meta["case"] != job.row()
            or meta["args"] != job.args
            or meta["trace_sha256"] != sha(trace.read_bytes())
            or meta["guard_sha256"] != sha(path.with_suffix(".log").read_bytes())
            or not 0 < meta["seconds"] < math.inf
        ):
            raise ValueError("ledger or trace mismatch " + job.key)
        rows.append(
            {
                **job.row(),
                **observe(job, trace, path.with_suffix(".log")),
                "seconds": meta["seconds"],
                "M_atom_steps_per_s": job.work / meta["seconds"] / 1e6,
            }
        )
    report = summarize(stage, rows)
    if stage == "checks":
        # Use the identical eight 64 nm core seed blocks and four arms for each control.
        core, _ = read_stage("core", folder.parent / "core", identity)
        ref = contrasts(
            [
                r
                for r in core
                if r["panel"] == "n512"
                and r["block"] < 8
                and r["arm"] in {"aligned", "random", "d4", "d16"}
            ]
        )
        report["matched_eight_core"] = ref
        report["sensitivity_changes_pp"] = {}
        for name, test in report["contrasts"].items():
            start = ref["n512/" + name.split("/")[1]]["gain_pct"][1]
            end = test["gain_pct"][1]
            report["sensitivity_changes_pp"][name] = {
                "delta": end - start,
                "review": bool(start * end < 0 or abs(end - start) > 1.0),
            }
    return rows, report


if __name__ == "__main__":
    print(json.dumps(planning(), indent=2))
