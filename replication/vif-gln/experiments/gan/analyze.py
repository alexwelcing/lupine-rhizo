"""Score sealed choices only after loading the distinct reference records."""

from collections import Counter
import csv
import io
import json
from statistics import median

import numpy as np

import challenge
import transfer
import cholesky
import parity
from compare import errors
from geometry import BOXES, EXTRA, check, PATHS, SCALES
from router import BUDGET, accepted


def read(path):
    obj = json.loads(path.read_text())
    # Reject nonstandard NaN/Infinity and floating point overflow.
    json.dumps(obj, allow_nan=False)
    return obj


def choices(rows, flag):
    return {
        name: sum((r[flag] == take and r["mirror_ok"] == safe) for r in rows)
        for name, take, safe in [
            ("accepted_safe", True, True),
            ("accepted_unsafe", True, False),
            ("declined_safe", False, True),
            ("declined_unsafe", False, False),
        ]
    }


def peak(rows, key):
    return max(abs(row[key] or 0) for row in rows)


def summary(rows):
    return dict(
        n=len(rows),
        routes=dict(Counter(row["route"] for row in rows)),
        patch_hits=sum(row["cache_hit"] for row in rows),
        mirror=choices(rows, "take"),
        tightened=choices(rows, "take_either"),
        blind_reuse_failures=sum(not r["reuse_ok"] for r in rows),
        wrong_inertia=sum(not row["sign_ok"] for row in rows),
        failed_adaptive=sum(not row["ok"] for row in rows),
        failed_sparse=sum(not row["sparse_ok"] for row in rows),
        failed_reduced=sum(not row["ok"] and row["reduced"] for row in rows),
        full_when_mirror_safe=sum(row["mirror_ok"] and not row["reduced"] for row in rows),
        full_when_tighter_would_pass=sum(row["take_either"] and not row["reduced"] for row in rows),
        worst_log=peak(rows, "log_abs"),
        worst_compliance=peak(rows, "relative_compliance"),
        max_blind_mirror_log=peak(rows, "mirror_log"),
        max_blind_mirror_compliance=peak(rows, "mirror_compliance"),
    )


def validate_extra(z):
    if "log_bound" in z:
        fresh = (
            z["compliance_bound"] is not None
            and max(z["log_bound"], z["compliance_bound"]) <= BUDGET
        )
        check(0 <= z["q"] < 1 and z["gap"] > 0 and z["trace"] >= 0, "Invalid lifted gap")
        check(
            abs(z["log_bound"] - z["trace"] - 0.5 * z["q"] ** 2 / (1 - z["q"])) < 1e-12,
            "Inconsistent second-order bound",
        )
    else:
        fresh = False
    check(z["extra"] == fresh and not (z["old"] and fresh), "Changed secondary admission")


def score_case(key, label, r, ref, base, extra):
    a = r["adaptive"]
    m = r["mirror"]
    check(
        m["take"] == accepted(m["dropped"], m.get("gap", 0)) and m["take"] == extra["old"],
        "Mirror decision",
    )
    validate_extra(extra)
    err = errors(a, ref)
    naive = errors(m["answer"], ref)
    check(errors(m["answer"], extra["answer"])["ok"], "Different mirror calculation")
    reduced = a["route"] in ("setup", "reuse", "mirror", "patch")
    if reduced:
        s, g = a["dropped"], a["gap"]
        check(accepted(s, g) and a["valid"], "Outside the truncation allowance")
        check(
            abs(s / g - a["compliance_bound"]) < 1e-15
            and abs(np.log1p(-s / g) + a["log_bound"]) < 1e-15,
            "Residual",
        )
    else:
        check(a["route"] in ("sparse", "dense", "indefinite"), "Unknown route")
    return dict(
        box=key,
        case=label,
        route=a["route"],
        cache_hit=a.get("cache_hit", False),
        reduced=reduced,
        valid=ref["valid"],
        sign_ok=a["valid"] == ref["valid"],
        ok=err["ok"],
        log_abs=err["log"],
        relative_compliance=err["compliance"],
        sparse_ok=errors(r["sparse"], ref)["ok"],
        reuse_ok=errors(base, ref)["ok"],
        mirror_ok=naive["ok"],
        mirror_log=naive["log"],
        mirror_compliance=naive["compliance"],
        take=m["take"],
        take_either=m["take"] or extra["extra"],
        omitted=a.get("dropped"),
        gap=a.get("gap"),
        patch_size=a.get("size"),
        moved=r.get("moved"),
        amplitude=r.get("amplitude"),
    )


