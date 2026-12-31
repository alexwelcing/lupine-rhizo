"""Two-pass extraction from the pinned LiTraj source. Never load a reserved parent trajectory."""

import argparse
import csv
import json
import re
import sys
from hashlib import sha256
from io import StringIO
from itertools import product
from pathlib import Path
from zipfile import ZipFile

import numpy as np

DIGEST = "b7a99d89337902e9e1da319f57547170fdb132bf15bf6ffef03a0140e2207d7f"
LOCKS = {
    "z1_nebdft2k_barriers.lock.json": "192fe54a5579cc421f6644d5d76fb442c6dfb985f014dc4741549e29052efb68",
    "z1-sign-skew-replication-panel.lock.json": "1fe44e3ebf19a3af29621ccfcb02e5f5352745f63e53fc30113b340cabfbf770",
    "z1r5_correction_train.lock.json": "4099f4fcee6418988a250c2a9892d3bc16015f53e21eb47a6bf70bb62e05cc2f",
}
SIGMA, CUT = 0.7, 6.0
ROOT = Path(__file__).resolve().parent


def require(ok, message):
    if not ok:
        raise ValueError(message)


def dump(path, obj):
    with path.open("x") as stream:
        print(json.dumps(obj, sort_keys=True, separators=(",", ":"), allow_nan=False), file=stream)


def forbidden(folder):
    excluded = {}
    for name, digest in LOCKS.items():
        raw = (folder / name).read_bytes()
        require(sha256(raw).hexdigest() == digest, name)
        ids = sorted(set(re.findall(r"mp-\d+", raw.decode())))
        require(
            set(ids) == {row["material_id"] for row in json.loads(raw)["paths"]}, "Lock coverage"
        )
        excluded[name] = ids
    return excluded


def inventory(z, folder, stage):
    excluded = forbidden(folder)
    rows = csv.DictReader(StringIO(z.read("nebDFT2k/nebDFT2k_index.csv").decode()))
    reserved = {m for values in excluded.values() for m in values}
    parents = {}
    available = {}
    for row in rows:
        m, edge = row["material_id"], row["edge_id"]
        require(edge.startswith(m + "_") and edge not in available, "Edge integrity")
        # The archive CSV combines labels with identifiers. In the replay, explicitly
        # discard unused index labels before retaining a row or loading coordinates.
        if m in reserved or (row["_split"] == "test") != (stage == "test"):
            del row["em_dft"]
        available[edge] = row
        parent = parents.setdefault(m, dict(split=row["_split"], system=row["chemsys"], edges=[]))
        require(
            (parent["split"], parent["system"]) == (row["_split"], row["chemsys"]),
            "Parent isolation",
        )
        parent["edges"].append(edge)
    for parent in parents.values():
        parent["edges"].sort()
    require(reserved <= parents.keys(), "Unknown parent")
    schedule = sorted(p["edges"][0] for m, p in parents.items() if m not in reserved)
    return dict(parents=parents, excluded=excluded), [available[k] for k in schedule]


def trajectory(z, edge, kind):
    from ase.io import read

    raw = z.read(f"nebDFT2k/{edge}_{kind}.xyz")
    return read(StringIO(raw.decode()), index=":", format="extxyz")


def mic(dx, cell):
    f = dx @ np.linalg.inv(cell)
    f -= np.rint(f)
    s = np.linalg.svd(cell, compute_uv=False)[-1]
    for n in range(1, 11):
        shift = np.array(list(product(range(-n, n + 1), repeat=3)))
        d = np.linalg.norm((f[:, None, :] + shift) @ cell, axis=2).min(axis=1)
        if d.max() < (n + 0.5) * s:
            return d
    raise ValueError("MIC search not certified")


