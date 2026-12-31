"""A guided reading of three decisions. Python standard library only."""

import argparse
import hashlib
import json
from fractions import Fraction as Q
from pathlib import Path

from energy.bounds import compare
from energy.crosscheck import check as count_full

ROOT = Path(__file__).resolve().parent


def require(test, reason):
    if not test:
        raise ValueError(reason)


def read(name):
    return json.loads((ROOT / name).read_text(encoding="utf-8"))


def toy():
    # x = 1 - cos(2 pi t) at quarter periods. All numbers here are exact.
    # For M = [[2,x],[x,2]], M-I has pivots 1 and 1-x^2.
    rows = []
    for i, x in enumerate((0, 1, 2, 1, 0)):
        levels = [2 - x, 2 + x]
        pivot = 1 - x * x
        count = sum(e < 1 for e in levels)
        require((pivot < 0) == count and (pivot == 0) == (1 in levels), "toy inertia")
        rows.append(
            {
                "t": str(Q(i, 4)),
                "x": x,
                "levels": levels,
                "pivot": pivot,
                "below": count,
                "touching": 1 in levels,
            }
        )
    return rows


def alloy(cutoff):
    source = "periodic/results/target.json"
    probes = read(source)
    first = next(p for p in probes if p["i"] == 1 and p["q"] == [19, 17, 51])
    require(first["denominator"] == 68, "probe has moved")
    spectra = [p[key] for p in probes for key in ("signed_THz", "rect_THz")]
    require(len(spectra) == 8 and all(len(f) == 12 for f in spectra), "probe coverage")
    require(
        all(sum(v < -0.05 for v in f) == 1 and sum(v < 0 for v in f) == 2 for f in spectra),
        "recorded counts",
    )
    path = read("periodic/results/path.json")[1]["checks"]
    curve = {row["qx"]: row["count"] for row in path}
    require(len(curve) == 17 and 1 not in curve.values(), "uniform comparison")
    sampled = [curve[t] for t in (0.25, 0.375, 0.5)]
    require(sampled == [0, 2, 0], "AgNi midpoint")
    f = first["signed_THz"]
    # Sensitivity analysis of archived decimal values, not a stability decision.
    return {
        "source": source,
        "q": "(19,17,51)/68",
        "step_A": 0.000125,
        "signed_THz": f[:2],
        "sampled": sampled,
        "uniform_points": len(curve),
        "cutoff_THz": str(cutoff),
        "flagged": sum(Q(str(v)) < -cutoff for v in f),
        "next_test": "periodic/symmetry.md",
        "replay": "python -B verify.py --only periodic",
    }


def framework():
    source = "framework/results.json"
    run = read(source)
    # 4 x 4 x 4, k fastest. At (1,1,1)/4, threshold index 0.
    row = (1 * 4 + 1) * 4 + 1
    total = run["count_rows"][row][0]
    interior = run["summary"][0]["interior_below"]
    controls = run["controls"]
    naive = controls["naive_frozen_interior_count"]
    require(
        run["summary"][0]["threshold"] == 0.005
        and total == controls["quarter_vector_count"]
        and (interior, total, naive) == (12, 22, 20),
        "framework control",
    )
    return {
        "source": source,
        "q": "(1,1,1)/4",
        "threshold": 0.005,
        "interior": interior,
        "interface_by_difference": total - interior,
        "total": total,
        "naive": naive,
        "next_test": "framework/stress.md",
        "replay": "python -B verify.py --only framework",
    }


def energy():
    source = "energy/examples.json"
    examples = read(source)["cases"]
    decisions = {}
    for key, expected in (
        ("coarse", "unresolved"),
        ("refined", "above"),
        ("straddling", "unresolved"),
    ):
        case = examples[key]
        actual = compare(*map(Q, case["u"]), iterations=case["iterations"])
        require(actual == case and actual["ordering"] == expected, "energy " + key)
        decisions[key] = actual["ordering"]
    require(
        examples["coarse"]["u"] == examples["refined"]["u"] == ["809/1000"] * 2,
        "different parameters",
    )
    return {
        "source": source,
        "u": "809/1000",
        "decisions": decisions,
        "full_inertia": count_full(),
        "next_test": "energy/crosscheck.md",
        "replay": "python -B verify.py --only energy",
    }


