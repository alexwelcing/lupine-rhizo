"""Complete the three fixed-cell path profiles with the remaining coordinates."""

import argparse
import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent


def jobs(index, extra, row):
    for mode in ("input", "relaxed"):
        if mode == "input" and index != 0:
            continue
        for i in range(row["images"]):
            if i in row["indices"]:
                continue
            x = row["initial_path"][i] if mode == "input" else extra[str(index)][str(i)]
            if any(x[k] != row["initial_path"][i][k] for k in ("cell_angstrom", "pbc", "symbols")):
                raise ValueError("Image mismatch")
            tag = hashlib.sha256(
                json.dumps(x, sort_keys=True, separators=(",", ":")).encode()
            ).hexdigest()
            for acc in [0.1] if index == 0 else [0.1, 0.01]:
                yield (
                    dict(
                        path=index,
                        geometry=mode,
                        image=i,
                        accuracy=acc,
                        method="GFN1-xTB",
                        geometry_sha256=tag,
                    ),
                    x,
                )


if __name__ == "__main__":
    import calculate

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("index", type=int, choices=[0, 16, 26])
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.output.exists():
        parser.error("Use a new output file")
    extra = json.loads((HERE.parent / "extra.json").read_text())
    data = json.loads((HERE.parent / "inputs.json").read_text())
    r = next(x for x in data["rows"] if x["index"] == args.index)
    records = []
    for settings, x in jobs(args.index, extra, r):
        row = calculate.run(settings["method"], settings["accuracy"], x)
        records.append(dict(**settings, **row))
        print(
            settings["geometry"],
            settings["image"],
            settings["accuracy"],
            row["status"],
            row.get("energy_ev"),
            flush=True,
        )
        args.output.write_text(json.dumps(records, indent=2, allow_nan=False) + "\n")
