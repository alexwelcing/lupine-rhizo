"""Score a separately generated directory without modifying the archived decisions."""

import argparse
import json
from pathlib import Path
from analyze import metrics, read, csv_string


def fresh(folder):
    engine = read(Path(__file__).resolve().parent / "engine" / "primary.json")
    report, tables = metrics(folder, engine)
    for name, rows in tables.items():
        with (folder / name).open("x", encoding="utf-8", newline="") as f:
            f.write(csv_string(rows))
    report["force_source"] = "Archived LAMMPS comparison on the original 20 structures"
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    print(json.dumps(fresh(parser.parse_args().folder), indent=2, allow_nan=False))
