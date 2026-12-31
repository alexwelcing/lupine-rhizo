"""Produce the results supplement from the unrounded JSON records."""

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent


def fmt(values):
    a, b, c = values
    return f"{a:+.2f} [{b:+.2f}, {c:+.2f}]"


def render(data):
    panels = data["panels"]
    rows = [
        "# Conductivity comparisons",
        "",
        "[Model](TRANSPORT.md) · [Data](transport.json) · [Code](tables.py) · [Raw estimates](runs.csv)",
        "",
        "A positive difference favors the first treatment. Intervals are paired and two-sided. Percentages use log ratios. Absolute differences are in W m⁻¹ K⁻¹. Positive blocks count strict wins, including when the outcome is a mean over four masks. Estimates sharing a control are dependent.",
        "",
    ]
    for key, label in [("short", "4.0064 nm"), ("long", "8.0128 nm")]:
        g = panels[key]
        rows += [
            f"## {label} · nonlinear forces",
            "",
            "| Comparison | Difference (%) | Absolute difference | Positive blocks |",
            "|---|---:|---:|---:|",
        ]
        for name, ident in [
            ("Ordered mean − random", "vs_random"),
            ("507 − 2034 (A)", "pair_A"),
            ("5100 − 37230 (B)", "pair_B"),
            ("6.25% errors − random", "damaged_vs_random"),
            ("6.25% errors − intact parent", "damaged_vs_parent"),
            ("Parent − shuffled interior", "cycled_vs_bath_matched"),
            ("Shuffled interior − random", "matched_vs_random"),
            ("Ordered mean − arbitrary tile", "ordered_vs_tile"),
            ("Arbitrary tile − random", "tile_vs_random"),
            ("Shifted domains − random", "mosaic_vs_random"),
            ("Shifted domains − intact parent", "mosaic_vs_parent"),
        ]:
            test = g.get(ident) or g["exploratory"][ident]
            rows.append(
                f"| {name} | {fmt(test['pct'])} | {fmt(test['delta'])} | {test['wins']}/{test['n']} |"
            )
        rows += [
            "",
            f"Means for ordered and random sheets are **{g['apparent']['ordered'][0]:.3f} and {g['apparent']['random'][0]:.3f}** W m⁻¹ K⁻¹. One-path conductances per width are {g['ordered_per_width'][0]:.4f} and {g['random_per_width'][0]:.4f} W m⁻¹ K⁻¹. A and B use 97.5% intervals, all others use 95%. Rows from the shuffled interior onward are post hoc.",
            "",
        ]
    rows += [
        "## Sensitivity checks",
        "",
        "Each comparison is ordered versus random. Harmonic sheets use all four patterns. The final three comparisons cycle through parents at 4.0064 nm. The half-drive control uses a 50 K difference. Width doubles to 16 rows in the next control. The last uses a 0.5 fs step.",
        "",
        "| Setup | Difference (%) | Absolute difference | Positive blocks |",
        "|---|---:|---:|---:|",
    ]
    for key, label in [
        ("linear32", "Harmonic 4.0064 nm"),
        ("linear64", "Harmonic 8.0128 nm"),
        ("weak", "Half drive"),
        ("wide", "Double width"),
        ("step", "Finer step"),
    ]:
        test = panels[key]["vs_random"]
        rows.append(
            f"| {label} | {fmt(test['pct'])} | {fmt(test['delta'])} | {test['wins']}/{test['n']} |"
        )
    rows += [
        "",
        "Compare full nonlinear and harmonic forces on exactly the same eight seed blocks. The relative interaction divides the ordered-to-random ratio under nonlinear forces by that under harmonic forces and reports the change from unity as a percentage. The absolute interaction takes the paired difference of the two absolute advantages. Both interactions are exploratory.",
        "",
        "| Length | Nonlinear (%) | Harmonic (%) | Relative interaction (%) | Absolute interaction |",
        "|---|---:|---:|---:|---:|",
    ]
    for p, h, length in [("short", "linear32", "4.0064 nm"), ("long", "linear64", "8.0128 nm")]:
        r = data["full_minus_linear"][p]
        rows.append(
            f"| {length} | {fmt(r['full_pct_matched'])} | {fmt(panels[h]['vs_random']['pct'])} | {fmt(r['ratio_of_ratios_pct'])} | {fmt(r['interaction'])} |"
        )
    rows += [
        "",
        "## Time windows and energy accounting",
        "",
        "Window estimates reuse the same trajectories. They show the percentage gain over random for the first and last 30 ps of production. The imbalance is the signed heat sum divided by mean power magnitude. The integration residual subtracts the heat sum from total energy change before division. Reported maxima use absolute values. For the two nonlinear primary lengths the arm column excludes the later challenges. The individual extremes include all arms. Strip ΔT is the smallest observed hot-minus-cold production mean across runs.",
        "",
        "| Panel | First half (%) | Last half (%) | Worst arm imbalance | Worst run imbalance | Worst run integration residual | Min strip ΔT |",
        "|---|---:|---:|---:|---:|---:|---:|",
    ]
    for key, g in panels.items():
        audit = g["checks"]
        worst = max(
            abs(d["imbalance_of_means"])
            for arm, d in audit["arm_means"].items()
            if arm not in ("mosaic", "matched", "tile")
        )
        rows.append(
            f"| {key} | {fmt(g['first']['pct'])} | {fmt(g['last']['pct'])} | {worst:.3%} | {audit['max_abs_run_imbalance']:.3%} | {audit['max_abs_run_numerical_drift']:.4%} | {audit['min_run_strip_delta']:.1f} K |"
        )
    status = "passed" if data["positive_gate"] else "failed"
    rows += [
        "",
        f"The [primary rule](SAMPLING.md) **{status}**. This evaluates one finite-sheet computational hypothesis. The separate question of experimental detectability remains open.",
        "",
    ]
    return "\n".join(rows)


if __name__ == "__main__":
    print(render(json.loads((ROOT / "transport.json").read_text())), end="")
