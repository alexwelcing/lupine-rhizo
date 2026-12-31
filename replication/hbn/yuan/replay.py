"""Reanalyse the CC BY figure coordinates and tabulated statements from Yuan et al."""

import json
from pathlib import Path

import numpy as np
from heat import first_sustained, fit, invariance, require, sensitivity
from scipy.optimize import least_squares

ROOT = Path(__file__).resolve().parent


def read_csv(path):
    m = np.loadtxt(path, delimiter=",", skiprows=1)
    require(np.isfinite(m).all(), "nonfinite data")
    return m


def paper():
    table = read_csv(ROOT / "paper.csv")
    require(table.shape == (4, 7) and table[:, 0].tolist() == [1, 48, 78, 99], "composition")
    require(
        np.all(table[:, 3] > table[:, 4]) and np.all(table[:, 5] > table[:, 6]),
        "physical bars",
    )
    return table


def raman(table):
    image = read_csv(ROOT / "traces" / "raman.csv")
    result = []
    # Major tick centers on the 595 x 440 pixel trace image in Fig. 1a.
    scale = np.polyfit([2.0, 170.5, 339.0, 508.0], [1340.0, 1360.0, 1380.0, 1400.0], 1)
    for percent, peak, width, *_ in table:
        cols, ys = image[image[:, 0] == percent, 1:].T
        x = np.polyval(scale, cols)
        y = (410 - ys) / (410 - 129)
        require(np.all(np.diff(x) > 0) and len(x) > 50 and y.max() > 0.90, "trace missing")
        center = x[y.argmax()]

        def estimate(halfwidth, x=x, y=y, center=center):
            use = np.abs(x - center) < halfwidth

            def residual(p):
                mu, g, a, b = p
                return b + a / (1 + 4 * ((x[use] - mu) / g) ** 2) - y[use]

            sol = least_squares(residual, [center, 4.0, 1.0, 0.0])
            require(sol.success and sol.x[1] > 0 and sol.x[2] > 0, "peak fit")
            return sol.x[:2]

        mu, g = estimate(10.0)
        pos = x[y >= 0.5]
        result.append(
            {
                "fraction_11B_percent": int(percent),
                "center_cm": mu,
                "center_minus_text_cm": mu - peak,
                "width_cm": g,
                "width_minus_text_cm": g - width,
                "half_height_span_cm": pos[-1] - pos[0],
                "center_range_8_10_12_cm": np.ptp([estimate(8.0)[0], mu, estimate(12.0)[0]]),
            }
        )
    return result


def transient():
    def convert(axis, coordinates):
        xyz, number = read_csv(ROOT / "traces" / (axis + "_ticks.csv")).T
        require((number > 0).all(), "nonpositive tick")
        line = np.polyfit(xyz, np.log10(number), 1)
        require(
            abs(np.polyval(line, xyz) - np.log10(number)).max() < 0.002,
            "axis calibration",
        )
        return 10.0 ** np.polyval(line, coordinates)

    x, y = read_csv(ROOT / "traces" / "ttr.csv").T
    t = convert("time", x)
    signal = convert("signal", y)
    require(
        len(t) == 272
        and np.all(np.diff(t) > 0)
        and abs(t[0] - 20) < 0.1
        and abs(signal[0] - 1) < 0.002,
        "trace calibration",
    )
    return t, signal


def comparisons(table):
    kr, dr, kz, dz = table[:, 3:].T
    return {
        "kr_percent_over_48pct_11B_10rich": 100 * (kr[0] / kr[1] - 1),
        "kr_percent_over_near_natural_10rich": 100 * (kr[0] / kr[2] - 1),
        "kr_percent_over_near_natural_11rich": 100 * (kr[3] / kr[2] - 1),
        "kr_over_kz": (kr / kz).tolist(),
        "kr_over_kz_box_bounds": np.column_stack(
            ((kr - dr) / (kz + dz), (kr + dr) / (kz - dz))
        ).tolist(),
        "endpoint_kr_bar_overlap_W_mK": min((kr + dr)[[0, 3]]) - max((kr - dr)[[0, 3]]),
        "kr_10rich_minus_mixed_box_W_mK": [
            kr[0] - dr[0] - kr[1] - dr[1],
            kr[0] + dr[0] - kr[1] + dr[1],
        ],
    }


def replay():
    table = paper()
    optical = raman(table)
    t, obs = transient()
    run = fit(t, obs, diagnostics=True)
    require(
        max(abs(row["center_minus_text_cm"]) for row in optical) < 0.5,
        "Raman centers changed",
    )
    require(run["refined_grid_max_signal_difference"] < 1e-5, "quadrature disagreement")
    ns, v = sensitivity()
    cases = {
        "pulse_14ns": {"center": 14.0},
        "pulse_16ns": {"center": 16.0},
        "spot_minus5pct": {"spot": 0.95 * 41.0},
        "spot_plus5pct": {"spot": 1.05 * 41.0},
        "density_2100": {"rho": 2100.0},
        "au_160": {"au_k": 160.0},
        "fit_through_1000ns": {"cutoff": 1000.0},
    }
    return {
        "raman": optical,
        "paper_contrasts": comparisons(table),
        "thermal_refit": run,
        "invariance": invariance(),
        "sensitivity_dominance_ns": first_sustained(ns, v),
        "thermal_variants": {k: fit(t, obs, **kwargs) for k, kwargs in cases.items()},
    }


if __name__ == "__main__":
    print(json.dumps(replay(), indent=2, allow_nan=False))
