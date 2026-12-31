"""Reference calculations in Cartesian coordinates for the carbon response test."""

import json

import numpy as np
from pencil import ROOT, full, require, save, split
from predict import DM
from reduction import placements
from response import MODELS, refined
from scipy.linalg import eigvalsh
from scipy.stats import spearmanr


def score():
    theory = json.loads((ROOT / "response.json").read_text())
    a, b = [m / 1e6 for m in placements("paired")]
    predictions = json.loads((ROOT / "prediction.json").read_text())["sites"]
    primary = json.loads((ROOT / "carbon.json").read_text())["rows"]
    results = {}
    for name in MODELS:
        k = full(split(name)[0])
        refs = []
        for i in range(6):
            tag = np.zeros(78)
            tag[3 * i : 3 * i + 3] = DM

            def delta(t, tag=tag, k=k):
                w = np.sqrt(eigvalsh(k, np.diag(a + (b - a) * t + tag), subset_by_index=[28, 29]))
                return float(w[1] - w[0])

            ref = refined(delta)
            if name == "primary":
                require(abs(ref["gap"] - primary[i]["full"]["gap"]) < 1e-7, "primary mismatch")
                require(
                    abs(theory[name]["sites"][i]["linear"] - predictions[i]["gap"]) < 1e-7,
                    "linear mismatch",
                )
            refs.append(ref)
        target = np.array([r["gap"] for r in refs])
        scores = {}
        for arm in ("linear", "two", "six"):
            f = np.array(
                [r[arm] if arm == "linear" else r[arm]["gap"] for r in theory[name]["sites"]]
            )
            scores[arm] = {
                "mae": float(np.mean(abs(target - f))),
                "max_abs": float(max(abs(target - f))),
                "largest": int(np.argmax(f)),
                "rho": float(spearmanr(f, target).statistic),
            }
        top = int(np.argmax(target))
        passed = scores["six"]["largest"] == top and scores["six"]["mae"] < min(
            scores[method]["mae"] for method in ("linear", "two")
        )
        results[name] = {"refs": refs, "scores": scores, "largest": top, "criteria_met": passed}
    return results


if __name__ == "__main__":
    result = score()
    save(ROOT / "challenge.json", result)
    print(result)
