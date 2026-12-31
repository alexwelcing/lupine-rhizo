"""Compare harmonic prefactors from identical projected Cartesian Hessians."""

import argparse
from pathlib import Path
import json
from time import perf_counter
from spectrum import check, hessian, diagnostics, evaluate, prefactor

CASES = [
    "Cu4-1000",
    "Al4-1000",
    "Ni4-1000",
    "Cu5-1000",
    "Cu6-1000",
    "Cu8-1000",
    "Cu4-500",
    "Cu4-2000",
]
METHODS = ["spectrum", "dense", "sectors"]


def compare(root, case, repeats):
    pair = [hessian(root / f"{case}-{k}.npz") for k in "xy"]
    mass = pair[0][5]
    details = {k: diagnostics(h) for k, h in zip("xy", pair)}
    expected = prefactor(*(d["log_positive"] for d in details.values()), mass)
    print(case, "THz", expected, flush=True)
    report = dict(frequency_thz=expected, diagnostics=details)
    for r in range(repeats):
        for method in METHODS[r % 3 :] + METHODS[: r % 3]:
            t0 = perf_counter()
            values = [evaluate(h, method) for h in pair]
            result = prefactor(*values, mass)
            seconds = perf_counter() - t0
            check(
                max(abs(v - d["log_positive"]) for v, d in zip(values, details.values())) < 1e-6,
                "Log determinants disagree",
            )
            check(abs(result / expected - 1) < 1e-7, "Prefactor disagreement")
            report.setdefault(method, []).append(dict(seconds=seconds, frequency_thz=result))
            print(case, r, method, seconds, flush=True)
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("cases", nargs="*")
    parser.add_argument("--repeats", type=int, default=3)
    args = parser.parse_args()
    args.out.mkdir(exist_ok=True, parents=True)
    for case in args.cases or CASES:
        target = args.out / f"{case}.json"
        if target.exists():
            raise FileExistsError(str(target))
        record = compare(args.root, case, args.repeats)
        target.write_text(json.dumps(record, indent=2) + "\n")
