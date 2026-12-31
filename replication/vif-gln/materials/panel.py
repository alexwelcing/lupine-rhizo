"""Audit the Z1 comparison and test a geometry-only queue for follow-up calculations."""

import csv
from itertools import combinations, product
from io import StringIO
import json
from pathlib import Path

import numpy as np
from scipy.stats import spearmanr

HERE = Path(__file__).resolve().parent
SIGMA, CUTOFF = 0.7, 6.0
SCORES = ("short_li", "short_any", "peak_li", "mobile_shift", "host_rms", "phase", "magnitude")


def check(ok, message):
    if not ok:
        raise ValueError(message)


def mic(dx, cell):
    """Shortest Cartesian distances. Certify the search radius also for skew cells."""
    f = dx @ np.linalg.inv(cell)
    f -= np.rint(f)
    smallest = np.linalg.svd(cell, compute_uv=False)[-1]
    for r in range(1, 21):
        offsets = np.array(list(product(range(-r, r + 1), repeat=3)))
        d = np.linalg.norm((f[:, None, :] + offsets) @ cell, axis=2).min(axis=1)
        if np.max(d) < (r + 0.5) * smallest:
            return d
    raise ValueError("Cell too ill-conditioned")


class Torus:
    def __init__(self, cell, symbols, cutoff=CUTOFF):
        # |k_i| <= |G| |a_i| / 2pi. The first nonzero index is positive.
        bounds = np.ceil(np.linalg.norm(cell, axis=1) * cutoff / (2 * np.pi)).astype(int)
        k = np.array(list(product(*(range(-n, n + 1) for n in bounds))))
        k = k[k[np.arange(len(k)), np.argmax(k != 0, axis=1)] > 0]
        wave = 2 * np.pi * k @ np.linalg.inv(cell).T
        q = np.linalg.norm(wave, axis=1)
        self.G = wave[q <= cutoff]
        self.w = np.exp(-0.5 * (SIGMA * q[q <= cutoff]) ** 2)
        self.host = np.array(symbols[1:])
        self.species, self.group = np.unique(self.host, return_inverse=True)
        self.li = list(self.species).index("Li")
        self.volume = abs(np.linalg.det(cell))

    def coefficients(self, x):
        arg = (x[1:] - x[0]) @ self.G.T
        phase = np.cos(arg) - 1j * np.sin(arg)
        return np.stack([phase[self.group == s].sum(axis=0) for s in range(len(self.species))])

    def compare(self, a, b):
        def norm(z):
            return float(
                np.linalg.norm(z * self.w) / (np.sqrt(len(self.host)) * np.linalg.norm(self.w))
            )

        return norm(a - b), norm(abs(a) - abs(b))

    def density(self, a):
        # Half shell plus zero frequency for the periodized Gaussian at Li0.
        return ((self.host == "Li").sum() + 2 * self.w @ a[self.li].real) / self.volume


def triage(initial_path, cutoff=CUTOFF):
    """Only initial images enter this queue. Larger scores are flagged first."""
    first = initial_path[0]
    cell = np.array(first["cell_angstrom"])
    symbols = first["symbols"]
    check(symbols[0] == "Li" and symbols.count("Li") > 1, "Missing mobile or host lithium")
    t = Torus(cell, symbols, cutoff)
    origin = np.array(first["positions_angstrom"])
    c = t.coefficients(origin)
    li, any_host, density = [], [], []
    for frame in initial_path:
        check(
            all(frame["pbc"])
            and frame["cell_angstrom"] == first["cell_angstrom"]
            and symbols == frame["symbols"],
            "Cell or species mismatch",
        )
        x = np.array(frame["positions_angstrom"])
        check(np.array_equal(x[1:], origin[1:]), "Frozen host needed for phase update")
        # Moving the origin by s multiplies each coefficient by exp(i G.s).
        centered = c * np.exp(1j * (t.G @ (x[0] - origin[0])))
        d = mic(x[1:] - x[0], cell)
        li.append(d[t.host == "Li"].min())
        any_host.append(d.min())
        density.append(t.density(centered))
    return dict(
        short_li=-min(li),
        short_any=-min(any_host),
        peak_li=max(density),
        peak_image=int(np.argmax(density)),
    )


