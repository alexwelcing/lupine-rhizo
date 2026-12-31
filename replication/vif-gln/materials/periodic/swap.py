"""Recalculate artificial fixed geometries. No image here is an optimized saddle."""

from itertools import product
from pathlib import Path
import argparse
import hashlib
import json

HERE = Path(__file__).resolve().parent
NEAR = (1, 26, 35, 79)


def hybrids(path):
    x, y = path["input_images"][3], path["reference"]["saddle"]
    if any(x[k] != y[k] for k in ("symbols", "cell_angstrom", "pbc")):
        raise ValueError("Cannot transfer under differing atom labels or cell")
    groups = [{0}, set(NEAR), set(range(111)) - {0, *NEAR}]
    plans = {
        "".join(map(str, b)): set().union(*(g for g, on in zip(groups, b) if on))
        for b in product((0, 1), repeat=3)
    }
    plans.update(Li={1, 26}, F={35, 79})
    for key, selected in plans.items():
        positions = [(y if i in selected else x)["positions_angstrom"][i] for i in range(111)]
        img = dict(x, positions_angstrom=positions)
        tag = hashlib.sha256(
            json.dumps(img, sort_keys=True, separators=(",", ":")).encode()
        ).hexdigest()
        yield key, tag, img


if __name__ == "__main__":
    import calculate

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    dest = parser.parse_args().output
    if dest.exists():
        parser.error("Choose an unused output file")
    path = json.loads((HERE.parent / "inputs.json").read_text())["path0"]
    result = {}
    for key, tag, img in hybrids(path):
        if key in ("000", "111"):
            continue  # exact geometries already present in the matched-site controls
        row = calculate.run("GFN1-xTB", 0.1, img)
        row.pop("forces_ev_per_A", None)
        result[key] = dict(geometry_sha256=tag, method="GFN1-xTB", accuracy=0.1, **row)
        print(key, row["status"], row.get("energy_ev"), flush=True)
        dest.write_text(json.dumps(result, indent=2, allow_nan=False) + "\n")