def cohort(primary, folder, other):
    check(challenge.seal(folder) == read(folder / "seal.json"), "Invalid seal")
    ans, ref = [read(folder / file) for file in ("answers.json", "reference.json")]
    boxes = BOXES if primary else EXTRA
    check(list(ans) == list(ref) == list(boxes), "Unexpected cohort")
    rows = []
    controls = []
    comp = []
    for k in boxes:
        if primary:
            a, b = ans[k]["frames"], ref[k]["frames"]
            labels = ["ideal"] + [f"{p}-{i}" for p in PATHS for i in range(7)]
            check(
                set(ans[k]["controls"]) == {"compressed", "species_swap", "permutation_rewrap"},
                "Missing domain control",
            )
            check(all(ans[k]["controls"].values()), "Domain check failed")
        else:
            a, b = ans[k], ref[k]
            labels = ["ideal"] + [
                f"move{n}-{j:02d}" for n in (1, 2, 8, int(k[1:])) for j in range(16)
            ]
            sites = [s for label in labels[1:49] for s in a[label]["sites"]]
            check(
                len(sites) == len(set(sites)) == 176
                and min(sites) >= 2
                and max(sites) < int(k[1:]),
                "Revisited sites",
            )
        check(list(a) == list(b) == labels, "Missing frames")
        base = a["ideal"]["sparse"]
        for label in labels:
            if label == "ideal" and not primary:
                check(errors(a[label]["adaptive"], b[label])["ok"], "Transfer setup")
                continue
            rows.append(score_case(k, label, a[label], b[label], base, other[k][label]))
            if primary and k not in challenge.LARGE and (label == "ideal" or label.endswith("-6")):
                v = b[label]["complement"]
                comp.append([abs(v["logdet_difference"]), v["compliance_max_abs_difference"]])
        if primary:
            u = np.array([1.0, 1.0, 0.0]) / np.sqrt(2) if k[0] == "W" else np.array([1.0, 0.0, 0.0])
            scale = float(u @ np.array(b["ideal"]["compliance"]) @ u)
            for label, side in (("soft", -1), ("unstable", 1)):
                r = ans[k]["springs"][label]
                truth = ref[k]["springs"][label]
                check(abs(scale * r["alpha"] - 1 - side * 1e-5) < 1e-10, "Threshold not reproduced")
                check(truth["valid"] == (side < 0), "Spring reference sign")
                if side > 0:
                    check(
                        truth["diagnostics"]["grounded_inertia"]["negative"] == 1,
                        "Unexpected inertia",
                    )
                controls.append(score_case(k, label, r, truth, base, other[k][label]))
    return rows, controls, comp


def near(folder):
    a, b = [read(folder / "extra" / name) for name in ("near.json", "dense.json")]
    check(list(a) == list(b) == list(parity.KEYS), "Missing near-mirror material")
    rows = []
    for k in parity.KEYS:
        check(
            list(a[k]) == list(b[k]) == [f"near-{i:02d}" for i in range(16)], "Missing near cases"
        )
        for label, r in a[k].items():
            validate_extra(r)
            e = errors(r["answer"], b[k][label])
            rows.append(
                dict(
                    box=k,
                    case=label,
                    amplitude=r["amplitude"],
                    take=r["old"],
                    take_either=r["old"] or r["extra"],
                    mirror_ok=e["ok"],
                    log_abs=e["log"],
                    relative_compliance=e["compliance"],
                    log_bound=r.get("log_bound"),
                    compliance_bound=r.get("compliance_bound"),
                )
            )
    return rows


def timing(trials, order, key):
    for pair, expected in zip(trials, order, strict=True):
        check([v["method"] for v in pair] == expected, "Wrong timing order")
    times = {
        m: [next(r[key] for r in pair if r["method"] == m) for pair in trials] for m in order[0]
    }
    check(all(min(v) > 0 for v in times.values()), "Timer")
    med = {k: median(v) for k, v in times.items()}
    out = dict(median_s=med)
    for k, v in times.items():
        if k == "adaptive":
            continue
        ratios = [x / y for x, y in zip(v, times["adaptive"], strict=True)]
        out[k] = dict(
            ratio=med[k] / med["adaptive"], wins=sum(v > 1 for v in ratios), paired=ratios
        )
    return out


