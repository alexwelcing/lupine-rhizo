"""Offline deterministic domain audit. Use --full to recompute every eigensolve."""

import argparse
import json
from math import isclose, isfinite

from counting import count_record
from domain import (
    MODELS,
    PAIRS,
    REGIMES,
    ROOT,
    SAMPLES,
    WIDTHS,
    Templates,
    digest,
    draw,
    encode,
    matrices,
    periodic,
    report,
    require,
    sample,
    spectra,
    summary,
)
from scaling import scaling
from shortcut import shortcut


def compare(x, y, label="record"):
    if isinstance(y, dict):
        require(isinstance(x, dict) and x.keys() == y.keys(), label)
        for k in y:
            compare(x[k], y[k], label + "/" + k)
    elif isinstance(y, list):
        require(isinstance(x, list) and len(x) == len(y), label)
        for i, v in enumerate(y):
            compare(x[i], v, label + "/" + str(i))
    elif isinstance(y, float):
        require(
            isinstance(x, float) and isfinite(x) and isclose(x, y, abs_tol=2e-8, rel_tol=1e-8),
            label,
        )
    else:
        require(type(x) is type(y) and x == y, label)


def load(name):
    return json.loads((ROOT / (name + ".json")).read_text())


def check_row(row, x):
    require(row["mask"] == format(encode(x), "036x"), "draw mismatch")
    require(
        len(row["score"]) == len(WIDTHS) and all(isfinite(s) for s in row["score"]),
        "score",
    )
    require(
        isfinite(row["leak"]) and 0 <= row["leak"] < 1 and (row["leak"] < 1e-10) == periodic(x),
        "leakage",
    )


def check(model, rows, run):
    k = matrices(model + "_12")[0]
    small = matrices(model)[0]
    require(
        rows["force_residual"] < 1e-5 and rows["folding_residual"] < 0.01,
        "stiffness residual",
    )
    require(rows.keys() == {"force_residual", "folding_residual", *PAIRS}, "pair coverage")
    n = 0
    for pair, codes in PAIRS.items():
        t = Templates(small, codes)
        row = rows[pair]
        require(row.keys() == {"norm_squared", "null", *REGIMES}, "regime coverage")
        compare({str(w): v for w, v in t.norm.items()}, row["norm_squared"])
        require(len(row["null"]) == SAMPLES, "reference count")
        for i, item in enumerate(row["null"]):
            x = draw(0, "random", i)
            check_row(item, x)
            if run and i == 0:
                w, y, leak = spectra(k, x)
                compare(leak, item["leak"])
                compare(t.apply(w, y).tolist(), item["score"])
        for cond in REGIMES:
            groups = row[cond]["groups"]
            for c, group in zip(codes, groups, strict=True):
                require(len(group) == (1 if cond == "ordered" else SAMPLES), "sample count")
                for i, item in enumerate(group):
                    x = draw(c, cond, i)
                    check_row(item, x)
                    require(item["periodic"] == periodic(x), "mass guard")
                    if run and i == 0 and (cond == "ordered" or c == codes[0]):
                        compare(sample(k, x, t), item)
            compare(summary(*groups), row[cond]["stats"])
            n += row[cond]["stats"]["rejected"]
    return n


def verify(full=False):
    compare(count_record(), load("structure"))
    compare(scaling(), load("scaling"))
    rows = load("samples")
    compare(shortcut(rows), load("shortcut"))
    compare(digest(), rows["sources"])
    compare(list(WIDTHS), rows["widths"])
    require(set(rows["models"]) == set(MODELS), "model list")
    rejected = {m: check(m, rows["models"][m], not full) for m in MODELS}
    if full:
        compare(json.loads(json.dumps(report(), allow_nan=False)), rows)
    return {
        "passed": True,
        "all_spectra_recomputed": full,
        "disordered_rejections_by_model": rejected,
    }


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--full", action="store_true")
    print(json.dumps(verify(p.parse_args().full), indent=2))
