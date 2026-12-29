"""FCC-ALLOY-01. Offline reconstruction with Python 3.11+ and the standard library."""
from __future__ import annotations

import argparse
import csv
import hashlib
import io
import json
import math
from collections import Counter
from collections.abc import Iterable
from decimal import Decimal as D
from itertools import chain, product
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
ARCHIVE = "6a77bb8d30d7bb72013cf95526544780df4a260d"
FREEZE = "3b2aa1495d22436215725d2b1c520ef24deae60f"
PINS = "f02622623adf3c9a205d15dab158ca5f80932d65a5c534732dd0bd8759b36b1e"
PLAN = "de9291ad28c700d8f260c68ae835ddc8b6fb27cad032d1391a3be248770f8fca"
REPORT = "data/candidates/round1/report.json"
TARGETS = "data/candidates/round1_targets.json"
FIXTURE = "data/candidates/round1_cloud/manifest.json"
REFS = "replication/alloy-lattice/references.json"
MODELS = ("chgnet", "mace-mp-small", "mace-mp-medium", "mace-mpa-0-medium")
NAMES = ("CHGNet", "MACE-MP small", "MACE-MP medium", "MACE-MPA-0 medium")
VERSIONS = {m: "chgnet 0.4.2" if m == "chgnet" else "mace-torch 0.3.16" for m in MODELS}
LABELS = {"CoNi": "CoNi", "CrCoNi": "CoCrNi", "CrFeCoNi": "CoCrFeNi", "FeNi": "FeNi"}
PATH = ("CoNi", "CrCoNi", "CrFeCoNi")
CONTRASTS = (("CoNi", "CrCoNi"), ("CrCoNi", "CrFeCoNi"),
             ("CoNi", "CrFeCoNi"), ("CoNi", "FeNi"))
CODES = ("VASP", "OpenMX", "XRD")
GUESS = "starting-guess"
NICKEL = {"Ni": "Ni_fcc", "Ni3Al": "Ni3Al_l12"}
SEED = 20260713
Site = tuple[int, int, int]


def require(ok: bool, reason: str) -> None:
    if not ok:
        raise ValueError(reason)


def unique(pairs: Iterable[tuple]) -> dict:
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate entry")
        result[key] = value
    return result


def invalid(_: str) -> None:
    raise ValueError("non-finite number")


def load(root: Path = ROOT) -> dict:
    directory = root / "replication/alloy-lattice"
    manifest = (directory / "inputs.sha256").read_bytes()
    require(hashlib.sha256(manifest).hexdigest() == PINS, "input list drift")
    require(hashlib.sha256((directory / "PROTOCOL.md").read_bytes()).hexdigest() == PLAN,
            "protocol drift")
    pins = unique(line.split("  ")[::-1] for line in manifest.decode().splitlines())
    require(len(pins) == 12, "unexpected input count")
    data = {}
    for path, digest in pins.items():
        raw = (root / path).read_bytes()
        require(hashlib.sha256(raw).hexdigest() == digest, f"input drift in {path}")
        data[path] = json.loads(raw, parse_float=D, parse_constant=invalid, object_pairs_hook=unique)
    return data


def campaign(data: dict) -> tuple[dict, dict]:
    report, targets = data[REPORT], data[TARGETS]
    p = report["parameters"]
    require(report["schema"] == "lupine.candidate_campaign.v1" and
            targets["schema"] == "lupine.campaign_targets.v1" and
            tuple(report["models"]) == MODELS and p["calculator_versions"] == VERSIONS and
            p["seed"] == SEED and p["repeat"] == 3 and
            p["ev_scan"] == {"volume_span": D("0.06"), "n_points": 11, "max_recenter": 8},
            "campaign mismatch")
    targets = unique((t["id"], t) for t in targets["candidates"] if t["group"] == "hea-fcc")
    require(set(targets) == {"hea-" + v.lower() for v in LABELS.values()}, "target panel")
    predictions = {}
    for label, formula in LABELS.items():
        key = "hea-" + formula.lower()
        t, c = targets[key], report["candidates"][key]
        for entry in (t, c):
            require(entry["formula"] == formula and entry["group"] == "hea-fcc" and
                    entry["structure_type"] == "fcc-rss" and
                    entry["composition"] == {label[i:i+2]: 1 for i in range(0, len(label), 2)},
                    "unexpected composition")
        guess = t["lattice_guess_angstrom"]
        require(c["per_model"].keys() == VERSIONS.keys(), "missing or extra prediction")
        predictions[label] = {GUESS: guess}
        for model in MODELS:
            row = c["per_model"][model]
            a = row["properties"]["a0"]
            require(row["n_atoms"] == 108 and row["n_conventional_cells"] == 27 and
                    row["a_guess_angstrom"] == guess and a.is_finite() and a > 0, "invalid FCC row")
            predictions[label][model] = a
    return predictions, targets


