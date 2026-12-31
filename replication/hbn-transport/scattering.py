"""Verify the archived modal widths and quantify resolution sensitivity."""

import json
from pathlib import Path

import cubic
import numpy as np

ROOT = Path(__file__).resolve().parent
MESHES = (4, 8, 16, 24)


def audit():
    keys = {}
    for k in MESHES:
        obj = json.loads((ROOT / "third" / f"cube{k}.json").read_text())
        if obj["mesh"] != k or tuple(obj["sigma"]) != cubic.SWEEPS:
            raise ValueError("grid")
        records = obj["masks"]
        result = {"widths": {}}
        for code in cubic.TWINS:
            row = records[str(code)]
            _, w, v, r, *_ = cubic.parent(code)
            np.testing.assert_array_equal(row["rank"], r)
            np.testing.assert_allclose(row["cm"], w, rtol=0, atol=1e-6)
            np.testing.assert_allclose(row["weights"], v, rtol=1e-5, atol=1.0e-8)
            components = np.asarray(row["components_cm"])
            gamma = np.array(row["width_cm"])
            if not (gamma.min() > 0 and np.isfinite(gamma).all()):
                raise ValueError("invalid rates")
            np.testing.assert_allclose(gamma[1], components.sum((0, 1)), rtol=1e-10)
            neighbors = abs(w[:, None] - w[None, :]) + 1.0e5 * np.eye(len(w))
            overlapping = np.any(neighbors < 0.5 * (gamma[1, :, None] + gamma[1, None, :]), axis=1)
            result["widths"][str(code)] = {
                "mean": (gamma @ v).tolist(),
                "flexural_share": float((components[1] @ v).sum() / (gamma[1] @ v)),
                "overlap_weight": float(v[overlapping].sum()),
                "brightest": float(gamma[1, v.argmax()]),
                "lost_weight": float(1 - v.sum()),
            }
        result["tv"] = cubic.summarize(records)
        for c, x in result["tv"].items():
            np.testing.assert_allclose(x, obj["tv"][c], atol=1.0e-9)
        keys[str(k)] = result
    return keys


if __name__ == "__main__":
    print(json.dumps(audit(), allow_nan=False, indent=2))
