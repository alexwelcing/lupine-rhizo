"""Compare independently replayed trajectories after strengthening a geometry guard."""

import gzip
import hashlib
import json
import sys
import tempfile
from pathlib import Path

import numpy as np
from protocol import arms, settings


def cases():
    for panel, n in [("short", 12), ("long", 7)]:
        for r in range(n):
            for arm in arms(panel, r):
                yield panel, r, arm
    for r in range(4):
        for arm in ["matched", "tile"]:
            yield "short", r, arm


def audit(earlier, later):
    if earlier.resolve() == later.resolve():
        raise ValueError("Same directories")
    changed = {}
    for panel, r, arm in cases():
        f = f"{panel}-{r:02d}-{arm}.txt.gz"
        with gzip.open(earlier / f, "rt") as a, gzip.open(later / f, "rt") as b:
            if (earlier / f).samefile(later / f) or a.readline() != b.readline():
                raise ValueError(f)
            x, y = np.loadtxt(a), np.loadtxt(b)
        if not (
            x.shape == y.shape
            and y.shape == (26, 7 + settings(panel, r)[0])
            and np.isfinite(x).all()
            and np.isfinite(y).all()
            and np.array_equal(np.delete(x, 6, axis=1), np.delete(y, 6, axis=1))
        ):
            raise ValueError("Trace mismatch " + f)
        if y[:, 6].min() <= 2.1 or (x[:, 6] < y[:, 6]).any():
            raise ValueError("Geometry " + f)
        changed[f] = float((x[:, 6] - y[:, 6]).max())
    return {
        "reruns": len(changed),
        "identical_heat_energy_and_temperatures": True,
        "revised_minimum_traces": sum(d > 0 for d in changed.values()),
        "maximum_minimum_revision_A": max(changed.values()),
    }


def names():
    for panel, r, arm in cases():
        yield f"{panel}-{r:02d}-{arm}.txt.gz"


def save_minima(early, output):
    records = {}
    for f in names():
        raw = gzip.decompress((early / f).read_bytes())
        minima = [line.split()[6] for line in raw.decode().splitlines()[1:]]
        records[f] = {"sha256": hashlib.sha256(raw).hexdigest(), "minima": minima}
    output.write_text(json.dumps(records, indent=2) + "\n")


def archived(src, later):
    # Only one diagnostic column differs. Reconstruct the original records
    # and verify their individual, uncompressed hashes before comparing.
    records = json.loads(src.read_text())
    if set(records) != set(names()):
        raise ValueError("incomplete audit")
    with tempfile.TemporaryDirectory() as d:
        for f, row in records.items():
            lines = gzip.decompress((later / f).read_bytes()).decode().splitlines()
            data = [lines[0]]
            for line, value in zip(lines[1:], row["minima"], strict=True):
                parts = line.split()
                parts[6] = value
                data.append(" ".join(parts))
            raw = ("\n".join(data) + "\n").encode()
            if hashlib.sha256(raw).hexdigest() != row["sha256"]:
                raise ValueError("reconstructed trace mismatch " + f)
            (Path(d) / f).write_bytes(gzip.compress(raw, mtime=0))
        return audit(Path(d), later)


if __name__ == "__main__":
    if len(sys.argv) == 1:
        root = Path(__file__).resolve().parent
        result = archived(root / "guard_before.json", root / "traces")
    else:
        result = audit(Path(sys.argv[1]), Path(sys.argv[2]))
        if len(sys.argv) == 4:
            save_minima(Path(sys.argv[1]), Path(sys.argv[3]))
    print(json.dumps(result, indent=2))
