"""Tamper with copies in a temporary directory to exercise the PBE record checks."""

import argparse
import json
import shutil
from pathlib import Path
from tempfile import TemporaryDirectory

from verify import HERE, replay


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, default=HERE.parent / "structures.npz")
    args = parser.parse_args()
    records = HERE / "records"
    replay(args.input, records)
    failures = []
    with TemporaryDirectory() as folder:
        altered = Path(folder) / "records"
        shutil.copytree(records, altered)
        path = altered / "planar.json"
        original = path.read_text()
        for case in ("geometry", "gradient", "electron", "nuclear", "energy", "grid", "compare"):
            row = json.loads(original)
            fine = row["runs"][1]
            if case == "geometry":
                row["geometry_sha256"] = "0" * 64
            elif case == "gradient":
                fine["last_regular_cycle"]["orbital_gradient_norm"] = 0.1
            elif case == "electron":
                fine["trace_dm_s"] += 1
            elif case == "nuclear":
                fine["components_hartree"]["nuc"] += 1
                fine["components_hartree"]["e1"] -= 1
            elif case == "energy":
                fine["total_hartree"] += 1
            elif case == "grid":
                row["runs"].reverse()
            elif case == "compare":
                # A consistent shift can satisfy the sum and still disagree with the original.
                fine["components_hartree"]["e1"] += 0.001
                fine["total_hartree"] += 0.001
            path.write_text(json.dumps(row))
            if case == "compare":
                shifted = replay(args.input, altered)
                if shifted["fixed_geometry_differences"]["planar"]["within_grid_threshold"]:
                    raise RuntimeError("grid threshold missed a 0.001 hartree shift")
            try:
                replay(args.input, altered, records if case == "compare" else None)
            except ValueError as err:
                failures.append(str(err))
            else:
                raise RuntimeError(f"undetected change to {case}")
    print(json.dumps({"rejected": len(failures), "reasons": failures}, indent=2))


if __name__ == "__main__":
    main()
