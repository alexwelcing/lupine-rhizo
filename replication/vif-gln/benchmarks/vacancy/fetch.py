"""Fetch only the three approved tabulations at a pinned Rhizo commit."""

import argparse
import hashlib
from pathlib import Path
import urllib.request
import json

ROOT = "https://raw.githubusercontent.com/alexwelcing/lupine-rhizo/253a461e39fb82b5a3191298799ef0fd2ddc25b2/distill/lammps_runs/"


def get(root):
    for row in json.loads(Path(__file__).with_name("models.json").read_text()).values():
        digest = row["sha256"]
        rel = row["file"]
        if len(Path(rel).parts) != 2 or ".." in rel or Path(rel).is_absolute():
            raise ValueError("Unexpected file")
        dest = root / rel
        if dest.exists():
            data = dest.read_bytes()
        else:
            with urllib.request.urlopen(ROOT + rel, timeout=60) as stream:
                data = stream.read(2000000)
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(rel)
        if not dest.exists():
            dest.parent.mkdir(parents=True, exist_ok=True)
            with dest.open("xb") as f:
                f.write(data)
        print(rel, digest)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    get(parser.parse_args().root)
