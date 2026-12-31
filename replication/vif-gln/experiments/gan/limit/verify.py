"""Audit stored decisions and independent decimal references for the conditioning stress."""

import argparse
import json
from collections import Counter
from decimal import Decimal, localcontext
from pathlib import Path

import numpy as np
from scipy import sparse

from decimal_ldl import calculate, change, compare, exact, pack
from sweep import HERE, ideal_input, inputs, routes, sha

METHODS = ("stream", "fallback", "dense", "remedy")
TOL = Decimal("1e-6")


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def number(v):
    return Decimal(v) if isinstance(v, str) else exact(v)


def unpack(record):
    if not record["valid"]:
        require(record["logdet"] is None and record["compliance"] is None, "Unexpected observables")
        return None
    log = number(record["logdet"])
    C = [[number(x) for x in r] for r in record["compliance"]]
    require(len(C) == 3 and all(len(r) == 3 for r in C), "Malformed compliance")
    require(log.is_finite() and all(x.is_finite() for r in C for x in r), "Nonfinite output")
    return log, C


def assess(method, row, ref):
    if method == "remedy":
        result = ref["remedy"]
    else:
        item = row[method]
        if item["status"] != "returned":
            if item["status"] == "refusal":
                require(
                    item["reason"] in ("Unresolved dense load", "Unresolved sparse load"),
                    "Refusal reason",
                )
                return {"status": "refusal"}
            require(item["status"] == "error", "Unhandled outcome")
            return {"status": "error"}
        result = item["answer"]
    value = unpack(result)
    actual = unpack(ref["truth"])
    route = result.get("route", method)
    if actual is None:
        return {
            "route": route,
            "status": "correct_nonpositive" if value is None else "false_stable",
        }
    if value is None:
        return {"route": route, "status": "false_nonpositive"}
    a, b = map(Decimal, compare(actual, value))
    return {
        "route": route,
        "status": "accurate" if max(a, b) <= TOL else "inaccurate",
        "log_abs": float(a),
        "compliance_relative": float(b),
    }


def score(rows, records):
    require(len(rows) == len(records) == 20, "Incomplete sweep")
    methods = {}
    for method in METHODS:
        results = [assess(method, row, ref) for row, ref in zip(rows, records, strict=True)]
        counts = Counter(x["status"] for x in results)
        routes_used = Counter(x["route"] for x in results if "route" in x)
        methods[method] = {
            "counts": dict(counts),
            "returned_routes": dict(routes_used),
            "max_log_abs": max((r["log_abs"] for r in results if "log_abs" in r), default=None),
            "max_compliance_relative": max(
                (r["compliance_relative"] for r in results if "compliance_relative" in r),
                default=None,
            ),
            "inaccurate": [
                (r["side"] * r["exponent"])
                for r, t in zip(rows, results, strict=True)
                if t["status"] == "inaccurate"
            ],
            "refusals": [
                (r["side"] * r["exponent"])
                for r, t in zip(rows, results, strict=True)
                if t["status"] == "refusal"
            ],
        }
    n = sum(int(d["truth"]["valid"]) for d in records)
    return {
        "stable": n,
        "nonpositive": len(records) - n,
        "methods": methods,
        "remedy_met": methods["remedy"]["counts"]
        == {"correct_nonpositive": len(records) - n, "accurate": n},
    }


def audit(folder, deep=False):
    frozen = (HERE / "PLAN.sha256").read_text().strip().split()
    require(frozen == [sha(HERE / "PLAN.md"), "PLAN.md"], "Changed design")
    manifest = json.loads((folder / "manifest.json").read_text())
    require(
        manifest == {name: sha(folder / name) for name in ("results.json", "ideal.npz")},
        "Changed records",
    )
    data = json.loads((folder / "results.json").read_text())
    with np.load(folder / "ideal.npz", allow_pickle=False) as z:
        H = sparse.csr_matrix(z["H"])
    require(H.shape == (192, 192) and (H - H.T).nnz == 0, "Invalid Hessian")
    K = H.toarray()[3:, 3:]
    records = data["decimal"]["records"]
    base = unpack(data["decimal"]["ideal"])
    direct_err = []
    direct_count = 0
    with localcontext() as context:
        context.prec = 60
        require(
            abs(exact(data["critical"]) * base[1][0][0] - 1) < Decimal("1e-10"),
            "Unexpected spring scale",
        )
        for (expected, test, grounded), item, ref in zip(
            inputs(H, data["critical"]), data["rows"], records, strict=True
        ):
            require(all(item[k] == v for k, v in expected.items()), "Grounded change differs")
            delta = exact(grounded[0, 0]) - exact(K[0, 0])
            margin, truth = change(base, delta)
            require(
                delta == Decimal(ref["delta"])
                and margin == Decimal(ref["margin"])
                and ref["truth"] == pack(truth),
                "Rank-one update differs",
            )
            if item["exponent"] in (5, 14):
                check = ref["direct"]
                direct_count += 1
                require(check["valid"] == (truth is not None), "Refactorization changed sign")
                if truth is not None:
                    require(len(check["errors"]) == 2, "Missing direct check")
                    direct_err.extend(map(Decimal, check["errors"]))
        require(
            direct_count == 4 and max(direct_err) < Decimal("1e-30"), "Refactorization mismatch"
        )
        summary = score(data["rows"], records)
        report = {
            "passed": True,
            "summary": summary,
            "decimal_direct_cases": direct_count,
            "max_direct_error": float(max(direct_err)),
            "deep": deep,
            "cases": [
                {
                    "exponent": r["exponent"],
                    "side": r["side"],
                    "margin": float(ref["margin"]),
                    "answers": {m: assess(m, r, ref) for m in METHODS},
                }
                for r, ref in zip(data["rows"], records, strict=True)
            ],
        }
        if deep:
            require(calculate(K, data["rows"]) == data["decimal"], "Decimal recomputation changed")
            diff = ideal_input() - H
            report["regenerated_hessian_max_abs"] = float(np.abs(diff.data).max(initial=0.0))
            require(
                report["regenerated_hessian_max_abs"] < 1e-10, "Regenerated input outside tolerance"
            )
            _, rerun = routes(H, data["critical"])
            report["local_replay"] = score(rerun, records)
            report["same_summary_here"] = report["local_replay"] == summary
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", nargs="?", type=Path, default=HERE / "data")
    parser.add_argument("--deep", action="store_true")
    args = parser.parse_args()
    print(json.dumps(audit(args.folder, args.deep), indent=2, allow_nan=False))
