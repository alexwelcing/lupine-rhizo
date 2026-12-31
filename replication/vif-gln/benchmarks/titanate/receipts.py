"""Read the last sigma->0 energy and compact diagnostics from each numbered OUTCAR."""

import argparse
import bz2
from decimal import Decimal
from hashlib import sha256
import json
from pathlib import Path
import re
import tarfile

from extract import DIGEST, URL, check, extract


def signature(rows):
    # Retain positional information at OUTCAR precision as a digest only.
    xyz = [" ".join(r.split()[:3]) for r in rows]
    check(all(len(r.split()) == 3 for r in xyz), "Missing row")
    return sha256("\n".join(xyz).encode("ascii")).hexdigest()


def observation(raw):
    text = bz2.decompress(raw).decode("latin-1")

    def parameter(name):
        tag = re.search(r"\b" + name + r"\s*=\s*([^\s;]+)", text)
        check(tag is not None, name)
        return tag[1]

    def last(tag):
        a = text.rsplit(tag, 1)
        check(len(a) == 2, tag)
        return a[-1]

    energy = Decimal(last("energy(sigma->0) =").split()[0]) * 100_000_000
    check(energy.is_finite() and energy == int(energy), "Energy precision")
    n = int(parameter("NIONS"))
    cell = last("direct lattice vectors").splitlines()[1:4]
    positions = last("POSITION ").splitlines()[2 : 2 + n]
    check(len(cell) == 3 and len(positions) == n, "Structure shape")
    return dict(
        sigma0_e8=int(energy),
        nsw=int(parameter("NSW")),
        sites=n,
        cell_sha256=signature(cell),
        xyz_sha256=signature(positions),
        relaxation_stop="reached required accuracy" in text,
        scf_stop="aborting loop because EDIFF is reached" in text.rsplit("Iteration", 1)[-1],
        outcar_sha256=sha256(raw).hexdigest(),
    )


def receipts(path):
    tables = extract(path)
    expected = {
        d["source"][:-7] + f"{i:02d}/OUTCAR.bz2": (name, i)
        for name, d in tables.items()
        for i in range(len(d["energy_uev"]))
    }
    check(sha256(path.read_bytes()).hexdigest() == DIGEST, "Archive digest")
    rows = {name: [None] * len(d["energy_uev"]) for name, d in tables.items()}
    with tarfile.open(path, mode="r:gz") as tar:
        for entry in tar:
            if not re.search(r"/\d{2}/OUTCAR\.bz2$", entry.name):
                continue
            check(entry.name in expected and entry.isfile(), entry.name)
            name, i = expected.pop(entry.name)
            rows[name][i] = observation(tar.extractfile(entry).read())
    check(not expected, "Missing numbered OUTCAR")
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path, help=URL)
    print(json.dumps(receipts(parser.parse_args().archive), sort_keys=True, indent=2))