def clocks(root):
    results = {}
    primary = read(root / "data/times.json")
    cold = read(root / "additional/times.json")
    extra = read(root / "cholesky.json")
    check(
        (primary["seed"], cold["seed"], extra["seed"])
        == (challenge.SEED, transfer.SEED, cholesky.SEED),
        "Seeds",
    )
    order = challenge.orders() | {k: dict(cold=v) for k, v in transfer.orders().items()}
    data = primary["records"] | {k: dict(cold=v) for k, v in cold["records"].items()}
    failures = 0
    for k, streams in cholesky.orders().items():
        for w, lst in streams.items():
            t = extra["records"][k][w]
            for row in t:
                for d in row:
                    failures += d["failed"]
                    check(
                        sum(d["routes"].values()) == dict(local=15, mixed=29, cold=17)[w],
                        "Incomplete timed results",
                    )
                    if d["failed"] == 0:
                        check(
                            0 <= d["log"] <= 1e-6 and 0 <= d["compliance"] <= 1e-6,
                            "Timed method accuracy",
                        )
            results[k + "_" + w] = dict(
                original={m: timing(data[k][w], order[k][w], m) for m in ("wall", "cpu")},
                cholesky={m: timing(t, lst, m) for m in ("wall", "cpu")},
            )
    return results, failures


def metrics(root, engine):
    other = read(root / "extra/earlier.json")
    a, controls, comp = cohort(True, root / "data", other)
    b, _, _ = cohort(False, root / "additional", other)
    c = near(root)
    check([len(v) for v in (a, b, c, controls, comp)] == [116, 128, 64, 8, 10], "Panel size")
    local = [row for row in a if row["case"].startswith(("nitrogen", "gallium"))]
    check(len(local) == 56, "Local sample count")
    sub = {k: summary([r for r in a + b if r["box"] == k]) for k in (*BOXES, *EXTRA)}
    totals = summary(a)
    springs = summary(controls)
    transfer_summary = summary(b)
    mirror = {key: choices(c, key) for key in ("take", "take_either")}
    added = [r for r in c if r["take_either"]]
    mirror.update(log_max=peak(added, "log_abs"), compliance_max=peak(added, "relative_compliance"))
    times, failures = clocks(root)
    primary = [times[k + "_local"]["original"]["wall"]["sparse"] for k in challenge.LARGE]
    speed = all(x["ratio"] >= 1.2 and x["wins"] >= 4 for x in primary)
    reduced = sum(r["reduced"] for r in local)

    def correct(s):
        return (
            s["failed_adaptive"] == 0
            and s["failed_sparse"] == 0
            and s["mirror"]["accepted_unsafe"] == 0
        )

    valid = (
        correct(totals)
        and correct(springs)
        and reduced >= 28
        and engine["criteria_met"]
        and np.max(comp) <= 1e-6
    )
    decision = dict(
        numerical=bool(valid),
        local_speed=speed,
        primary_met=bool(valid and speed),
        transfer_met=correct(transfer_summary),
        alternate_backend_met=failures == 0,
        new_mirror_met=mirror["take_either"]["accepted_unsafe"] == 0
        and mirror["take_either"]["accepted_safe"] > mirror["take"]["accepted_safe"],
    )
    for row in a:
        path, _, i = row["case"].partition("-")
        row["amplitude"] = 0.0 if not i else SCALES[int(i)]
        row["moved"] = 0 if not i else 1 if path in ("nitrogen", "gallium") else int(row["box"][1:])
    return dict(
        decision=decision,
        primary=totals,
        local_reduced=reduced,
        transfer=transfer_summary,
        near_mirror=mirror,
        artificial_springs=springs,
        compressed_refusals=4,
        complement_max=np.max(comp, axis=0).tolist(),
        by_box=sub,
        clocks=times,
        cholesky_failures=failures,
        engine={k: v for k, v in engine.items() if k != "records"},
    ), {"frames.csv": a + b, "controls.csv": controls, "near.csv": c}


def csv_string(rows):
    text = io.StringIO()
    w = csv.DictWriter(text, fieldnames=list(rows[0]), lineterminator="\n")
    w.writeheader()
    w.writerows(rows)
    return text.getvalue()