def walkthrough(cutoff=Q("0.05")):
    return {
        "schema": "rhizo.vif-gln.tour.v1",
        "scope": "guided examples only",
        "manifest_sha256": hashlib.sha256((ROOT / "SHA256SUMS").read_bytes()).hexdigest(),
        "toy": toy(),
        "alloy": alloy(cutoff),
        "framework": framework(),
        "energy": energy(),
        "experiments": {
            "source": "experiments/ledger.json",
            "questions": {name: row["question"] for name, row in read("experiments/ledger.json").items()},
            "next_test": "experiments/README.md",
            "replay": "python -B verify.py --only experiments",
        },
    }


def explain(data):
    a, b, c = (data[key] for key in ("alloy", "framework", "energy"))
    print("How many levels lie strictly below the line?\n")
    print("At t, set x = 1 - cos(2 pi t). Compare levels 2-x and 2+x to 1.")
    print("      t   x    levels    below    on line")
    for r in data["toy"]:
        print(
            f"{r['t']:>7}   {r['x']}    {str(r['levels']):8}  {r['below']}        "
            f"{'yes' if r['touching'] else 'no'}"
        )
    print("Equal endpoints hide the middle. A level on the line deserves a closer look.")
    print("\nA   Where should we sample?  |  AgNi")
    print(f"Endpoint, midpoint and endpoint counts at the study cutoff are {a['sampled']}.")
    print(
        f"At {a['q']} the first two signed frequencies are "
        f"{a['signed_THz'][0]:.6f} and {a['signed_THz'][1]:.6f} THz."
    )
    print(
        f"Both are imaginary. With a strict magnitude cutoff of "
        f"{float(Q(a['cutoff_THz'])):g} THz, the count is {a['flagged']}."
    )
    print("Only this last count changes with --cutoff. The study used 0.05 THz.")
    print("\nB   What can we reuse?  |  IRMOF-1 spring model")
    print(
        f"At {b['q']} and 0.005, the total is {b['total']}. Subtracting the interior's "
        f"{b['interior']} leaves {b['interface_by_difference']}."
    )
    print(
        f"Freezing the interior without correcting cell labels gives {b['naive']}. "
        "Reject that shortcut."
    )
    print("\nC   When can we rank?  |  Three electrons")
    d = c["decisions"]
    print(
        f"At u = 0.809, four bisections give {d['coarse']}. With 60 the estimate is "
        f"{d['refined']} the ground energy."
    )
    print(
        f"If u spans the crossing, the decision stays {d['straddling']}. "
        "Narrow the input range first."
    )
    left, right = c["full_inertia"]["counts"][1:3]
    print(
        f"Across the bracket the count changes from {left} to {right}. "
        "Both determinants are positive."
    )
    print("\nGuided examples only. For a full replay run python -B verify.py")
    for key in (a, b, c, data["experiments"]):
        print(f"  {key['replay']:<37}  {key['next_test']}")


if __name__ == "__main__":
    from verify import integrity

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--json", action="store_true", help="return structured observations")
    parser.add_argument(
        "--cutoff",
        type=Q,
        default=Q("0.05"),
        help="vary only the AgNi example, in signed-frequency magnitude (THz)",
    )
    args = parser.parse_args()
    if not 0 <= args.cutoff <= 1:
        parser.error("Choose a magnitude from 0 to 1 THz for this example")
    integrity()
    report = walkthrough(args.cutoff)
    if args.json:
        print(json.dumps(report, sort_keys=True, indent=2))
    else:
        explain(report)
