"""Render the two measured stages from their separate timing records."""

from pathlib import Path
import json
from statistics import median
from html import escape

ROOT = Path(__file__).resolve().parent


def draw(data, modes):
    dark, teal, muted, grey, bg, amber = (
        "#123341",
        "#087569",
        "#49636C",
        "#D8E2E0",
        "#FBFBF7",
        "#A24420",
    )
    parts = [
        '<svg xmlns="http://www.w3.org/2000/svg" width="1400" height="758" viewBox="0 0 1400 758" role="img" aria-labelledby="title desc">',
        '<title id="title">A copper vacancy hop in 2,047 atoms</title>',
        '<desc id="desc">Force evaluation and harmonic analysis are separately timed. The paired probe method nearly halves force calls. Three reflection symmetries divide the harmonic analysis into eight parts.</desc>',
    ]

    def rect(x, y, w, h, fill):
        parts.append(f'<rect x="{x}" y="{y}" width="{w:.2f}" height="{h}" fill="{fill}"/>')

    def text(x, y, s, sz=23, c=dark, bold=False, right=False, serif=False):
        font = "Georgia, DejaVu Serif, serif" if serif else "Arial, Liberation Sans, sans-serif"
        pos = "end" if right else "start"
        parts.append(
            f'<text x="{x}" y="{y}" text-anchor="{pos}" font-family="{font}" font-weight="{700 if bold else 400}" font-size="{sz}" fill="{c}">{escape(s)}</text>'
        )

    rect(0, 0, 1400, 758, bg)
    text(60, 54, "LUPINE  SCIENCE     /     RHIZO     +     REPRODUCTION STUDIES", 19, muted, True)
    text(1340, 54, "FCC COPPER     /     2,047 ATOMS", 19, muted, True, True)
    rect(60, 78, 1280, 2, dark)
    text(58, 147, "The cost of one vacancy hop", 53, serif=True)
    text(
        61,
        195,
        "Two separate measurements on the minimum and saddle of the same copper model.",
        26,
        muted,
    )
    rect(695, 242, 1.5, 400, grey)
    x, y = data["x"], data["y"]
    n = x["single_calls"] + y["single_calls"]
    m = x["paired_calls"] + y["paired_calls"]
    secs = [
        median(a + b for a, b in zip(x["seconds"][k], y["seconds"][k]))
        for k in ["individual", "paired"]
    ]
    timings = [median(t["seconds"] for t in modes[k]) for k in ["spectrum", "dense", "sectors"]]

    def row(x, y, key, num, unit, base, hi):
        color = teal if hi else dark
        text(x, y, key, 24, color, True)
        val = f"{num:,.0f}" if unit == "calls" else f"{num:.2f}"
        text(x + 565, y, f"{val} {unit}", 24, color, True, True)
        rect(x, y + 15, 565, 15, grey)
        rect(x, y + 15, 565 * num / base, 15, color)

    text(61, 262, "01    FORCE EVALUATIONS", 20, amber, True)
    text(749, 262, "02    HARMONIC ANALYSIS", 20, amber, True)
    row(61, 328, "Phonopy probes, one per call", n, "calls", n, False)
    row(61, 421, "Same probes, paired", m, "calls", n, True)
    text(61, 530, f"{100 * (1 - m / n):.1f}% fewer force calls", 34, teal, True)
    text(61, 595, f"Median time fell from {secs[0]:.2f} to {secs[1]:.2f} s.", 24)
    text(61, 630, "Both totals include two reference calls.", 23, muted)
    for j, label in enumerate(["Full spectrum", "Dense determinant", "Eight symmetry sectors"]):
        row(749, 328 + 93 * j, label, timings[j], "s", max(timings), j == 2)
    text(749, 595, f"All three give {modes['frequency_thz']:.4f} THz.", 24)
    text(749, 630, "Median time with the Hessians supplied.", 23, muted)
    rect(60, 672, 1280, 1.5, grey)
    text(
        60,
        720,
        "Three trials per method on a shared CPU. Different displacement sets feed the two tests. Timings do not add.",
        22,
        muted,
    )
    return "\n".join(parts + ["</svg>", ""])


def figure():
    copper = ROOT / "vacancy"
    return draw(
        json.loads((copper / "diagonal.json").read_text()),
        json.loads((copper / "timings/Cu8-1000.json").read_text()),
    )


if __name__ == "__main__":
    print(figure(), end="")
