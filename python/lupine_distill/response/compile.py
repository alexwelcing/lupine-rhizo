"""Turn raw records into the one file the app reads.

    python -m response.compile --dft REF --models OWN --literature data/response --out atlas.json

Keeps the numbers and the reasons; computes no verdict a reader could not repeat from the file.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import numpy as np

from .compare import settled
from .crystals import METALS, MOMENT, crystal
from .models import MODELS, newest_first, older
from .properties import PROPERTIES

NAMES = dict(Al="Aluminium", Cu="Copper", Ni="Nickel", Ag="Silver", Au="Gold", Pt="Platinum", Pd="Palladium", Pb="Lead",
             Fe="Iron", Cr="Chromium", Mo="Molybdenum", W="Tungsten", V="Vanadium", Nb="Niobium", Ta="Tantalum",
             Ti="Titanium", Si="Silicon", MgO="Magnesium oxide")
STATE = dict(Fe="fm", Ni="fm", Cr="afm")
ELASTIC = ("C11", "C12", "C44", "C13", "C33")
LEVELS = [("experiment", "Experiment near 0 K"), ("PBE", "PBE"), ("r2SCAN", "r²SCAN")]
# "dense" halves the electronic smearing on a mesh fine enough for it. "sharp" halved it on the old mesh, which is
# too coarse for that, so its numbers are kept on file but never used.
FINEST = ("dense", "finer", "fine", "coarse")


def rnd(x, n=4):
    if x is None or isinstance(x, (str, bool)):
        return x
    if isinstance(x, dict):
        return {k: rnd(v, n) for k, v in x.items()}
    if isinstance(x, (list, tuple, np.ndarray)):
        return [rnd(v, n) for v in x]
    return float(f"{float(x):.{n}g}")


class Literature:
    def __init__(self, folder: Path):
        self.elastic = json.loads((folder / "literature_elastic.json").read_text())
        other = folder / "literature_phonon_lattice.json"
        self.other = json.loads(other.read_text()) if other.is_file() else []

        self.all_electron = {r["material"]: r for r in json.loads((folder / "all_electron_pbe.json").read_text())["rows"]}
        self.chromium = json.loads((folder / "all_electron_chromium.json").read_text())["rows"]
        shear = folder / "all_electron_shear.json"
        self.shear = {r["material"]: r["stiffness_gpa"] for r in json.loads(shear.read_text())["rows"]} if shear.is_file() else {}

    def stiffness(self, material, level):
        """Every published set at this level, as {component: value} dictionaries."""
        out = []
        for r in self.elastic:
            if r["material"] != material or r.get("C11") is None or r.get("C44") is None:
                continue
            method = r["method"].lower()
            if level == "experiment":
                t = r["temperature_K"]
                if "experiment" not in method or (t is not None and t > 10):
                    continue
            elif "dft" not in method or r["functional"] != level or "unstated" in method or "quoted" in method:
                continue
            state = (str(r.get("magnetic_state") or "") + " " + str(r.get("note") or "")).lower()
            if material == "Cr" and level != "experiment" and (r.get("magnetic_state") != "AFM"):
                continue
            out.append(({c: r[c] for c in ELASTIC if r.get(c) is not None}, r["source_title"], r["url"]))
        return out

    def bulk(self, material, level):
        out = [r["B"] for r in self.elastic if r["material"] == material and r.get("B") and r["functional"] == level]
        out += [(s["C11"] + 2 * s["C12"]) / 3 for s, _, _ in self.stiffness(material, level) if "C13" not in s]
        return out

    def size(self, material, xc) -> list[float]:
        """Published rest volumes per atom of a cubic crystal in one functional; all-electron ones win."""
        if xc == "PBE" and material == "Cr":
            return [self.chromium[-1]["volume"]]  # the published all-electron one is for the non-magnetic crystal
        if xc == "PBE" and material in self.all_electron:
            return [self.all_electron[material]["V"]]
        per = dict(fcc=4, bcc=2, diamond=8, rocksalt=8).get(structure_of(material))
        return [r["value"] ** 3 / per for r in self.values(material, xc, "a")] if per else []

    def values(self, material, level, quantity):
        rows = [r for r in self.other if r["material"] == material and r["quantity"] == quantity and r["value"] is not None
                and not r.get("set_aside")]
        if level == "experiment":
            return [r for r in rows if r["kind"] == "experiment"]
        return [r for r in rows if r["kind"] == "DFT" and r["functional"] == level]


def middle(rows: list[dict]) -> tuple[dict, dict]:
    keys = [k for k in rows[0] if all(k in r for r in rows)]
    mid = {k: float(np.median([r[k] for r in rows])) for k in keys}
    half = {k: float(np.ptp([r[k] for r in rows]) / 2) for k in keys}
    return mid, half


def measured(folder: Path, material: str, needs: str):
    """The settings run for one crystal, best first."""
    state = STATE.get(material, "none")
    tag = "-zb" if needs == "cell@zb" else ""
    out = {}
    for xc in ("PBE", "r2SCAN"):
        rows = []
        for level in FINEST:
            path = folder / f"{material}-{state}{tag}-{xc}-{level}.json"
            if path.is_file():
                rows.append((level, json.loads(path.read_text())))
        if rows:
            out[xc] = rows
    return out


# How far PBE's step from a coarse mesh to the finest one may miss r2SCAN's own, as a share of the step.
# Niobium, run on the fine mesh in both, missed by 8%. Silver and gold missed by more than half, and which of the two
# estimates is off there is not known, so the larger share is kept.
TRANSFER = 2 / 3


def finer_mesh(record, level, pbe):
    """An r2SCAN stiffness moved by what the same change of mesh and smearing did in PBE."""
    start = next((r for name, r in pbe if name == level), None)
    if start is None or pbe[0][0] == level:
        return None
    step = np.array(pbe[0][1]["stiffness_gpa"]) - np.array(start["stiffness_gpa"])
    return dict(record, stiffness_gpa=(np.array(record["stiffness_gpa"]) + step).tolist())


def rivals(folder, material, xc):
    state = "fm" if material in ("Fe", "Ni") else "none"
    for level in FINEST:
        path = folder / f"{material}-{state}-rival-{xc}-{level}.json"
        if path.is_file():
            yield level, json.loads(path.read_text())


def face(prop, structure, record, values) -> dict:
    """The one number a cell is coloured by, and the directional curve behind it when there is one."""
    if prop.profile:
        curve = prop.profile(record, structure)
        return dict(profile=curve, headline=None if curve is None else float(np.mean(curve)),
                    grid=np.array(record["stiffness_gpa"]).ravel().round(2).tolist())
    return dict(headline=float(np.mean(list(values.values()))))


def structure_of(m):
    return dict(Ti="hcp", Si="diamond", MgO="rocksalt").get(m) or (
        "fcc" if m in ("Al", "Cu", "Ni", "Ag", "Au", "Pt", "Pd", "Pb") else "bcc")


def pose(record):
    from ase import Atoms

    return Atoms(record["symbols"], cell=record["cell"], scaled_positions=record["scaled"], pbc=True)


def stable(c) -> bool:
    w = np.array([1, 1, 1, 2**.5, 2**.5, 2**.5])
    return bool(np.linalg.eigvalsh(np.array(c) * np.outer(w, w)).min() > 0)


def with_rival(record, rival):
    """A property that compares two shapes reads both records at once."""
    return dict(record, rival=dict(energy=rival["energy"], symbols=rival["symbols"], state=rival.get("state", {})))


def finer_grid(record, path):
    """The same two energies on a finer real-space grid, where they were run on one."""
    if not path.is_file():
        return record
    pair = json.loads(path.read_text())
    moved = {k: pair[k]["energy"] - pair[k]["before"] for k in ("own", "rival")}
    return dict(record, energy=pair["own"]["energy"], rival=dict(record["rival"], energy=pair["rival"]["energy"]), on_grid=True,
                grid_error=1000 * abs(moved["rival"] / len(record["rival"]["symbols"]) - moved["own"] / len(record["symbols"])))


def reference(prop, material, needs, dft, lit, cohort):
    out = {}
    if prop.key == "stiffness":
        rows = lit.stiffness(material, "experiment")
        if rows:
            mid, half = middle([r[0] for r in rows])
            zero = {k: 0.02 * abs(v) for k, v in mid.items()}  # vibration at 0 K moves constants by about this much
            spread = {k: max(half[k], zero[k]) for k in mid}
            bad = [k for k in mid if spread[k] > max(0.10 * abs(mid[k]), prop.floor)]
            out["experiment"] = dict(values=mid, spread=spread, settled=not bad, source=rows[0][1],
                                     note="measurements disagree on " + ", ".join(bad) if bad else f"{len(rows)} measurement{'s' * (len(rows) > 1)}")
    elif prop.key == "bulk":
        rows = lit.stiffness(material, "experiment")
        if rows:
            vals = []
            for s, _, _ in rows:
                if "C13" in s:
                    c = np.zeros((3, 3))
                    c[:2, :2] = [[s["C11"], s["C12"]], [s["C12"], s["C11"]]]
                    c[2, :2] = c[:2, 2] = s["C13"]
                    c[2, 2] = s["C33"]
                    vals.append(1 / np.linalg.inv(c).sum())
                else:
                    vals.append((s["C11"] + 2 * s["C12"]) / 3)
            v = float(np.median(vals))
            sp = max(float(np.ptp(vals) / 2), 0.02 * v)
            out["experiment"] = dict(values={"B": v}, spread={"B": sp}, settled=sp < 0.1 * v, source=rows[0][1], note="from the measured stiffness")
    elif prop.key == "volume":
        a, c = lit.values(material, "experiment", "a"), lit.values(material, "experiment", "c")
        a = [r for r in a if r["zero_point_removed"]] or [r for r in a if (r["temperature_K"] or 0) < 30] or a
        if a and (material != "Ti" or c):
            v = float(np.median([r["value"] for r in a]))
            n = len(crystal(material))
            unit = dict(Al=4, Cu=4, Ni=4, Ag=4, Au=4, Pt=4, Pd=4, Pb=4, Si=8, MgO=8).get(material, 2)
            vol = v**3 / unit if material != "Ti" else v * v * np.median([r["value"] for r in c]) * 3**.5 / 2 / n
            cold = a[0]["zero_point_removed"] or (a[0]["temperature_K"] or 300) < 30
            out["experiment"] = dict(values={"V": float(vol)}, spread={"V": float(vol) * (0.004 if cold else 0.012)}, settled=True,
                                     source=a[0]["source_title"], note="zero-point expansion removed" if a[0]["zero_point_removed"] else f"measured at {a[0]['temperature_K']} K")
    elif prop.key == "phonon":
        want = {"T": "phonon_X_T", "L": "phonon_X_L", "ω": "phonon_H"}
        if material == "Si":
            want = {"ω": "phonon_G_opt"}
        elif material == "MgO":
            want = {"ω": "phonon_G_TO"}
        elif material == "Ti":
            want = {"T": "phonon_G_E2g", "L": "phonon_G_B1g"}  # basal planes sliding, and moving apart
        vals, spread, src = {}, {}, None
        for name, q in want.items():
            r = lit.values(material, "experiment", q)
            if r:
                x = [t["value"] for t in r]
                vals[name], spread[name], src = float(np.median(x)), max(float(np.ptp(x) / 2), 0.02 * abs(np.median(x))), r[0]["source_title"]
        if vals:
            out["experiment"] = dict(values=vals, spread=spread, settled=True, source=src, note="neutron or light scattering")

    mesh_shift, headline_shift = {}, 0.0
    for xc, rows in measured(dft, material, needs).items():
        if needs == "cell+rival":
            # Only meshes at which both shapes were run, so that the two energies share their settings.
            other = {name: rival for name, rival in rivals(dft, material, xc)}
            same = lambda a, b: all(a["config"][k] == b["config"][k] for k in ("pseudo", "ecut", "degauss"))  # noqa: E731
            rows = [(name, with_rival(r, other[name])) for name, r in rows if name in other and same(r, other[name])]
            rows = [(name, finer_grid(r, dft / f"{material}-{STATE.get(material, 'none')}-pair-{xc}-{name}.json")) for name, r in rows]
            if not rows:
                continue
        level, best = rows[0]
        carried = None
        if xc == "PBE":
            pbe = rows
        elif needs == "cell" and prop.key != "volume" and level != "dense":
            carried = finer_mesh(best, level, pbe)
            best = carried or best
        value = prop.read(pose(best), best)
        spread = None
        if carried:
            raw = prop.read(pose(rows[0][1]), rows[0][1])
            spread = {k: TRANSFER * abs(value[k] - raw[k]) for k in value}
        elif len(rows) > 1:
            other = prop.read(pose(rows[1][1]), rows[1][1])
            # Smearing errors fall at least with its square, so halving it leaves at most a third of the change.
            left = 1 / 3 if level == "dense" else 1.0
            spread = {k: abs(value[k] - other.get(k, np.nan)) * left for k in value}
            start = next((r for name, r in rows if name == "coarse"), None)
            twin = finer_mesh(start, "coarse", pbe) if xc == "r2SCAN" and level == "dense" and start and needs == "cell" and prop.key != "volume" else None
            if twin:
                # One sharp mesh can be off by accident (gold's first was, by 4 GPa), so it must agree with PBE's step.
                twin = prop.read(pose(twin), twin)
                spread = {k: max(v, abs(value[k] - twin[k])) for k, v in spread.items()}
            if xc == "PBE" and rows[-1][0] == "coarse":
                # What a crystal run only on the coarse mesh may still be off by.
                first = prop.read(pose(rows[-1][1]), rows[-1][1])
                mesh_shift = {k: abs(value[k] - first.get(k, np.nan)) / max(abs(value[k]), 1e-9) for k in value}
                a0, a1 = (face(prop, structure_of(material), r, v)["headline"] for r, v in ((rows[-1][1], first), (best, value)))
                headline_shift = abs(a0 / a1 - 1) if a0 and a1 else 0.0
        elif xc == "r2SCAN" and mesh_shift:
            # Mesh error comes from the shape of the Fermi surface, which the two functionals nearly share.
            spread = {k: mesh_shift.get(k, np.nan) * abs(v) for k, v in value.items()}
        if spread is not None and "grid_error" in best:  # what the finer real-space grid changed bounds what a still finer one would
            spread = {k: float(np.hypot(v, best["grid_error"])) for k, v in spread.items()}
        second = dft / f"{material}-{STATE.get(material, 'none')}-second-{xc}-coarse.json"
        if needs == "cell" and spread is not None and second.is_file():
            # The same calculation with another family of pseudopotentials.
            again = json.loads(second.read_text())
            again = prop.read(pose(again), again)
            spread = {k: max(v, abs(again[k] - value[k])) for k, v in spread.items()}
        checked = lit.shear.get(material) if xc == "PBE" and prop.key == "stiffness" else None
        if checked:
            # The two codes' gap in C' and C44 is an error of the pseudopotential; the bulk part is checked separately.
            gap = {k: abs(checked["espresso"][k] - checked["elk"][k]) for k in ("C'", "C44")}
            gap = {"C11": gap["C'"] * 4 / 3, "C12": gap["C'"] * 2 / 3, "C44": gap["C44"]}
            spread = None if spread is None else {k: max(v, gap[k]) for k, v in spread.items()}
        published = [s for s, _, _ in lit.stiffness(material, xc)] if prop.key == "stiffness" else []
        if xc == "PBE" and material in lit.all_electron and structure_of(material) != "hcp":
            # A printed set whose own bulk modulus misses the all-electron one by a tenth cannot judge ours.
            b = lit.all_electron[material]["B"]
            published = [p for p in published if abs((p["C11"] + 2 * p["C12"]) / 3 / b - 1) < 0.1]
        if prop.key == "bulk":
            published = [{"B": b} for b in lit.bulk(material, xc)]
        exact = lit.all_electron.get(material) if xc == "PBE" and prop.key in ("bulk", "volume") else None
        if exact:
            published.append({k: exact[k] for k in value})
        reasons, ok = [], True
        for k, v in value.items():
            good, why = settled(v, None if spread is None else spread[k], [p[k] for p in published if k in p], prop.floor, prop.tolerance)
            if not good:
                ok = False
                reasons.append(f"{k}: {why}")
        sizes = lit.size(material, xc)
        mine = rows[0][1]["volume"] / len(rows[0][1]["symbols"])
        off = min((mine / v - 1 for v in sizes), key=abs) if sizes else 0.0
        if abs(off) > 0.02:
            ok = False
            reasons.insert(0, f"the crystal rests {abs(off):.0%} too {'large' if off > 0 else 'small'} against published {xc.replace('r2', 'r²')} work, so its potential is not good enough here")
        elif not sizes and len(theirs := [v / mine - 1 for v in cohort.get((material, xc), [])]) > 2:
            # Nothing published to hold the size against. The networks were trained on another code's runs of this functional:
            # one can be wrong, but all of them wrong to the same side, typically by more than 2%, points at our potential.
            if (min(theirs) > 0 or max(theirs) < 0) and abs(np.median(theirs)) > 0.02:
                ok = False
                low, high = sorted((abs(min(theirs)), abs(max(theirs))))
                reasons.insert(0, f"all {len(theirs)} models trained on {xc.replace('r2', 'r²')} rest {low:.1%} to {high:.1%} "
                                  f"{'larger' if min(theirs) > 0 else 'smaller'} than this, and no published size decides who is right")
        if prop.key == "stiffness" and xc == "r2SCAN" and (known := lit.bulk(material, xc)):
            b = 1 / np.linalg.inv(np.array(best["stiffness_gpa"])[:3, :3]).sum()
            if not min(known) * 0.9 < b < max(known) * 1.1:
                ok = False
                reasons.insert(0, f"its bulk modulus is {b:.0f} GPa against {min(known):.0f} published")
        if prop.key == "phonon" and xc != "PBE" and len(rows) == 1:
            # One mesh, and its error borrowed from PBE: enough for a small correction, never for a crystal that falls apart.
            others = [out[k]["values"] for k in ("experiment", "PBE") if k in out]
            if falls := [k for k, v in value.items() if v < 0 and others and all(o.get(k, -1) > 0 for o in others)]:
                ok = False
                reasons.insert(0, f"{', '.join(falls)} comes out unstable, though the crystal is stable in experiment and in PBE; "
                                  "that needs a finer mesh of its own")
        if xc == "r2SCAN" and prop.key != "volume" and (len(best["symbols"]) > 1 or "rival" in best) and not (best.get("on_grid") or "fft" in best["config"]):
            ok = False
            reasons.insert(0, "r²SCAN energies move with the real-space grid, and here it was too coarse" if "rival" in best else
                           "r²SCAN feels the real-space grid, and here an atom sat between its points")
        moment = best["state"].get("absolute_moment")
        if material == "Cr" and xc == "r2SCAN":
            ok = False
            per = moment / len(best["symbols"]) if moment else None
            reasons.insert(0, "r²SCAN over-magnetises chromium" + (f" ({per:.1f} µB per atom; about 0.5 measured)" if per else ""))
        if prop.key == "packing" and material == "Fe":
            ok = False
            reasons = ["fcc iron has several magnetic states close in energy and only the ferromagnetic one was run, so its lowest energy is not known"]
        if material == "Cr" and xc == "PBE" and prop.key != "packing":
            ok = False
            reasons = ["the shears are firm (C′ about 185, C44 about 100 GPa in every code), but the bulk modulus runs from 140 to 186 GPa "
                       "between codes and meshes, because chromium's moment grows as it expands"]
        if carried:
            borrowed = "; the step to a finer mesh is PBE's"
        elif xc == "r2SCAN" and len(rows) == 1 and mesh_shift:
            borrowed = "; mesh error taken from PBE"
        else:
            borrowed = ""
        out[xc] = dict(values=value, spread=spread or {}, settled=ok, source=f"Quantum ESPRESSO, {dict(sg15='SG15', dojo='PseudoDojo')[best['config']['pseudo']]} potentials, {'×'.join(map(str, best['config']['grid']))} mesh",
                       note="; ".join(reasons) if reasons else ("agrees with all-electron codes" if exact else "agrees with published values" if published else "converged; nothing published to compare") + borrowed)
        if checked:
            out[xc]["note"] += f"; an all-electron code moves C44 by {gap['C44']:.1f} GPa and C11 by {gap['C11']:.1f}"
        out[xc].update(face(prop, structure_of(material), best, value))
        if checked and out[xc]["headline"]:
            shifted = np.array(best["stiffness_gpa"])
            d, e = (checked["elk"][k] - checked["espresso"][k] for k in ("C'", "C44"))
            shifted[:3, :3] += np.where(np.eye(3) > 0, 4 * d / 3, -2 * d / 3)
            shifted[3:, 3:] += e * np.eye(3)
            moved = face(prop, structure_of(material), dict(stiffness_gpa=shifted), value)["headline"]
            codes = abs(moved - out[xc]["headline"]) if moved else 0.0
        else:
            codes = 0.0
        if carried and out[xc]["headline"]:
            before = face(prop, structure_of(material), rows[0][1], raw)["headline"]
            out[xc]["headline_spread"] = TRANSFER * abs(out[xc]["headline"] - before) if before else 0.0
        elif len(rows) > 1 and out[xc]["headline"]:
            mesh = abs(out[xc]["headline"] - face(prop, structure_of(material), rows[1][1], other)["headline"]) * left
            out[xc]["headline_spread"] = max(mesh, codes)
        elif out[xc]["headline"] and borrowed:
            out[xc]["headline_spread"] = headline_shift * out[xc]["headline"]
    if material == "Cr" and "r2SCAN" not in out:
        out["r2SCAN"] = dict(values={}, settled=False, source="Quantum ESPRESSO, SG15 potentials", note=(
            "at one and the same size r²SCAN chromium lands either in a non-magnetic state or in one with 2.5 µB per atom "
            "(about 0.5 measured), so it has no single rest shape to measure from"))
    if "experiment" in out:
        e = out["experiment"]
        e.update(face(prop, structure_of(material), dict(stiffness_gpa=tensor(e["values"])) if prop.key == "stiffness" else None, e["values"]))
        share = [e["spread"][k] / abs(v) for k, v in e["values"].items() if v]
        e["headline_spread"] = abs(e["headline"]) * float(np.mean(share))
    return out


def model_sizes(folder: Path) -> dict:
    """Rest volume per atom of every model, by crystal and training functional."""
    out = {}
    for key, model in MODELS.items():
        path = folder / f"{key}-fp{model.bits}.json"
        if path.is_file():
            for m, row in json.loads(path.read_text()).items():
                if "own" in row and "@" not in m:
                    out.setdefault((m, model.functional), []).append(row["own"]["volume"] / len(row["own"]["symbols"]))
    return out


def tensor(v: dict):
    c = np.zeros((6, 6))
    c[0, 0] = c[1, 1] = v["C11"]
    c[0, 1] = c[1, 0] = v["C12"]
    c13 = v.get("C13", v["C12"])
    c[0, 2] = c[2, 0] = c[1, 2] = c[2, 1] = c13
    c[2, 2] = v.get("C33", v["C11"])
    c[3, 3] = c[4, 4] = v["C44"]
    c[5, 5] = (v["C11"] - v["C12"]) / 2 if "C13" in v else v["C44"]
    return c.tolist()


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--dft", type=Path, required=True)
    p.add_argument("--models", type=Path, required=True)
    p.add_argument("--literature", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    a = p.parse_args()
    lit = Literature(a.literature)
    materials = METALS + ["Ti", "Si", "MgO"]
    cohort = model_sizes(a.models)
    atlas = dict(format="dev.lupine.response-atlas/v1",
                 levels=[dict(key=k, label=v) for k, v in LEVELS],
                 properties=[{k: getattr(q, k) for k in ("key", "label", "unit", "kind", "high", "low", "floor", "near", "flip")} for q in PROPERTIES],
                 materials=[], models=[], references={}, predictions={})
    for m in materials:
        at = crystal(m)
        kind = structure_of(m)
        atlas["materials"].append(dict(key=m, label=NAMES[m], structure=kind, metal=m not in ("Si", "MgO"), magnetic=m in MOMENT, atoms=len(at)))
        atlas["references"][m] = {}
        for q in PROPERTIES:
            needs = "cell" if q.needs == "cell@zb" and m not in METALS else q.needs
            atlas["references"][m][q.key] = rnd(reference(q, m, needs, a.dft, lit, cohort))
    measured = [m for m in newest_first() if (a.models / f"{m.key}-fp{m.bits}.json").is_file()]
    for model in measured:
        key = model.key
        path = a.models / f"{key}-fp{model.bits}.json"
        rows = json.loads(path.read_text())
        single = a.models / f"{key}-fp32.json"
        single = json.loads(single.read_text()) if single.is_file() and model.bits == 64 else {}
        atlas["models"].append(dict(key=key, label=model.label, functional=model.functional, data=model.data, dtype=rows["_model"]["dtype"], bits=model.bits,
                                   checkpoint=model.checkpoint + (f" · {model.task}" if model.task else ""), released=model.released,
                                   licence=model.licence, note=model.note, older=older(model, measured)))
        mine = atlas["predictions"][key] = {}
        for m in materials:
            mine[m] = {}
            for q in PROPERTIES:
                tag = f"{m}@zb" if q.needs == "cell@zb" and m in METALS else m
                r = rows.get(tag, {})
                if q.needs == "cell+rival":
                    if m in ("Si", "MgO"):
                        mine[m][q.key] = dict(missing="only metals have a rival packing here")
                        continue
                    other = rows.get(f"{m}@rival", {})
                    if "own" not in r or "own" not in other:
                        mine[m][q.key] = dict(missing=r.get("error") or other.get("error", "not run"))
                        continue
                    # Each packing at its own rest size: there is no separate "wrong size" part to split off.
                    r = {k: with_rival(r[k], other["own"]) for k in ("own",)}
                if "own" not in r:
                    mine[m][q.key] = dict(missing=r.get("error", "not run"))
                    continue
                cell = {}
                for level in ("own", "PBE", "r2SCAN"):
                    if level in r:
                        values = q.read(pose(r[level]), r[level])
                        cell[level] = dict(values=values, **face(q, structure_of(m), r[level], values))
                s = single.get(tag, {}).get("own")
                if s and q.needs == "cell+rival":
                    second = single.get(f"{m}@rival", {}).get("own")
                    s = with_rival(s, second) if second else None
                if s:
                    v = q.read(pose(s), s)
                    cell["fp32"] = {k: v[k] - cell["own"]["values"][k] for k in v if k in cell["own"]["values"]}
                if q.key == "stiffness":
                    cell["stable"] = stable(r["own"]["stiffness_gpa"])
                    err = np.array(r["own"]["step_error_gpa"])
                    cell["step"] = {k: float(err[int(k[1]) - 1, int(k[2]) - 1]) for k in cell["own"]["values"]}
                mine[m][q.key] = rnd(cell)
    a.out.write_text(json.dumps(atlas, ensure_ascii=False, separators=(",", ":")) + "\n")
    for q in PROPERTIES:
        for level, _ in LEVELS:
            bad = [m for m in materials if level in atlas["references"][m][q.key] and not atlas["references"][m][q.key][level]["settled"]]
            none = [m for m in materials if level not in atlas["references"][m][q.key]]
            print(f"{q.key:10s} {level:11s} unsettled {bad} missing {none}")


if __name__ == "__main__":
    main()