def fields(cell, host, is_li, path):
    # Reciprocal components at the first origin, then phase updates for the path.
    inv = np.linalg.inv(cell)
    limits = np.ceil(np.linalg.norm(cell, axis=1) * CUT / (2 * np.pi)).astype(int)
    k = np.array(list(product(*(range(-m, m + 1) for m in limits))))
    k = k[k[np.arange(len(k)), np.argmax(k != 0, axis=1)] > 0]
    wave = 2 * np.pi * k @ inv.T
    wave = wave[np.linalg.norm(wave, axis=1) <= CUT]
    phases = np.exp(1j * (path - path[0]) @ wave.T)
    phases *= np.exp(-0.5 * SIGMA**2 * (wave**2).sum(axis=1))
    arg = (host - path[0]) @ wave.T
    a = np.cos(arg) - 1j * np.sin(arg)
    coeff = np.stack([a[is_li].sum(axis=0), a.sum(axis=0)])
    fourier = (np.array([is_li.sum(), len(host)]) + 2 * (phases @ coeff.T).real) / abs(
        np.linalg.det(cell)
    )

    # Direct periodic sum has an independent cutoff at ten Gaussian widths.
    radius = 10 * SIGMA
    spans = np.ceil(0.5 + radius * np.linalg.norm(inv, axis=0)).astype(int)
    shifts = np.array(list(product(*(range(-n, n + 1) for n in spans))))
    direct, dist = [], []
    for x in path:
        f = (host - x) @ inv
        f -= np.rint(f)
        d2 = (((f[:, None] + shifts) @ cell) ** 2).sum(axis=2)
        weight = np.where(d2 <= radius**2, np.exp(-d2 / (2 * SIGMA**2)), 0.0).sum(axis=1)
        direct.append([weight[is_li].sum(), weight.sum()])
        d = mic(host - x, cell)
        dist.append([d[is_li].min(), d.min()])
    return np.array(dist), fourier, np.array(direct) / (2 * np.pi * SIGMA**2) ** 1.5


def features(images):
    x = images[0]
    is_li = x.numbers[1:] == 3
    require(x.numbers[0] == 3 and is_li.any(), "Missing lithium")
    cell = x.cell.array
    for a in images:
        require(
            a.pbc.all()
            and np.array_equal(x.numbers, a.numbers)
            and np.array_equal(cell, a.cell.array)
            and np.array_equal(x.positions[1:], a.positions[1:]),
            "Changed cell, labels or host",
        )
    path = np.stack([i.positions[0] for i in images])
    d, f, r = fields(cell, x.positions[1:], is_li, path)
    g = [
        mic(np.diff(path, axis=0), cell).sum(),
        mic(path[-1:] - path[0], cell)[0],
        *d.min(axis=0),
        *np.ptp(d, axis=0),
        len(images),
        is_li.mean(),
    ]

    def summary(v):
        return np.round(np.r_[v.max(axis=0), np.ptp(v, axis=0)], 10).tolist()

    return dict(
        geometry=np.round(g, 10).tolist(),
        fourier=summary(f),
        direct=summary(r),
        peak_error=round(float(abs(f - r).max()), 10),
    )


def outcome(z, row):
    images = trajectory(z, row["edge_id"], "relaxed")
    energies = np.array([a.get_potential_energy() for a in images])
    return dict(
        index_ev=float(row["em_dft"]), relative_ev=np.round(energies - energies[0], 8).tolist()
    )


def extract(archive, locks, out, stage):
    require(sha256(archive.read_bytes()).hexdigest() == DIGEST, "Archive digest")
    out.mkdir(exist_ok=True, parents=True)
    with ZipFile(archive) as z:
        catalog, selected = inventory(z, locks, stage)
        if stage == "test":
            from predict import immutable

            immutable(out)
            records = {r["edge_id"]: outcome(z, r) for r in selected if r["_split"] == "test"}
            dump(out / "test.json", records)
            return
        data, development = {}, {}
        dump(out / "inventory.json", catalog)
        for i, row in enumerate(selected):
            edge = row["edge_id"]
            entry = dict(parent=row["material_id"], split=row["_split"], bvse=float(row["em_bvse"]))
            try:
                entry.update(features(trajectory(z, edge, "init")))
            except ValueError as exc:
                entry["failed"] = str(exc)
                print(edge, "invalid initial features", exc, file=sys.stderr)
            data[edge] = entry
            if row["_split"] != "test":
                development[edge] = outcome(z, row)
            if i % 100 == 0:
                print("Processed", i, file=sys.stderr)
        dump(out / "inputs.json", data)
        dump(out / "development.json", development)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("archive", type=Path)
    p.add_argument("locks", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("stage", choices=["inputs", "test"])
    args = p.parse_args()
    extract(args.archive, args.locks, args.out, args.stage)
