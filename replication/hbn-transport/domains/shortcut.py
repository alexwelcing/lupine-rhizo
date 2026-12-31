"""Post hoc control: what if a four-cell displacement repeat were imposed?"""

import json

from domain import (
    MODELS,
    PAIRS,
    REGIMES,
    ROOT,
    P,
    Templates,
    masses,
    matrices,
    measured,
    np,
    require,
)


def shortcut(samples):
    out = {}
    for model in MODELS:
        k = matrices(model)[0]
        kp = P.T @ matrices(model + "_12")[0] @ P
        out[model] = {}
        for pair, codes in PAIRS.items():
            t = Templates(k, codes)
            results = {}
            for cond in REGIMES:
                row = samples["models"][model][pair][cond]
                full = []
                trial = []
                for group in row["groups"]:
                    for x in group:
                        # Restrict Cartesian displacements before mass weighting.
                        projected_mass = (P * P).T @ masses(int(x["mask"], 16), 12)
                        w = measured(kp, projected_mass)[1]
                        trial.append(t.apply(w, np.ones(64) / 64))
                        full.append(x["score"])
                full, trial = np.array(full), np.array(trial)
                errors = abs(full - trial)
                if cond == "ordered":
                    require(errors.max() < 1e-6, "exact fold disagrees")
                results[cond] = {
                    "sheets": len(full),
                    "sign_disagreement": (np.sign(full) != np.sign(trial)).sum(0).tolist(),
                    "mean_absolute_score_error": errors.mean(0).tolist(),
                    "max_absolute_score_error": errors.max(0).tolist(),
                }
            out[model][pair] = results
    return out


if __name__ == "__main__":
    print(
        json.dumps(
            shortcut(json.loads((ROOT / "samples.json").read_text())),
            indent=2,
            allow_nan=False,
        )
    )
