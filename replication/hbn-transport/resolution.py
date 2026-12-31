"""A measurement sensitivity calculation in the previous bulk geometry."""

import json
import sys
from pathlib import Path

import numpy as np
from scipy.optimize import minimize_scalar
from scipy.stats import nct, t

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "hbn" / "yuan"))
from heat import fit, model, require, rms  # noqa: E402
from replay import transient  # noqa: E402


def paired(gain, sd):
    n = np.arange(2, 5001)
    c = t.ppf(0.975, n - 1)
    shift = np.sqrt(n) * gain / sd
    power = nct.sf(c, n - 1, shift) + nct.cdf(-c, n - 1, shift)
    return int(n[np.flatnonzero(power >= 0.8)[0]])


def sensitivity():
    ts, obs = transient()
    record = fit(ts, obs)
    params = np.array([record[m] for m in ["kr_W_mK", "kz_W_mK", "R_m2K_GW"]])
    use = ts > 25

    def trace(x, spot=41):
        return model(ts, spot=spot)(x)[use]

    fixed = trace(params)
    out = {}
    for g in [1.0, 1.5, 2.0, 3.0, 5.0]:
        y = trace(params * [1 + g / 100, 1, 1])
        change = rms(y - fixed)

        def match(f, y=y):
            return rms(trace(params, 41 * f) - y)

        r = minimize_scalar(match, bounds=(0.90, 1.01), method="bounded", options={"xatol": 1.0e-7})
        require(r.success and r.fun < change and 0.91 < r.x < 1, "spot fit")
        out[str(g)] = {
            "kr_pct": g,
            "rms_signal": change,
            "rms_pct_of_residual": 100 * change / record["fit_rms"],
            "max_signal": float(abs(y - fixed).max()),
            "best_spot_pct": 100 * (r.x - 1),
            "rms_after_spot": float(r.fun),
            "rms_after_over_before": float(r.fun / change),
            "paired_80_power": {str(sd): paired(g, sd) for sd in [2, 5, 10]},
        }
    return {"source_fit": record, "challenge": out}


if __name__ == "__main__":
    print(json.dumps(sensitivity(), indent=2, allow_nan=False))
