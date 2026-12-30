"""Extract the original full-precision spectra from a pinned Rhizo-validation tree."""

import argparse
import csv
import hashlib
import io
import json
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
MANIFEST_SHA = "b6d6954bbb4cc46fcb5c338a592800edebcf4a990f1f49c587e5143d6e5b98f1"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def extract(root):
    manifest = (root / "SHA256SUMS").read_bytes()
    if digest(manifest) != MANIFEST_SHA:
        raise ValueError("Wrong Rhizo-validation manifest")
    hashes = dict(reversed(row.split("  ", 1)) for row in manifest.decode().splitlines())

    def read(name):
        data = (root / name).read_bytes()
        if digest(data) != hashes[name]:
            raise ValueError(f"Digest mismatch for {name}")
        return data

    arrays = {}
    records = []
    for row in csv.DictReader(read("nesting/results.csv").decode().splitlines()):
        case = row["group"] + "-" + row["structure"]
        prefix = "nesting/records/" + case
        raw = read(prefix + ".npz")
        info = read(prefix + ".json")
        metadata = json.loads(info)
        atoms = int(row["atoms"])
        record = {
            "case": case,
            "atoms": atoms,
            "input_sha256": metadata["sha256"],
            "source_npz_sha256": digest(raw),
            "source_json_sha256": digest(info),
        }
        with np.load(io.BytesIO(raw), allow_pickle=False) as file:
            for m in (4, 8):
                section = metadata["items"][str(m)]
                if section["label"] != row[f"{m}^3"] or len(section["results"]) != 2:
                    raise ValueError(f"Inconsistent source for {case} at {m}")
                grid = np.stack([file[f"g{m}_{i}"] for i in (0, 1)])
                if grid.dtype != np.float64 or grid.shape != (2, m, m, m, 3 * atoms):
                    raise ValueError(f"Wrong type or size for {case} at {m}")
                for i, step in enumerate(section["results"]):
                    if (
                        step["m"] != m
                        or step["h_A"] != 0.00025 / 2**i
                        or not 0 <= step["peak_force_eV_A"] <= 0.000051
                        or not 0 <= step["reciprocity_THz2"] < 0.00001
                    ):
                        raise ValueError(f"Invalid force metadata for {case} at {m} step {i}")
                arrays[f"{case}_{m}"] = grid.astype("<f8", copy=False)
                record[f"grid{m}_sha256"] = digest(arrays[f"{case}_{m}"].tobytes())
        records.append(record)
    if len(records) != 102 or len(arrays) != 204:
        raise ValueError("Incomplete or duplicate input")
    index = io.StringIO()
    writer = csv.DictWriter(index, fieldnames=records[0].keys(), lineterminator="\n")
    writer.writeheader()
    writer.writerows(records)
    return arrays, index.getvalue(), read("challenge/observations/metadata.json")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="Extracted Rhizo-validation directory")
    parser.add_argument("--output", type=Path, help="Write inputs to a new directory")
    args = parser.parse_args()
    arrays, index, metadata = extract(args.root)
    if args.output:
        args.output.mkdir(parents=True, exist_ok=False)
        (args.output / "sources.csv").write_bytes(index.encode())
        (args.output / "tables.json").write_bytes(metadata)
        np.savez_compressed(args.output / "spectra.npz", **arrays)
        print("Wrote three inputs. Verify with python -B verify.py --inputs", args.output)
        return

    if index != (HERE / "sources.csv").read_text(encoding="utf-8"):
        raise ValueError("Source index mismatch")
    if metadata.decode() != (HERE / "tables.json").read_text(encoding="utf-8"):
        raise ValueError("Potential metadata mismatch")
    # Compare the extracted float bytes. ZIP metadata and deflate versions may vary.
    with np.load(HERE / "spectra.npz", allow_pickle=False) as stored:
        if sorted(stored.files) != sorted(arrays):
            raise ValueError("Grid list mismatch")
        for key, original in arrays.items():
            value = stored[key]
            if value.shape != original.shape or value.tobytes() != original.tobytes():
                raise ValueError(f"Not a bitwise match for {key}")
    print("Matched both force steps on both grids for all 102 original records.")


if __name__ == "__main__":
    main()
