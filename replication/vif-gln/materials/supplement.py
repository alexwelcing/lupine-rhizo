"""Recover only the missing coordinates for three identified Z1 paths."""

import argparse
import hashlib
import io
import json
from pathlib import Path
import zipfile
from ase.io import read

HASH = "b7a99d89337902e9e1da319f57547170fdb132bf15bf6ffef03a0140e2207d7f"
HERE = Path(__file__).resolve().parent


def coordinates(a):
    return dict(
        symbols=a.get_chemical_symbols(),
        cell_angstrom=a.cell.array.tolist(),
        positions_angstrom=a.positions.tolist(),
        pbc=a.pbc.tolist(),
    )


def extract(source):
    if hashlib.sha256(source.read_bytes()).hexdigest() != HASH:
        raise ValueError("Wrong archive")
    data = json.loads((HERE / "inputs.json").read_text())
    out = {}
    with zipfile.ZipFile(source) as archive:
        for r in data["rows"]:
            if r["index"] not in (0, 16, 26):
                continue

            def frames(tag):
                name = f"nebDFT2k/{r['id']}_{tag}.xyz"
                return read(io.StringIO(archive.read(name).decode()), index=":", format="extxyz")

            initial, relaxed = frames("init"), frames("relaxed")
            if (
                [coordinates(a) for a in initial] != r["initial_path"]
                or [coordinates(relaxed[i]) for i in r["indices"]] != r["relaxed"]
                or [a.get_potential_energy() for a in relaxed] != r["reference_profile"]
            ):
                raise ValueError("Archive and locked panel disagree")
            out[str(r["index"])] = {
                str(i): coordinates(a) for i, a in enumerate(relaxed) if i not in r["indices"]
            }
    return out


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    print(json.dumps(extract(parser.parse_args().archive), sort_keys=True, separators=(",", ":")))
