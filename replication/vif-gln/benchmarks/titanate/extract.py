"""Extract only the fifteen NEB tables from Chen and Seo's public archive."""

import argparse
from decimal import Decimal
from hashlib import sha256
import json
from pathlib import Path
import re
import tarfile

URL = "https://archive.materialscloud.org/api/records/1etna-5se79/files/neb.tar.gz/content"
DIGEST = "7bdcd8aa4e6e12d388af5193ac8b24ddaedf49e33c8e5f9eb49ca9e1ca6ae404"
PATTERN = re.compile(
    r"neb/NEB_(Li4\+x|Li5\+x|Li7-x)/(?:neb_hop_([1-7])/|(stitched_hops)/)?neb\.dat"
)


def check(cond, msg):
    if not cond:
        raise ValueError(msg)


def micro(s):
    value = Decimal(s) * 1_000_000
    check(value.is_finite() and value == int(value), "Expected six decimal places")
    return int(value)


def extract(path):
    check(sha256(path.read_bytes()).hexdigest() == DIGEST, "Source archive digest")
    profiles = {}
    with tarfile.open(path, mode="r:gz") as tar:
        for entry in tar:
            if not entry.name.endswith("/neb.dat"):
                continue
            match = PATTERN.fullmatch(entry.name)
            check(match and entry.isfile(), f"Unexpected member {entry.name}")
            material, hop, combined = match.groups()
            name = "hop" + hop if hop else "stitched" if combined else "single"
            label = material + "/" + name
            raw = tar.extractfile(entry).read()
            distance, energy, force = [], [], []
            for j, line in enumerate(raw.decode("ascii").splitlines()):
                a, d, e, f, b = line.split()
                check(int(a) == int(b) == j, f"Image indexing for {label}")
                distance.append(micro(d))
                energy.append(micro(e))
                force.append(micro(f))
            check(label not in profiles and distance[0] == energy[0] == 0, label)
            check(all(a < b for a, b in zip(distance, distance[1:])), "Distance order")
            profiles[label] = dict(
                source=entry.name,
                sha256=sha256(raw).hexdigest(),
                distance_uA=distance,
                energy_uev=energy,
                force_uev_per_A=force,
            )
    check(len(profiles) == 15, "Incomplete archive")
    return profiles


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path, help=URL)
    print(json.dumps(extract(parser.parse_args().archive), sort_keys=True, indent=2))
