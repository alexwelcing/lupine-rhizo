"""What a property is: which nudge it answers, in what units, and which numbers symmetry leaves free.

Nothing here knows about a particular model, material or reference. Adding a property means adding
one entry: a name for each independent number and a way to read it off a measured surface.
"""
from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass

import numpy as np

from . import symmetry as sym


@dataclass(frozen=True)
class Property:
    key: str
    label: str
    unit: str
    kind: str      # "rest shape", "bending" or "difference between two shapes"
    high: str      # the word for a positive error
    low: str       # the word for a negative one
    floor: float   # errors below this many units are never called large
    needs: str     # which measurement: "cell" or "cell@zb" or "cell+rival"
    read: Callable  # (atoms, record) -> {component: value}
    profile: Callable | None = None  # the same property seen along 18 directions, when it has any
    tolerance: float = 0.10  # share of the value a reference may still move and count as settled
    near: float = 0.05  # a model this close, as a share of the reference, counts as right
    flip: str = ""  # what it means when the model's number has the opposite sign to the reference


def _stiffness(atoms, r):
    c = np.array(r["stiffness_gpa"])
    pairs = sym.independent_components(sym.representation(atoms, displacement=False))
    return {f"C{i + 1}{j + 1}": float(c[i, j]) for i, j in pairs}


def pull_stiffness(c, structure: str) -> list[float] | None:
    """Young's modulus every 10 degrees, turning from [001] through [111] to [110] (cubic) or from c to a.

    The half turn is enough: a crystal is as stiff along a direction as against it. A shape that
    falls apart under strain has no such curve.
    """
    c = np.array(c, float)
    w = sym.KELVIN_WEIGHT
    if np.linalg.eigvalsh(c * np.outer(w, w)).min() <= 0:
        return None
    s = np.linalg.inv(c * np.outer(w, w))
    side = np.array([1.0, 0, 0]) if structure in ("hcp", "tetragonal", "orthorhombic") else np.array([1.0, 1.0, 0]) / 2**0.5
    out = []
    for t in np.radians(np.arange(0, 180, 10)):
        n = np.cos(t) * np.array([0, 0, 1.0]) + np.sin(t) * side
        v = sym.kelvin_vector(np.outer(n, n))
        out.append(float(1 / (v @ s @ v)))
    return out


def _bulk(atoms, r):
    # Hydrostatic answer of the crystal: uniform pressure, so a Reuss average (equal to Voigt when cubic).
    s = np.linalg.inv(np.array(r["stiffness_gpa"]))
    return {"B": float(1 / s[:3, :3].sum())}


def _volume(atoms, r):
    return {"V": float(r["volume"] / len(r["symbols"]))}


def _phonon(atoms, r):
    f = sorted(np.array(r["frequencies_thz"], float), key=abs)[3:]  # drop the three rigid shifts
    out, groups = {}, []
    for v in sorted(f):
        if groups and abs(groups[-1][0] - v) < 0.02 * max(1.0, abs(v)):
            groups[-1].append(v)
        else:
            groups.append([v])
    names = {(2, 1): ["T", "L"], (1, 2): ["L", "T"], (3,): ["ω"], (1, 1, 1): ["ω1", "ω2", "ω3"]}
    shape = tuple(len(g) for g in groups)
    for name, g in zip(names.get(shape, [f"ω{i + 1}" for i in range(len(groups))]), groups):
        out[name] = float(np.mean(g))
    return out


def _packing(atoms, r):
    """What it costs, per atom, to stack this metal the other way. Negative means the wrong packing wins."""
    rival = r["rival"]
    return {"ΔE": 1000 * float(rival["energy"] / len(rival["symbols"]) - r["energy"] / len(r["symbols"]))}


PROPERTIES = [
    Property("stiffness", "Stiffness", "GPa", "bending", "too stiff", "too soft", 3.0, "cell", _stiffness, lambda r, structure: pull_stiffness(r["stiffness_gpa"], structure)),
    Property("bulk", "Resistance to pressure", "GPa", "bending", "too stiff", "too soft", 3.0, "cell", _bulk),
    Property("phonon", "Shortest-wave vibration", "THz", "bending", "too fast", "too slow", 0.1, "cell@zb", _phonon,
             flip="In this model the crystal is unstable: this vibration grows instead of swinging back."),
    Property("packing", "Cost of the other packing", "meV/atom", "difference between two shapes", "too high", "too low", 5.0, "cell+rival", _packing,
             flip="This model prefers the wrong crystal: the other packing comes out lower in energy."),
    Property("volume", "Size at rest", "Å³/atom", "rest shape", "too large", "too small", 0.05, "cell", _volume, tolerance=0.01, near=0.01),
]
