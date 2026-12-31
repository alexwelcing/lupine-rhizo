"""Optional adversarial controls for the LAMMPS validation records."""

import json
import shutil
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from lammps_check import check
from verify import HERE, replay


def run():
    with TemporaryDirectory() as scratch:
        target = Path(scratch) / "copy"
        shutil.copytree(HERE / "data", target)
        p = target / "W96-ideal.npz"
        with np.load(p, allow_pickle=False) as z:
            values = {k: z[k] for k in z.files}
        values["hessian"][0, 0] += 2e-5
        np.savez_compressed(p, **values)
        try:
            replay(target)
        except ValueError as exc:
            check(str(exc) == "Record digest", "Unexpected failure")
        else:
            raise AssertionError("Changed record went undetected")
        manifest = target / "manifest.json"
        obs = json.loads(manifest.read_text())
        obs["sha256"][p.name] = sha256(p.read_bytes()).hexdigest()
        manifest.write_text(json.dumps(obs))
        audit = replay(target)
        check(
            not audit["criteria_met"] and audit["records"]["W96-ideal"]["curvature"] > 1e-5,
            "Undetected curvature error",
        )
    return {"checksum_rejected": True, "numerical_discrepancy_detected": True}


if __name__ == "__main__":
    print(json.dumps(run()))