def references(ref: dict) -> Iterable[tuple[str, str, D, D]]:
    require(ref["schema"] == "lupine.alloy-lattice.references.v1" and
            ref["shiihara"]["rows"].keys() == LABELS.keys() and
            set(ref["laplanche"]["xrd_nm"]) == set(PATH), "reference panel")
    for code, column in (("VASP", 0), ("OpenMX", 2)):
        for label, row in ref["shiihara"]["rows"].items():
            yield code, label, row[column], row[column + 1].sqrt() + D("0.0005")
    xrd = ref["laplanche"]
    for label, nm in xrd["xrd_nm"].items():
        yield "XRD", label, 10 * nm, 10 * (nm * xrd["scatter_percent"] / 100 + D("0.0005"))


def residual(a: D, reference: D, radius: D) -> dict:
    signed = 1000 * (a - reference)
    gap = abs(signed)
    return dict(signed_mA=signed, gap_mA=gap, low_mA=max(D(0), gap - 1000 * radius),
                high_mA=gap + 1000 * radius)


def direction(x: D) -> str:
    return "up" if x > 0 else "down" if x < 0 else "tie"


def contrast(earlier: dict, later: dict) -> dict:
    delta = later["gap_mA"] - earlier["gap_mA"]
    lo = later["low_mA"] - earlier["high_mA"]
    hi = later["high_mA"] - earlier["low_mA"]
    return dict(change_mA=delta, low_mA=lo, high_mA=hi, direction=direction(delta),
                survives=lo > 0 or hi < 0)


def panel(predictions: dict, ref: dict) -> tuple[dict, dict, dict]:
    points, steps = {}, {}
    for code, label, mean, radius in references(ref):
        for model in (*MODELS, GUESS):
            a = predictions[label][model]
            points[code, model, label] = dict(reference=code, model=model, alloy=label,
                                              prediction_A=a, reference_A=mean, radius_mA=1000*radius,
                                              **residual(a, mean, radius))
    for code in CODES:
        for model in (*MODELS, GUESS):
            for start, end in CONTRASTS:
                if code == "XRD" and end == "FeNi":
                    continue
                change = contrast(points[code, model, start], points[code, model, end])
                steps[code, model, start, end] = dict(reference=code, model=model,
                                                     earlier=start, later=end, **change)
    for (code, m, p, q), step in steps.items():
        step["DFT_directions_differ"] = "" if code == "XRD" else (
            steps["VASP", m, p, q]["direction"] != steps["OpenMX", m, p, q]["direction"])
    summary = {"schema": "lupine.alloy-lattice.replay.v1", "archive": ARCHIVE, "freeze": FREEZE,
               "input_list_sha256": PINS, "calculator_versions": VERSIONS}
    summary["OpenMX_minus_VASP_mA"] = {
        label: float((row[2] - row[0]) * 1000) for label, row in ref["shiihara"]["rows"].items()
    }
    for code in CODES:
        summary[code] = {
            name: [m for m in MODELS if all(steps[code, m, p, q][metric] > 0
                                            for p, q in CONTRASTS[:2])]
            for name, metric in (("both_steps_increase", "change_mA"),
                                 ("both_positive_under_stress", "low_mA"))
        }
    summary["increase_against_both_DFT"] = [
        m for m in MODELS if all(m in summary[c]["both_steps_increase"] for c in CODES[:2])]
    return points, steps, summary


