"""Post-selection check of the two paths exchanged at a five-path budget."""

import argparse
import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent


def frames(r):
    if r["indices"] != [0, 2, 4] or r["images"] != 5:
        raise ValueError("Unexpected image indices")
    for kind, images in (
        ("input", enumerate(r["initial_path"])),
        ("relaxed", zip(r["indices"], r["relaxed"])),
    ):
        for i, frame in images:
            raw = json.dumps(frame, sort_keys=True, separators=(",", ":")).encode()
            yield kind, i, hashlib.sha256(raw).hexdigest(), frame


if __name__ == "__main__":
    import calculate

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("index", type=int, choices=[16, 26])
    parser.add_argument("output", type=Path)
    parser.add_argument("--accuracy", type=float, choices=[0.1, 0.01], default=0.1)
    args = parser.parse_args()
    if args.output.exists():
        parser.error("Use an unused output filename")
    data = json.loads((HERE.parent / "inputs.json").read_text())
    r = next(row for row in data["rows"] if row["index"] == args.index)
    results = []
    for kind, i, tag, frame in frames(r):
        record = calculate.run("GFN1-xTB", args.accuracy, frame)
        results.append(
            dict(
                path=r["index"],
                image=i,
                geometry=kind,
                geometry_sha256=tag,
                method="GFN1-xTB",
                accuracy=args.accuracy,
                **record,
            )
        )
        print(kind, i, record["status"], record.get("energy_ev"), flush=True)
        args.output.write_text(json.dumps(results, indent=2, allow_nan=False) + "\n")
