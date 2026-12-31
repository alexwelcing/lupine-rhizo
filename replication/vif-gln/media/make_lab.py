"""Refresh the data island in lab.html or verify it offline with --check.

Run from the research package with the pinned numerical dependencies.
This computes reference results, never modifies any source evidence, and
uses no network or web server. Optional --check-js runs the embedded
computations under Node.js with the same data as the browser.
"""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
LAB = ROOT / "lab.html"
for name in ("OPENBLAS_NUM_THREADS", "OMP_NUM_THREADS", "MKL_NUM_THREADS"):
    os.environ[name] = "1"
sys.path[:0] = [str(ROOT / part) for part in ("energy", "framework", "periodic")]
import crosscheck
import stress


def response():
    import numpy as np
    from spectral import project

    target = json.loads((ROOT / "periodic/results/target.json").read_text())
    probes = []
    for record in target:
        i = record["i"]
        q = record["q"]
        path = ROOT / f"periodic/records/target-{q[0]}-{i}.npz"
        with np.load(path, allow_pickle=False) as data:
            step = float(data["step"])
            d, _ = project(data["phi"], data["tr"], data["B"], q, record["denominator"])
        frequencies = record["signed_THz"]
        eig = np.linalg.eigvalsh(d)
        np.testing.assert_allclose(np.sign(eig) * np.sqrt(abs(eig)), frequencies, atol=1e-7, rtol=0)
        if len(frequencies) != 12 or not frequencies[1] < 0 < frequencies[2]:
            raise ValueError("The two-mode crop must include all imaginary modes")
        if tuple(q[1:]) != (17, 51) or record["denominator"] != 68:
            raise ValueError("Unexpected path")
        probes.append(dict(q=q[0], step=step, f=frequencies))
    if sorted((row["q"], row["step"]) for row in probes) != [
        (q, dx) for q in [19, 32] for dx in [0.000125, 0.00025]
    ]:
        raise ValueError("Expected two probes at each of two displacements")
    return probes


def framework():
    summary, rows = stress.stress()
    # stress() rejects any change to the fallback rule at individual points,
    # including a failure of the oxygen interface away from threshold 0.005.
    variants = []
    for key, calls in summary["full_solves"].items():
        species = ("Zn", "O", "H")[: 1 + key.count("oxygen") + key.count("hydrogen")]
        n = sum(z in species for z in stress.irmof().symbols)
        variants.append(
            dict(
                labels=" + ".join(species),
                dimension=3 * n,
                full=calls,
                radius="3.0" if key.startswith("short") else "3.1",
                methods=dict(summary["methods"][key]),
            )
        )
    return dict(variants=variants, rows=rows, thresholds=stress.THRESHOLDS)


def pencils():
    # count_below leaves successive exact leading minors on the diagonal.
    # Save only their signs. Including D_0 = 1 permits an independent
    # recount from sign changes without any floating-point operations.
    Q = crosscheck.Q
    lo, hi = (Q(i, 10**18) for i in (4123105625617660549, 4123105625617660550))
    if not lo**2 < 17 < hi**2:
        raise ArithmeticError("Root enclosure")
    result = {}
    for point in crosscheck.POINTS:
        u = Q(point)
        row = {}
        for power in (14, 13):
            guard = Q(1, 10**power)
            counts = crosscheck.guarded_counts(u, guard)
            pair = []
            for i, m in enumerate((-guard, guard)):
                z = (3 + 9 * u - 6 * (hi if i == 0 else lo)) / 8 + m
                a = crosscheck.shifted(u, z)
                if crosscheck.count_below(a) != counts[i]:
                    raise ArithmeticError("Guard mismatch")
                trace = "+" + "".join("+" if r[j] > 0 else "-" for j, r in enumerate(a))
                if sum(b != c for b, c in zip(trace, trace[1:])) != counts[i]:
                    raise ArithmeticError("Pivot mismatch")
                pair.append(trace)
            row[str(power)] = pair
        result[point] = row
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check", action="store_true", help="Reject outdated data, leave HTML untouched"
    )
    parser.add_argument(
        "--check-js", action="store_true", help="Run the browser calculations with Node"
    )
    args = parser.parse_args()
    source = LAB.read_text(encoding="utf-8")
    data = json.dumps(
        dict(probes=response(), network=framework(), pencil=pencils()),
        separators=(",", ":"),
        allow_nan=False,
    )
    start = '<script id="records" type="application/json">'
    before, existing = source.split(start)
    _, after = existing.split("</script>", 1)
    rendered = before + start + data + "</script>" + after
    if args.check and source != rendered:
        raise SystemExit("Data differ. Inspect upstream changes before regenerating.")
    for link in re.findall(r'(?:href|src)="([^"]+)"|url\("([^"]+)"\)', rendered):
        target = "".join(link).split("#")[0]
        if target and not (ROOT / target).is_file():
            raise SystemExit(f"Missing local file {target}")
    if args.check_js:
        code = rendered.split('<script id="analysis">')[1].split("</script>")[0]
        subprocess.run(
            ["node"],
            input="const records=" + data + ";\n" + code + "\ncheckExamples(records);\n",
            text=True,
            check=True,
        )
    if not args.check and rendered != source:
        LAB.write_text(rendered, encoding="utf-8")
    print("Verified 4 direct spectra, 128 framework queries and 16 integer sign traces.")


if __name__ == "__main__":
    main()