def nickel(data: dict) -> list[dict]:
    rows = []
    for model in MODELS:
        for material, stem in NICKEL.items():
            d = data[f"data/y_matrix_runs/elastic_baseline/{stem}_{model}.evidence.json"]
            src = d["source"]
            require(d["schema"] == "lupine.mlip.calc_evidence.v1" and d["material"] == material and
                    src["model_id"] == model and src["calculator_version"] == VERSIONS[model] and
                    src["backend"] == "ase" and d["provenance"]["run_label"] ==
                    "elastic-baseline-2026-07-13", "baseline identity")
            props = unique((p["name"], p) for p in d["properties"])
            for name, p in props.items():
                require(p["unit"] == ("Angstrom" if name == "a0" else "GPa") and
                        p["reference_value"] is None, "baseline unit or reference mismatch")
            v = {k: p["value"] for k, p in props.items()}
            a, c11, c12, c44, bulk = data[REFS]["ding"]["rows"][material]
            signed = 1000 * (v["a0"] - a)
            check = (c11 + 2*c12)/3 - bulk
            require(abs((v["C11"] + 2*v["C12"])/3 - v["B0_from_Cij"]) < D("0.0001"),
                    "computed bulk consistency")
            rows.append(dict(model=model, material=material, prediction_A=v["a0"], reference_A=a,
                             signed_mA=signed, gap_mA=abs(signed),
                             gap_minus_Ni_mA="" if material == "Ni" else abs(signed)-rows[-1]["gap_mA"],
                             C11_diff_GPa=v["C11"]-c11, C12_diff_GPa=v["C12"]-c12,
                             C44_diff_GPa=v["C44"]-c44, ref_B_from_C_minus_table_GPa=check,
                             model_B_from_C_minus_EOS_GPa=v["B0_from_Cij"]-v["B0"]))
    return rows


# Integer coordinates in units of half the conventional lattice parameter.
GRID = tuple(p for p in product(range(6), repeat=3) if sum(p) % 2 == 0)
OFFSETS = tuple(d for d in product((-1, 0, 1), repeat=3) if sum(x*x for x in d) == 2)


def neighbors(p: Site) -> set[Site]:
    return {tuple((x + dx) % 6 for x, dx in zip(p, d)) for d in OFFSETS}


