#!/usr/bin/env python3
"""Produce a standalone replay of the two public examples, with no file picker."""
import argparse
import base64
import csv
import hashlib
import io
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from replay import check, require

FIVE = "40f196e708c431c50653a9cef7b052fa7f0edbd8161af8f862f3e4c27c287a11"


def document(reference, example):
    """Accept the two exact public documents only. Render no user studies."""
    check(reference)
    require(hashlib.sha256(example).hexdigest() == FIVE, "Use the original five-pair study")
    halides = json.loads(reference)
    sample = json.loads(example)

    def gaps(measurement):
        return [measurement["reference_gap_mev"], measurement["round_first"]["gap_mev"],
                measurement["subtract_first"]["gap_mev"]]

    panel = [[row["frame_id"], row["reference_id"], row["formula"],
              row["base_ev"], row["frame_ev"], *gaps(row)] for row in halides["measurements"]]
    tests = [[m["row"], None, row["label"], float(row["base_ev"]), float(row["frame_ev"]), *gaps(m)]
             for row, m in zip(csv.DictReader(io.StringIO(sample["input_csv"])),
                               sample["measurements"], strict=True)]
    data = json.dumps([panel, tests], separators=(",", ":"), allow_nan=False).replace("<", "\\u003c")
    icon = (HERE.parent / "packaging" / "icons" / "lupine-256.png").read_bytes()
    template = (HERE / "panel.html.in").read_text(encoding="utf-8")
    require(template.count("%%PAIRS%%") == 1 and template.count("%%ICON%%") == 1, "Template changed")
    version = json.loads((HERE.parent / "nsh.json").read_text(encoding="utf-8"))["version"]
    return (template.replace("%%VERSION%%", version)
            .replace("%%ICON%%", base64.b64encode(icon).decode("ascii"))
            .replace("%%PAIRS%%", data).encode("utf-8"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("example", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    with args.reference.open("rb") as ref, args.example.open("rb") as five:
        result = document(ref.read(2**21 + 1), five.read(65537))
    with args.destination.open("xb") as out:
        out.write(result)
    print(f"Wrote {len(result):,} bytes. SHA-256 {hashlib.sha256(result).hexdigest()}")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, TypeError, OSError) as error:
        raise SystemExit(f"Replay export failed. {error}") from error
