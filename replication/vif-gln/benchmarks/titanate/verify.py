"""Offline replay of lithium titanate NEB sampling and endpoint sensitivity."""

from collections import Counter
from itertools import combinations
from pathlib import Path
from grid import comparison
import json
import re

HERE = Path(__file__).resolve().parent
ELEMENTS = {"Li4+x": (5, 169), "Li5+x": (7, 177), "Li7-x": (0, 191)}
PAPER_HOPS = {"Li4+x": 5, "Li5+x": 6}
PAPER_MEV = {"Li4+x": 343, "Li5+x": 216, "Li7-x": 455}


def check(condition, message):
    if not condition:
        raise ValueError(message)


def compare_images(e, scale=1000):
    """Endpoint and center control, integer ticks until conversion to meV."""
    n = len(e)
    chosen = sorted({0, (n - 1) // 2, n // 2, n - 1})
    sparse = [e[i] for i in chosen]
    high, low = max(e), min(e)
    peak_loss, trough_loss = high - max(sparse), min(sparse) - low
    full = high - low
    coarse = max(sparse) - min(sparse)
    check(full - coarse == peak_loss + trough_loss, "Range identity")
    return dict(
        indices=chosen,
        maximum_index=e.index(high),
        minimum_index=e.index(low),
        full_mev=full / scale,
        sparse_mev=coarse / scale,
        missed_maximum_mev=peak_loss / scale,
        missed_minimum_mev=trough_loss / scale,
        peak_above_first_mev=(high - e[0]) / scale,
        peak_above_last_mev=(high - e[-1]) / scale,
        sparse_above_first_mev=(max(sparse) - e[0]) / scale,
        sparse_above_last_mev=(max(sparse) - e[-1]) / scale,
    )


def ordering(profiles, counts):
    out = {}
    for m, n in counts.items():

        def ranges(i):
            e = profiles[f"{m}/hop{i}"]["energy_uev"]
            s = [e[0], e[len(e) // 2], e[-1]]  # all component counts are odd
            return max(e) - min(e), max(s) - min(s)

        inversions, ties = [], []
        for i, j in combinations(range(1, n + 1), 2):
            a, b = ranges(i)
            c, d = ranges(j)
            if a == c or b == d:
                ties.append([i, j])
            elif (a - c) * (b - d) < 0:
                inversions.append([i, j])
        out[m] = dict(pairs=n * (n - 1) // 2, ties=ties, reversed=inversions)
    return out


def check_receipts(tables, outputs):
    expected = {
        f"{m}/hop{i}": (7 if m == "Li4+x" and i == 5 else 5)
        for m, (n, _) in ELEMENTS.items()
        for i in range(1, n + 1)
    }
    expected.update({"Li4+x/stitched": 23, "Li5+x/stitched": 25, "Li7-x/single": 9})
    check(set(tables) == set(outputs) == set(expected), "Coverage")
    residuals, records = [], []
    for k, n in expected.items():
        d = tables[k]
        dist, force, e = d["distance_uA"], d["force_uev_per_A"], d["energy_uev"]
        check(len(dist) == len(e) == len(force) == len(outputs[k]) == n, "Image count")
        check(
            dist[0] == e[0] == 0 and all(a < b for a, b in zip(dist, dist[1:])), "Image coordinates"
        )
        check(all(type(v) is int for v in dist + force + e), "Integer table")
        anchor = outputs[k][0]["sigma0_e8"]
        for j, x in enumerate(outputs[k]):
            check(x["sites"] == ELEMENTS[k.split("/")[0]][1], "Site count")
            check(x["scf_stop"] and (x["relaxation_stop"] or x["nsw"] == 0), "Stop flags")
            check(
                all(
                    re.fullmatch("[0-9a-f]{64}", x[field])
                    for field in ("cell_sha256", "xyz_sha256", "outcar_sha256")
                ),
                "Output digests",
            )
            residuals.append(abs(x["sigma0_e8"] - anchor - e[j] * 100))
            records.append(x)
    check(max(residuals) <= 50, "Table and OUTCAR sigma->0 energy mismatch")
    return dict(
        numbered_images=len(records),
        unique_compressed_outputs=len({r["outcar_sha256"] for r in records}),
        max_table_difference_uev=max(residuals) / 100,
        nsw=dict(Counter(x["nsw"] for x in records)),
    )


def join(m, outputs):
    """Use each hop's own endpoints. Require identical numbered OUTCARs at joins."""
    if m == "Li7-x":
        return outputs[m + "/single"], []
    series = []
    joins = [0]
    for i in range(1, PAPER_HOPS[m] + 1):
        block = outputs[f"{m}/hop{i}"]
        if series:
            check(series[-1] == block[0], f"Junction mismatch before {m} hop {i}")
            block = block[1:]
        series.extend(block)
        joins.append(len(series) - 1)
    return series, joins


def reconcile(m, outputs):
    composed, boundaries = join(m, outputs)
    stored = outputs[m + ("/stitched" if boundaries else "/single")]
    differences = []
    for i, (s, c) in enumerate(zip(stored, composed, strict=True)):
        if s != c:
            differences.append(
                dict(
                    index=i,
                    stored_minus_hop_mev=(s["sigma0_e8"] - c["sigma0_e8"]) / 100000,
                    stored_nsw=s["nsw"],
                    hop_nsw=c["nsw"],
                    same_cell_text=s["cell_sha256"] == c["cell_sha256"],
                    same_xyz_text=s["xyz_sha256"] == c["xyz_sha256"],
                )
            )
    check(
        [r["index"] for r in differences] == (boundaries if m == "Li4+x" else []),
        "Unexpected source alignment",
    )
    check(
        all(r["stored_nsw"] == 0 and r["hop_nsw"] == 800 for r in differences),
        "Unexpected output provenance",
    )

    def energies(records):
        return [x["sigma0_e8"] for x in records]

    p = compare_images(energies(composed), 100000)
    a = compare_images(energies(stored), 100000)
    return dict(
        paper_approx_mev=PAPER_MEV[m],
        stored_mev=a["full_mev"],
        component_join=p,
        stored_minus_join_mev=round(a["full_mev"] - p["full_mev"], 5),
        boundary_indices=boundaries,
        changed_outputs=differences,
    )


def run():
    profiles = json.loads((HERE / "profiles.json").read_text())
    outputs = json.loads((HERE / "outputs.json").read_text())
    audit = check_receipts(profiles, outputs)
    grids = {}
    for m in ELEMENTS:
        joined, boundaries = join(m, outputs)
        label = m + ("/stitched" if boundaries else "/single")
        grids[m] = comparison(boundaries, profiles[label], joined)
    all_hops = ordering(profiles, {"Li4+x": 5, "Li5+x": 7})
    used = ordering(profiles, PAPER_HOPS)
    paths = {k: compare_images(r["energy_uev"]) for k, r in profiles.items()}
    physical = {m: reconcile(m, outputs) for m in ELEMENTS}
    check(all(d["missed_minimum_mev"] == 0 for d in paths.values()), "Minimum sensitivity")
    check(
        sum(r["missed_maximum_mev"] > 0 for k, r in paths.items() if "/hop" in k) == 6,
        "Peak sensitivity",
    )
    check(
        sum(len(v["reversed"]) for v in all_hops.values()) == 5
        and sum(len(v["reversed"]) for v in used.values()) == 4,
        "Order sensitivity",
    )
    check(
        [r["component_join"]["full_mev"] for r in physical.values()]
        == [343.34331, 216.63822, 455.5736],
        "Reassembled ranges",
    )
    check(physical["Li4+x"]["stored_minus_join_mev"] == 30.91526, "Li4 alternate endpoints")
    check(
        audit["numbered_images"] == 119 and audit["unique_compressed_outputs"] == 67,
        "Unexpected source duplication",
    )
    main = grids["Li4+x"]["boundaries_and_centers"]["component_join"]
    for name, expected in (
        ("segmented", (30.55772, 44.094967, 50.900285)),
        ("uniform", (0, 57.602667, 43.873521)),
    ):
        check(
            tuple(
                main[name][k]
                for k in ("range_loss_mev", "omitted_mae_mev", "common_omitted_mae_mev")
            )
            == expected,
            "Grid comparison",
        )
    for name in ("Li5+x", "Li7-x"):
        baseline = grids[name]["boundaries_and_centers"]["component_join"]
        check(baseline["segmented"] == baseline["uniform"], "Control grid changed")
    return dict(
        passed=True,
        coverage=audit,
        reference=physical,
        all_hops=all_hops,
        equal_budget=grids,
        paper_hops=used,
        profiles=paths,
    )


if __name__ == "__main__":
    print(json.dumps(run(), indent=2, sort_keys=True, allow_nan=False))