def snap(row: dict, target: dict, index: int) -> dict[Site, str]:
    a = float(target["lattice_guess_angstrom"])
    meta = row["metadata"]
    noise = meta["perturbation"]
    require(meta["formula"] == target["formula"] and meta["structure_type"] == "fcc-rss" and
            meta["lattice_angstrom"] == target["lattice_guess_angstrom"] and
            noise["seed"] == [SEED, index] and noise["stdev_angstrom"] == D("0.05") and
            row["pbc"] == [True]*3 and len(row["positions"]) == len(row["symbols"]) == 108 and
            len(row["cell"]) == 3 and all(len(r) == 3 and
            all(abs(float(v) - (3*a if i == j else 0)) < 1e-8 for j, v in enumerate(r))
            for i, r in enumerate(row["cell"])), "bad companion cell")
    sites, displacements = {}, []
    for xyz, symbol in zip(row["positions"], row["symbols"], strict=True):
        require(len(xyz) == 3, "invalid position")
        grid = tuple(round(2*float(v)/a) for v in xyz)
        dr = math.dist(map(float, xyz), (n*a/2 for n in grid))
        site = tuple(n % 6 for n in grid)
        require(dr < 0.3 and sum(site) % 2 == 0 and site not in sites, "off-site or duplicate")
        sites[site] = symbol
        displacements.append(dr)
    species = target["composition"]
    require(Counter(sites.values()) == {s: 108//len(species) for s in species} and
            abs(max(displacements) - float(noise["max_displacement_angstrom"])) < 1e-8,
            "wrong species count or displacement")
    return sites


def census(label: str, origin: str, sites: dict[Site, str]) -> dict:
    counts = Counter(sites.values())
    require(set(sites) == set(GRID), "incomplete FCC grid")
    patterns, bonds = set(), set()
    for p, center in sites.items():
        adjacent = neighbors(p)
        require(len(adjacent) == 12 and p not in adjacent, "invalid shell")
        shell = Counter(sites[q] for q in adjacent)
        patterns.add((center, tuple(shell[s] for s in sorted(counts))))
        bonds.update((p, q) for q in adjacent if p < q)
    require(len(bonds) == 648, "wrong number of bonds")
    unlike = sum(sites[p] != sites[q] for p, q in bonds)
    baseline = 1 - sum(n*(n-1) for n in counts.values())/(108*107)
    entropy = -sum(n/108*math.log(n/108) for n in counts.values())
    return dict(alloy=label, origin=origin, species=len(counts), ideal_mix_kB_per_site=entropy,
                motifs=len(patterns), unlike=unlike, bonds=len(bonds), fraction=unlike/len(bonds),
                shuffle_expected_fraction=baseline)


def motifs(fixture: dict, targets: dict) -> list[dict]:
    meta = fixture["metadata"]
    require(fixture["schema"] == "lupine.mlip.fixture_manifest.v2" and
            meta["rss_seed"] == SEED and meta["rss_supercell"] == 3, "companion protocol")
    rows = unique((s["material_id"], s) for s in
                  fixture["row_fixtures"]["relaxation_stability"]["structures"]
                  if s["metadata"]["structure_type"] == "fcc-rss")
    require(rows.keys() == targets.keys(), "companion labels")
    grids = {}
    for label, formula in LABELS.items():
        key = "hea-" + formula.lower()
        grids[label] = snap(rows[key], targets[key], list(targets).index(key))
    require({p: ("Fe" if s == "Co" else s) for p, s in grids["CoNi"].items()} == grids["FeNi"],
            "binary relabeling failed")
    result = [census(label, "companion", sites) for label, sites in grids.items()]
    layers = {p: ("Co" if p[2] % 2 == 0 else "Ni") for p in GRID}
    result.append(census("CoNi", "L10-constructed", layers))
    return result


def table(rows: Iterable[dict]) -> str:
    buf = io.StringIO()
    rows = iter(rows)
    columns = tuple(first := next(rows))
    writer = csv.writer(buf, lineterminator="\n")
    writer.writerow(columns)
    for row in chain([first], rows):
        require(tuple(row) == columns, "inconsistent columns")
        writer.writerow(f"{x:.9f}" if isinstance(x, (D, float)) else x for x in row.values())
    return buf.getvalue()


def plot(points: dict, summary: dict) -> str:
    """Shared scale for four paired comparisons. All coordinates come from unrounded rows."""
    dark, muted = "#132c37", "#455f6b"
    colors = ("#006d65", "#994315")
    svg = ['<svg xmlns="http://www.w3.org/2000/svg" width="1080" height="922" '
           'viewBox="0 0 1080 922" role="img" aria-labelledby="title desc">',
           '<title id="title">Do lattice gaps grow with each added element?</title>',
           '<desc id="desc">Absolute gaps in milliangstroms from CoNi to CrCoNi to CrFeCoNi. '
           'Only MACE-MPA-0 medium rises twice against VASP. Only the other three models '
           'rise twice against OpenMX. Whiskers show reference sensitivity. See points.csv.</desc>',
           '<rect width="1080" height="922" fill="#fafaf6"/>',
           '<g font-family="DejaVu Sans, Arial, sans-serif">']

    def text(x, y, s, size=16, fill=dark, weight=400, anchor="start") -> None:
        svg.append(f'<text x="{x}" y="{y}" fill="{fill}" font-size="{size}" '
                   f'font-weight="{weight}" text-anchor="{anchor}">{s}</text>')

    text(34, 40, "LUPINE SCIENCE     /     FCC ALLOYS     /     01", 15, muted, 700)
    text(34, 89, "Do lattice gaps grow with each added element?", 36, dark, 700)
    text(34, 124, "Absolute difference from the DFT lattice parameter in mÅ   ·   1 mÅ = 0.001 Å", 19)
    text(34, 174, "Archived model", 18, muted, 700)
    for col, code in enumerate(CODES[:2]):
        x0 = 314 + 392*col
        color = colors[col]
        n = len(summary[code]["both_steps_increase"])
        verb = "rises" if n == 1 else "rise"
        text(x0, 174, f"{code}    ·    {n} of 4 {verb} twice", 19, color, 700)
        for i, label in enumerate(PATH):
            text(x0 + i*139, 208, label, 16, muted, 600, "middle")
        for idx, (model, name) in enumerate(zip(MODELS, NAMES)):
            y0 = 337 + 142*idx
            if not col:
                text(34, y0 - 43, name, 18, dark, 700)
            for tick in (0, 25, 50):
                y = y0 - 2*tick
                text(x0 - 32, y + 5, tick, 13, muted, 400, "end")
                svg.append(f'<path d="M{x0-24} {y}h326" stroke="#cbd6d4"/>')
            values = [points[code, model, label] for label in PATH]
            xy = [(x0 + i*139, y0 - 2*float(v["gap_mA"])) for i, v in enumerate(values)]
            coords = " ".join(f"{x},{y:.2f}" for x, y in xy)
            svg.append(f'<polyline points="{coords}" fill="none" stroke="{color}" stroke-width="2.6"/>')
            for (x, y), v in zip(xy, values):
                h, l = (y0 - 2*float(v[k]) for k in ("high_mA", "low_mA"))
                svg.append(f'<path d="M{x} {h:.2f}V{l:.2f}M{x-6} {h:.2f}h12M{x-6} {l:.2f}h12" '
                           f'stroke="{color}" stroke-width="2" fill="none"/>')
                svg.append(f'<circle cx="{x}" cy="{y:.2f}" r="4" fill="{color}"/>')
                text(x, round(h-10), f'{v["gap_mA"]:.1f}', 16, color, 700, "middle")
    text(34, 810, "No model rises twice against both references.", 24, dark, 700)
    text(34, 841, "One 108-site random cell per label vs five 60-site SQS per reference. Chemistry changes at each step.", 16)
    text(34, 867, "Whiskers vary each mean by one SQS standard deviation plus rounding. They omit model sampling.", 16)
    text(34, 899, "Lupine Science  ·  Adapted from Shiihara et al. (2022), Table 2  ·  doi.org/10.3389/fmats.2022.895626  ·  CC BY 4.0", 15, muted)
    return "\n".join(svg + ["</g>", "</svg>", ""])


def replay(data: dict) -> dict[str, str]:
    predictions, targets = campaign(data)
    points, steps, summary = panel(predictions, data[REFS])
    control = nickel(data)
    summary["elastic_quarantined"] = any(abs(r[k]) > 1 for r in control for k in
                                         ("ref_B_from_C_minus_table_GPa", "model_B_from_C_minus_EOS_GPa"))
    return {"points.csv": table(points.values()), "steps.csv": table(steps.values()),
            "nickel.csv": table(control), "motifs.csv": table(motifs(data[FIXTURE], targets)),
            "summary.json": json.dumps(summary, indent=2, ensure_ascii=False) + "\n",
            "comparison.svg": plot(points, summary)}


def verify(results: dict[str, str], directory: Path = HERE) -> None:
    for name, content in results.items():
        require((directory / name).read_bytes() == content.encode(), f"output drift in {name}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true", help="replace only the six generated outputs")
    args = parser.parse_args()
    results = replay(load())
    if args.write:
        for name, content in results.items():
            (HERE / name).write_bytes(content.encode())
    verify(results)
    print("FCC-ALLOY-01 verified the protocol, 12 pinned inputs and six replay outputs.")


if __name__ == "__main__":
    main()
