"""Audit both Cu7 endpoint assignments from stored positions, energies and forces."""

import argparse
from hashlib import sha256
import json
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
N, A, MASS = 7, 3.615, 63.546
COUNT = 4 * N**3 - 1
SIDE = A * N
D = np.array([1, 1, 0])
UNIT = D / np.sqrt(2.0)
STEP = 0.20
GTOL = 1e-6
DIGEST = "5e374260448eea5c26de59432d75e702c1778cc6999d2527a789e5387ce9dc9e"
ORIGIN, HOP = (0, 0, 0), tuple(D.tolist())
FCC = {i for i in np.ndindex((2 * N,) * 3) if sum(i) % 2 == 0}
STATES = ("minimum", "midpoint", "plus_start", "plus_end", "minus_start", "minus_end")


def require(ok, explanation):
    if not ok:
        raise ValueError(explanation)


def periodic(x):
    return x - SIDE * np.rint(x / SIDE)


def maximum(x):
    return float(np.linalg.norm(x, axis=-1).max())


def labels(z):
    return [tuple(row) for row in (np.rint(2 * z / A).astype(int) % (2 * N)).tolist()]


def checksum(z):
    return sha256(np.ascontiguousarray(z, dtype="<f8").tobytes()).hexdigest()


def targets(x, y):
    # For both endpoints, index 0 is the migrant. No free matching of host labels.
    hosts = labels(y[1:])
    require(set(hosts) == FCC - {ORIGIN, HOP}, "Unexpected midpoint hosts")
    require(
        maximum(periodic(y[0] - 0.25 * A * D)) < 1e-8, "Unexpected migrant midpoint"
    )
    index = {h: i + 1 for i, h in enumerate(hosts)}
    src = [HOP] + hosts
    dst = [ORIGIN] + hosts
    require(labels(x) == src, "Incorrect minimum")
    inv = [0] + [index[tuple((D - h) % (2 * N))] for h in hosts]
    mid = maximum(periodic(y + y[inv] - 0.5 * A * D))
    require(mid < 1e-8, "Midpoint fails inversion")
    # Translate the initial vacancy by a half [110] lattice vector and map its
    # occupied sites to the prescribed final labels using integer arithmetic.
    old = {u: i for i, u in enumerate(src)}
    owners = [old[tuple((q - D) % (2 * N))] for q in dst]
    partner = x[owners] + 0.5 * A * D
    require(labels(partner) == dst, "Wrong translated vacancy")
    inversion = maximum(periodic(partner - (0.5 * A * D - x[inv])))
    require(inversion < 1e-8, "Inversion and lattice translation disagree")
    return partner, mid, inversion


def displacement(z, target):
    diff = periodic(z - target)
    shift = diff.mean(axis=0)
    return maximum(diff - shift), shift


def audit(folder, source=None):
    meta = json.loads((folder / "run.json").read_text())
    require(
        meta["states"] == list(STATES)
        and meta["a_A"] == A
        and meta["n"] == N
        and meta["mass_u"] == MASS
        and meta["atoms"] == COUNT
        and meta["step_A"] == STEP
        and meta["gtol"] == GTOL
        and meta["potential_sha256"] == DIGEST,
        "Model or protocol mismatch",
    )
    record = folder / "measurements.npz"
    require(
        sha256(record.read_bytes()).hexdigest() == meta["sha256"], "Modified record"
    )
    with np.load(record, allow_pickle=False) as store:
        pos, force, energy = [store[k] for k in ("positions", "forces", "energies")]
    require(
        pos.shape == force.shape == (6, COUNT, 3)
        and energy.shape == (6,)
        and all(np.isfinite(v).all() for v in (pos, force, energy)),
        "Invalid measurements",
    )
    x, y = pos[:2]
    if source is not None:
        with np.load(source, allow_pickle=False) as a:
            require(
                np.array_equal(a["x"], x) and np.array_equal(a["y"], y),
                "Different Cu7 inputs",
            )
        reference = json.loads(source.with_suffix(".json").read_text())
        require(
            reference["symbol"] == "Cu"
            and reference["n"] == N
            and reference["atoms"] == COUNT
            and reference["mass"] == MASS
            and reference["a"] == A,
            "Incorrect source model",
        )
        for index, name in enumerate(("x", "y")):
            require(
                abs(reference[name]["energy_ev"] - energy[index]) < 1e-7
                and abs(reference[name]["force_max"] - maximum(force[index])) < 1e-8,
                "Stationary reference mismatch",
            )
    partner, mid, inv = targets(x, y)
    out = {}
    for name, sgn, i in (("plus", 1, 2), ("minus", -1, 4)):
        data = meta["relaxations"][name]
        u = sgn * UNIT
        initial = y.copy()
        initial[0] += STEP * u
        require(np.array_equal(initial, pos[i]), "Wrong initial displacement")
        z = pos[i + 1]
        end, other, vacancy = (x, partner, ORIGIN) if sgn == 1 else (partner, x, HOP)
        err, shift = displacement(z, end)
        wrong, _ = displacement(z, other)
        occupied = labels(z - shift)
        matches = set(occupied) == FCC - {vacancy} and occupied == labels(end)
        de = float(energy[i] - energy[1])
        df = float(force[i, 0] @ u)
        delta = float(energy[i + 1] - energy[0])
        fmax = maximum(force[i + 1])
        ok = (
            data["success"] is True
            and data["calls"] > 0
            and de < 0
            and df > 0
            and abs(delta) < 1e-7
            and fmax < 5e-5
            and err < 1e-4
            and wrong > 1.0
            and matches
        )
        out[name] = dict(
            met=bool(ok),
            energy_change_eV=de,
            outward_eV_per_A=df,
            endpoint_error_eV=delta,
            max_force_eV_per_A=fmax,
            max_site_error_A=err,
            other_max_error_A=wrong,
            removed_translation_A=float(np.linalg.norm(shift)),
            expected_vacancy_half_cells=vacancy,
            labels_match=matches,
        )
    refs = max(maximum(force[0]), maximum(force[1]))
    return dict(
        passed=True,
        connectivity_met=bool(
            all(d["met"] for d in out.values())
            and refs < 5e-5
            and energy[1] > energy[0]
        ),
        minimum_sha256=checksum(x),
        midpoint_sha256=checksum(y),
        midpoint_inversion_A=mid,
        partner_disagreement_A=inv,
        barrier_eV=float(energy[1] - energy[0]),
        max_reference_force_eV_per_A=refs,
        branches=out,
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", nargs="?", type=Path, default=HERE / "data")
    p.add_argument("--source", type=Path, default=HERE.parent / "Cu7.npz")
    args = p.parse_args()
    print(json.dumps(audit(args.folder, args.source), allow_nan=False, indent=2))