def geometry(row):
    first = row["input"][0]
    cell = np.array(first["cell_angstrom"])
    symbols = first["symbols"]
    t = Torus(cell, symbols)
    results = []
    for i, source, target in zip(row["indices"], row["input"], row["relaxed"], strict=True):
        check(
            source == row["initial_path"][i]
            and all(target["pbc"])
            and first["cell_angstrom"] == target["cell_angstrom"]
            and symbols == target["symbols"],
            "Unmatched frames",
        )
        x, y = (np.array(frame["positions_angstrom"]) for frame in (source, target))
        u = mic(y - x, cell)
        phase, magnitude = t.compare(t.coefficients(x), t.coefficients(y))
        results.append(
            dict(
                image=i,
                mobile_shift=u[0],
                host_rms=np.sqrt(np.mean(u[1:] ** 2)),
                host_max=u[1:].max(),
                host_index=1 + int(u[1:].argmax()),
                phase=phase,
                magnitude=magnitude,
            )
        )
    return results


def record(row, gate):
    models = list(row["models"].values())
    e = row["reference_profile"]
    check(
        len(e) == row["images"] == len(row["initial_path"])
        and int(np.argmax(e)) == row["indices"][1]
        and abs(np.ptp(e) - row["vasp"]) < 1e-9
        and abs(1000 * (row["gpaw"] - row["vasp"]) - row["signed_mev"]) < 1e-6,
        "Profile",
    )
    same = len(models) == 4 and len({tuple(m[:2]) for m in models}) == 1
    exact = len(models) == 4 and all(abs(m[2] - row["gpaw"]) < 1e-9 for m in models)
    endpoints = geometry(row)
    return dict(
        path=row["index"],
        system=row["system"],
        gpaw_ev=row["gpaw"],
        vasp_ev=row["vasp"],
        signed_mev=row["signed_mev"],
        outside=int(abs(row["signed_mev"]) > gate),
        guidance=len(models),
        same_picks=int(same),
        all_recover=int(exact),
        vasp_min=int(np.argmin(e)),
        **triage(row["initial_path"]),
        **endpoints[1],
        start_rms=endpoints[0]["host_rms"],
        end_rms=endpoints[2]["host_rms"],
        start_phase=endpoints[0]["phase"],
        end_phase=endpoints[2]["phase"],
    )


def compare(rows):
    reference = sorted(rows, key=lambda x: -abs(x["signed_mev"]))
    pairs = list(combinations(rows, 2))
    flipped = [
        (a, b)
        for a, b in pairs
        if (a["gpaw_ev"] - b["gpaw_ev"]) * (a["vasp_ev"] - b["vasp_ev"]) < 0
    ]
    signals = {}
    for key in SCORES:
        ranking = [x["path"] for x in sorted(rows, key=lambda x: -x[key])]
        rho = spearmanr([r[key] for r in rows], [abs(r["signed_mev"]) for r in rows]).statistic
        signals[key] = dict(
            rho=round(float(rho), 5),
            top=ranking[:5],
            hits=len(set(ranking[:5]) & {x["path"] for x in reference[:5]}),
        )
    return dict(
        n=len(rows),
        largest=[x["path"] for x in reference[:5]],
        reversed=len(flipped),
        pairs=len(pairs),
        scores=signals,
    )


def audit(dataset):
    rows = [record(row, dataset["gate_mev"]) for row in dataset["rows"]]
    check(
        sorted([r["path"] for r in rows] + dataset["deferred"]) == list(range(30))
        and len(rows) == 23
        and dataset["gate_mev"] == 40.0,
        "Population",
    )
    summary = {}
    for name, subset in [
        ("active", rows),
        ("complete", [x for x in rows if x["guidance"] == 4]),
        ("unanimous", [x for x in rows if x["same_picks"]]),
        ("recovered", [x for x in rows if x["all_recover"]]),
    ]:
        summary[name] = dict(n=len(subset), outside=sum(r["outside"] for r in subset))
    summary.update(
        full=compare(rows),
        without_0_14=compare([r for r in rows if r["path"] not in (0, 14)]),
        recovered_pairs=compare([r for r in rows if r["all_recover"]])["reversed"],
    )
    return rows, summary


def table(rows):
    buf = StringIO()
    w = csv.DictWriter(buf, fieldnames=list(rows[0]), lineterminator="\n")
    w.writeheader()
    for row in rows:
        w.writerow(
            {k: f"{v:.8f}" if isinstance(v, (float, np.floating)) else v for k, v in row.items()}
        )
    return buf.getvalue()


if __name__ == "__main__":
    rows, report = audit(json.loads((HERE / "inputs.json").read_text()))
    print(json.dumps(report, indent=2))
    (HERE / "paths.csv").write_text(table(rows))
