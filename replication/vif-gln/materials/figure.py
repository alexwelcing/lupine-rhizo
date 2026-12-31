"""Draw the two path profiles from the verified receipt. No plotting dependencies."""

import json
import sys
from html import escape


def draw(profiles):
    dark, quiet, line, paper = "#162f3b", "#475e68", "#cbd6d5", "#fbfaf5"
    ink = {"16": "#006f72", "26": "#b34023"}
    svg = [
        '<svg xmlns="http://www.w3.org/2000/svg" width="1440" height="830" viewBox="0 0 1440 830" role="img" aria-labelledby="title desc">',
        '<title id="title">Two paths compete for one place</title>',
        '<desc id="desc">At initial coordinates omitting images one and three hides two low points for path 26. Relaxed profiles favor 26 on either grid.</desc>',
    ]

    def text(x, y, s, size=22, color=dark, weight=400, anchor="start", serif=False):
        font = "Georgia, DejaVu Serif, serif" if serif else "Arial, Liberation Sans, sans-serif"
        svg.append(
            f'<text x="{x}" y="{y}" text-anchor="{anchor}" font-family="{font}" font-size="{size}" font-weight="{weight}" fill="{color}">{escape(str(s))}</text>'
        )

    def rect(x, y, w, h, fill):
        svg.append(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{fill}"/>')

    def mark(x, y, i, solid):
        stroke = ink[i]
        fill = stroke if solid else paper
        attrs = f'fill="{fill}" stroke="{stroke}" stroke-width="3.5"'
        if i == "16":
            svg.append(f'<circle cx="{x}" cy="{y}" r="7.6" {attrs}/>')
        else:
            svg.append(f'<path d="M{x},{y - 10}l10,10 -10,10 -10,-10Z" {attrs}/>')

    rect(0, 0, 1440, 830, paper)
    text(64, 51, "LUPINE  SCIENCE     /     RHIZO     +     Z1", 19, quiet, 700)
    text(1376, 51, "Li MIGRATION      /      PERIODIC GFN1-xTB", 19, quiet, 700, "end")
    rect(64, 71, 1312, 2, dark)
    text(61, 139, "Two paths compete for one place", 49, serif=True)
    for x, i in ((1073, "16"), (1250, "26")):
        mark(x, 124, i, True)
        text(x + 22, 132, "Path " + i, 23, ink[i], 700)
    text(
        64,
        187,
        "Energy above each profile’s own minimum (meV). Open symbols mark images omitted by the three-point grid.",
        24,
        quiet,
    )
    for n, key in enumerate(("input", "relaxed")):
        x0 = 130 + 675 * n
        text(
            x0 - 64,
            255,
            ("A     Initial coordinates", "B     Relaxed coordinates")[n],
            28,
            dark,
            700,
        )
        for j in (1, 3):
            rect(x0 + j * 134 - 21, 285, 42, 300, "#efeee8")
        for val in (300, 200, 100, 0):
            y = 585 - val
            rect(x0 - 9, y, 557, 1.6, line if val else quiet)
            text(x0 - 21, y + 7, str(val), 20, quiet, 400, "end")
        for j in range(5):
            text(x0 + j * 134, 624, str(j), 21, quiet, 400, "middle")
        for i in ("16", "26"):
            p = profiles[i][key]
            points = [
                (x0 + j * 134, round(585 - e * 1000, 3)) for j, e in enumerate(p["relative_ev"])
            ]
            coords = " ".join(f"{x},{y}" for x, y in points)
            svg.append(
                f'<polyline points="{coords}" stroke="{ink[i]}" fill="none" stroke-linejoin="round" stroke-width="4"/>'
            )
        for i in ("26", "16"):
            for j, e in enumerate(profiles[i][key]["relative_ev"]):
                mark(x0 + j * 134, round(585 - e * 1000, 3), i, j % 2 == 0)
        a, b = profiles["16"][key], profiles["26"][key]
        for j, (title, field) in enumerate(
            (("Images 0, 2, 4", "three_ev"), ("All five images", "full_ev"))
        ):
            y = 687 + j * 46
            text(x0 - 64, y, title, 24, quiet)
            gap = 1000 * (b[field] - a[field])
            winner = "16" if gap > 0 else "26"
            text(
                x0 + 547,
                y,
                f"Path {winner} lower by {abs(gap):.1f} meV",
                24,
                ink[winner],
                700,
                "end",
            )
    rect(64, 760, 1312, 1, line)
    text(
        64,
        800,
        "Lower refers to the sampled maximum minus minimum. Lines connect fixed images in index order.",
        22,
        quiet,
    )
    svg.append("</svg>")
    return "\n".join(svg) + "\n"


if __name__ == "__main__":
    print(draw(json.load(sys.stdin)["extensions"]["profiles"]), end="")
