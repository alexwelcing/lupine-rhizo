"""Render the archived six-page brief with ReportLab, NumPy and DejaVu fonts."""

import json
import os
import sys
from pathlib import Path

import numpy as np
from reportlab.lib.colors import HexColor
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.pdfgen import canvas

ROOT = Path(__file__).resolve().parent
FONTS = Path(os.getenv("DEJAVU_DIR", "/usr/share/fonts/truetype/dejavu"))
for family, file in [("R", "Sans"), ("B", "Sans-Bold"), ("S", "Serif"), ("M", "SansMono")]:
    pdfmetrics.registerFont(TTFont(family, str(FONTS / f"DejaVu{file}.ttf")))
W, H = 630, 830
L, R = 45, 585
INK = "#142C38"
MUTED = "#415C69"
GREEN = "#00766C"
BLUE = "#3562B1"
ORANGE = "#AF471B"
GRID = "#CAD8DD"
LIGHT = "#F0F6F6"
PAPER = "#FFFFFF"
LINK = "https://github.com/alexwelcing/lupine-rhizo/tree/research/vif-gln-correspondence/replication/hbn-transport"
pdf = canvas.Canvas(
    sys.argv[1] if len(sys.argv) > 1 else "OrderAndHeat.pdf", pagesize=(W, H), invariant=1
)
pdf.setTitle("Isotope order and heat flow in hBN | Lupine Science")
pdf.setAuthor("Lupine Science")
pdf.setCreator("Lupine Science · Rhizo")
pdf.setSubject("Model limits on vibrational contrast and finite-length heat flow")


def line(x, y, x2, y2, color=GRID, width=0.6):
    pdf.setStrokeColor(HexColor(color))
    pdf.setLineWidth(width)
    pdf.line(x, H - y, x2, H - y2)


def rect(x, y, width, height, color):
    pdf.setFillColor(HexColor(color))
    pdf.rect(x, H - y - height, width, height, fill=1, stroke=0)


def dot(x, y, r, color):
    pdf.setFillColor(HexColor(color))
    pdf.circle(x, H - y, r, fill=1, stroke=0)


def label(x, y, s, size=10, font="R", color=INK, align="left", url=None):
    width = pdfmetrics.stringWidth(s, font, size)
    if align == "right":
        x -= width
    if align == "center":
        x -= width / 2
    if x < 0 or x + width > W - 28:
        raise ValueError((s, x + width))
    pdf.setFillColor(HexColor(color))
    pdf.setFont(font, size)
    pdf.drawString(x, H - y, s)
    if url:
        pdf.linkURL(url, (x, H - y - 2, x + width, H - y + size), relative=0, thickness=0)


def para(x, y, s, width=540, size=10.4, dy=15.2, color=INK):
    row = ""
    for word in s.split():
        new = (row + " " + word).strip()
        if pdfmetrics.stringWidth(new, "R", size) > width:
            label(x, y, row, size, "R", color)
            y += dy
            row = word
        else:
            row = new
    label(x, y, row, size, "R", color)
    return y


def header(n, section, title):
    rect(0, 0, W, 6, GREEN)
    label(L, 38, "LUPINE SCIENCE", 10.5, "B", GREEN)
    label(164, 38, "RHIZO   /   HBN    /    TRANSPORT", 9, "M", MUTED)
    label(R, 38, section, 9, "B", MUTED, "right")
    line(L, 52, R, 52)
    label(L, 96, title, 25.8, "S")
    line(L, 779, R, 779)
    label(L, 799, "RESEARCH BRIEF    /    FINITE-SHEET SIMULATIONS", 8.4, "M", MUTED)
    label(392, 799, "Evidence & code ↗", 8.6, "B", GREEN, url=LINK)
    label(R, 799, f"0{n}   /   06", 8.6, "M", MUTED, "right")


def sub(y, s):
    label(L, y, s, 14.3, "B")


def table(y, heads, rows, cols, height=26):
    rect(L, y - 16, R - L, 23, INK)
    for i, c in enumerate(heads):
        label(cols[i], y, c, 9, "B", PAPER, "right" if i else "left")
    for j, row in enumerate(rows):
        top = y + 7 + j * height
        if not j % 2:
            rect(L, top, R - L, height, LIGHT)
        for i, c in enumerate(row):
            label(
                cols[i],
                top + height * 0.64,
                c,
                10.1,
                "R" if i else "B",
                INK,
                "right" if i else "left",
            )
    line(L, top + height, R, top + height)


VIF = "https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/"
GLN = "https://github.com/constantterm/gln/blob/9924a353b78b2920c20fdf585ae0e302d6206451/ForMathlib/GroupTheory/FiniteAbelian/Characters.lean#L11-L25"
CAI = "https://doi.org/10.1103/PhysRevLett.125.085902"
YUAN = "https://doi.org/10.1038/s42005-019-0145-5"


def sources(pairs):
    x = L
    for name, url in pairs:
        if url.startswith(LINK + "/") and "." in url.rsplit("/", 1)[-1]:
            url = url.replace("/tree/", "/blob/")
        label(x, 757, name + " ↗", 9.2, "B", GREEN, url=url)
        x += pdfmetrics.stringWidth(name + " ↗", "B", 9.2) + 23


def read(name):
    return json.loads((ROOT / (name + ".json")).read_text())


opt = read("spectra/spectral")
third = read("third/summary")
precision = read("resolution")
codes = (507, 2034, 5100, 37230)


def ribbon(top, txt):
    rect(L, top, 540, 62, LIGHT)
    rect(L, top, 3.2, 62, GREEN)
    para(L + 16, top + 21, txt, width=510, size=10.2, dy=14.4)


def caption(y, txt):
    return para(L, y, txt, width=539, size=9.1, dy=13, color=MUTED)


def curve(points, color, width=2.0):
    p = pdf.beginPath()
    for i, (x, y) in enumerate(points):
        (p.moveTo if not i else p.lineTo)(x, H - y)
    pdf.setStrokeColor(HexColor(color))
    pdf.setLineWidth(width)
    pdf.drawPath(p)


def headline(heat):
    header(1, "01    /    FINDING", "Can isotope order carry more heat?")
    para(
        L,
        128,
        "In a simulated hBN monolayer, we fixed the ¹¹B fraction at half of all boron sites and varied where those atoms sat. The average of four ordered patterns carried more heat than a random arrangement at both tested lengths.",
        size=11.1,
        dy=16.3,
    )
    sub(210, "Change in apparent conductivity relative to random")

    def x(a):
        return 173 + 62 * a

    for t in range(-1, 6):
        line(x(t), 240, x(t), 395, MUTED if t == 0 else GRID, 0.9 if t == 0 else 0.45)
        label(x(t), 410, f"{t}%", 8.6, "M", MUTED, "center")
    for i, (p, length_label) in enumerate([("short", "4.01 nm"), ("long", "8.01 nm")]):
        for j, (code, col) in enumerate([("vs_random", GREEN), ("damaged_vs_random", BLUE)]):
            h = heat[p][code]["pct"]
            y = 257 + i * 87 + j * 32
            label(
                49,
                y + 3,
                length_label if not j else "6.25% errors",
                9,
                "B" if not j else "R",
                INK if not j else MUTED,
            )
            line(x(h[1]), y, x(h[2]), y, col, 1.85)
            for b in h[1:]:
                line(x(b), y - 4, x(b), y + 4, col, 1.45)
            dot(x(h[0]), y, 4.5, col)
            label(R, y + 3, f"{h[0]:+.2f}%", 10, "B", col, "right")
    caption(
        436,
        "Green shows the ordered mean. Blue shows a parent pattern with 6.25% of B sites exchanged, balanced over all four parents. Lines show paired 95% t intervals for log ratios across 12 independent seed blocks per length.",
    )
    sub(500, "A measurable difference in the model")
    para(
        L,
        528,
        "The ordered mean exceeded its random control in all 12 blocks at each length. At 8.01 nm, the mean apparent conductivity was 41.75 versus 40.23 W m⁻¹ K⁻¹. The two original pairs of spectrally distinct patterns showed no statistically resolved advantage over one another.",
    )
    ribbon(
        629,
        "The gain depends on the distance between heat reservoirs. These finite sheets include contact resistance. A laboratory improvement and a macroscopic conductivity are both unverified.",
    )
    sources(
        [
            ("Transport design", LINK + "/SAMPLING.md"),
            ("Data", LINK + "/runs.csv"),
            ("Review tests", LINK + "/REPLAY.md"),
        ]
    )
    pdf.showPage()


def shape(heat):
    header(2, "02    /    CONTROLS", "Is the pattern itself special?")
    para(
        L,
        129,
        "At 8.01 nm, arbitrary repeating tiles gained 3.09% over random. The four designs did not clearly outperform them. Shifting each tile independently cut heat flow by 3.38% against the aligned parent. These exploratory controls reuse the original seeds.",
    )

    def change(t):
        v, lo, hi = t["pct"]
        return f"{v:+.2f}   [{lo:+.2f}, {hi:+.2f}]"

    row = []
    for name, contrast in [
        ("Ordered vs random", "vs_random"),
        ("A₁ vs A₂", "pair_A"),
        ("B₁ vs B₂", "pair_B"),
        ("Ordered vs random tile", "ordered_vs_tile"),
        ("Tile vs random", "tile_vs_random"),
        ("Shifted domains vs random", "mosaic_vs_random"),
        ("Same baths, ordered interior", "cycled_vs_bath_matched"),
    ]:
        row.append(
            [name]
            + [
                change(heat[p].get(contrast) or heat[p]["exploratory"][contrast])
                for p in ["short", "long"]
            ]
        )
    table(221, ["Paired difference (%)", "4.01 nm", "8.01 nm"], row, [54, 397, 574], 23)
    caption(
        414,
        "A compares 507 to 2034, B compares 5100 to 37230 (97.5% intervals per length, others 95%). A random tile repeats a uniform draw of eight heavy sites in 4 × 4. Shifted domains use a new origin per tile of one parent. The last row holds the reservoir masses fixed.",
    )
    sub(496, "Where the temperature drop occurs")
    prof = heat["long"]["profiles"]

    def y(v):
        return 658 - (v - 250) * 1.18

    for t in [250, 300, 350]:
        line(85, y(t), 573, y(t))
        label(77, y(t) + 3, f"{t} K", 8.4, "M", MUTED, "right")
    for s, e in [(0, 4), (32, 36)]:
        rect(85 + 488 * s / 64, 521, 488 * (e - s) / 64, 140, LIGHT)
    for series, color, weight in [
        (prof["random"], ORANGE, 2.3),
        (np.mean([prof[str(c)] for c in codes], axis=0), GREEN, 1.3),
    ]:
        curve([(85 + 488 * (j + 0.5) / 64, y(v)) for j, v in enumerate(series)], color, weight)
    label(86, 531, "Hot", 8.4, "B", INK)
    label(331, 531, "Cold", 8.4, "B", INK)
    label(573, 531, "Periodic 16.03 nm box", 8.7, "R", MUTED, "right")
    caption(
        685,
        "Mean kinetic temperature by column at the longer length. The ordered (green) and random (orange) profiles nearly overlap. Each half of the box carries heat. The conductivity calculation uses the imposed 100 K reservoir difference.",
    )
    sources(
        [
            ("Contact controls", LINK + "/CONTACTS.md"),
            ("Domains", LINK + "/MOSAIC.md"),
            ("Profiles", LINK + "/transport.json"),
            ("Dynamics", LINK + "/sheet.cpp"),
        ]
    )
    pdf.showPage()


def defects():
    header(3, "03    /    DISORDER", "Losing order one exchange at a time")
    para(
        L,
        128,
        "The two original hBN pairs match in every translated one-, two- and three-site count. A four-site motif separates them. Random placement errors weaken that information at a rate we can calculate exactly.",
    )
    sub(203, "Fraction of the ideal contrast remaining")

    def x(p):
        return 92 + 463 * p / 0.25

    def y(t):
        return 395 - 155 * t

    for a in [0, 0.25, 0.5, 0.75, 1]:
        label(80, y(a) + 3, f"{a * 100:.0f}%", 8.9, "M", MUTED, "right")
        line(x(0), y(a), x(0.25), y(a))
    for a in [0, 0.05, 0.1, 0.15, 0.2, 0.25]:
        label(x(a), 413, f"{100 * a:.0f}%", 8.9, "M", MUTED, "center")
    arr = opt["attenuation"]["maxent"]
    for name, col, values in [
        ("Four-site signal", GREEN, [r["retention"] for r in arr]),
        (
            "Mirror test",
            ORANGE,
            [opt["mirror_64_Ry"][f"maxent_{r['mismatch']:g}"]["both_pass"] for r in arr],
        ),
    ]:
        pts = [
            (x(row["mismatch"]), y(v))
            for row, v in zip(arr, values, strict=True)
            if row["mismatch"] <= 0.25
        ]
        curve(pts, col)
        for px, py in pts:
            dot(px, py, 3.15, col)
        label(317, 277 if col == GREEN else 373, name, 9.4, "B", col)
    label(320, 435, "Expected share of boron sites misplaced", 9.2, "B", MUTED, "center")
    caption(
        461,
        "Green tracks the mean motif contrast at fixed composition. Orange is the probability that two independently perturbed mirror endpoints still pass the original count test. Segments join calculated scenarios.",
    )
    sub(525, "Counting and detecting are different tests")
    para(
        L,
        551,
        "At 5% mean misplacement, 69.6% of the motif contrast remains. The mirror decision survives only 40.4% of the time. Sinan Gökmen’s VIF argument applies when the symmetry and counts hold. Rhizo must recheck both before splitting the calculation.",
    )
    para(
        L,
        640,
        "Finite characters from GLN let us measure periodic motion even after disorder breaks the exact repeat. In 12 × 12 sheets, shifts between adjacent tiles nearly erased the distinction. Forcing a repeat changed 117 of 640 classifications across two force models at 8 cm⁻¹ broadening.",
    )
    sources(
        [
            ("Lean proof", LINK + "/theory"),
            ("Domain study", LINK + "/domains"),
            ("Gökmen’s VIF", VIF + "lean/VifGeneral/Rooms.lean"),
            ("GLN characters", GLN),
        ]
    )
    pdf.showPage()


def optics():
    header(4, "04    /    EXPERIMENTAL WIDTHS", "How much optical contrast remains?")
    para(
        L,
        127,
        "First-principles frequency differences above 5 cm⁻¹ compare the same sorted rank in different ideal sheets. Only a small fraction of the electric response is concentrated at that rank. We compared the whole spectrum after broadening.",
    )
    sub(203, "Integrated optical contrast at 5% mean misplacement")
    labels = [
        ("2.02", "Ideal TO calculation"),
        ("7", "Natural bulk infrared"),
        ("7.6", "Mixed bulk Raman"),
        ("21", "Supported monolayer"),
    ]
    for i, (key, name) in enumerate(labels):
        y = 242 + i * 53
        label(L, y + 4, name, 10, "B")
        label(L, y + 19, key + " cm⁻¹", 9, "R", MUTED)
        for j, (pair, col) in enumerate([("A", GREEN), ("B", BLUE)]):
            v = 100 * opt["fine"]["profiles"][f"G2_L{key}"]["TV"][pair]["maxent_0.05"]
            rect(238, y + j * 16 - 5, 90 * v, 10, col)
            label(245 + 90 * v, y + 3 + j * 16, f"{v:.3f}%", 9, "M", col)
    label(245, 452, "Pair A", 9.4, "B", GREEN)
    label(308, 452, "Pair B", 9.4, "B", BLUE)
    caption(
        479,
        "Half the integrated absolute difference in ensemble dipole profiles at 64 Ry. A 2 cm⁻¹ Gaussian instrument width is assumed. The four Lorentzian widths are alternative stress cases. They come from different samples or calculations.",
    )
    sub(541, "A broad line changes the experimental question")
    para(
        L,
        568,
        "Cassabois et al. fitted a total infrared linewidth near 21 cm⁻¹ on graphite. The same paper calculated an anharmonic contribution of about 2 cm⁻¹ for the ideal transverse optical mode. Using the total width leaves less than half a percent contrast here.",
    )
    para(
        L,
        654,
        "A calibrated instrument may resolve a small profile difference even with overlapping lines. A synthetic readout was sensitive to a 3.5 cm⁻¹ registration shift. The optical study supplies no measured detection limit.",
    )
    sources(
        [
            ("Cassabois et al.", "https://doi.org/10.1103/PhysRevX.12.011057"),
            ("Disorder model", LINK + "/spectra"),
            ("Width sources", LINK + "/REFERENCES.md"),
        ]
    )
    pdf.showPage()


def damping(heat):
    header(5, "05    /    ANHARMONICITY", "What vibration scattering changes")
    para(
        L,
        128,
        "We tested anharmonicity in two ways. The first predicts a width for each bright mode using the cubic derivatives of the empirical potential. The second follows heat flow through the full nonlinear energy surface.",
    )
    sub(205, "Mode-specific broadening at 300 K")
    rows = []
    for i, key in enumerate(["507", "5100"]):
        g = third["24"]["tv"][key]
        rows.append(
            ["AB"[i], f"{100 * g[0]:.2f}%", f"{100 * g[2]:.2f}%", f"{100 * (1 - g[2] / g[0]):.1f}%"]
        )
    table(
        244, ["Pair", "Instrument only", "With cubic decay", "Reduction"], rows, [55, 295, 442, 572]
    )
    caption(
        327,
        "Integrated dipole contrast using Tersoff modes on a 24 × 24 partner mesh. The numerical energy delta uses a 12 cm⁻¹ standard deviation. Both columns include the same 2 cm⁻¹ Gaussian instrument width.",
    )
    para(
        L,
        385,
        "These widths include phonon splitting and combination with in-plane and out-of-plane partners. Changes in the integration mesh shift the contrast less than the scattering itself. The calculation neglects frequency shifts and off-diagonal damping.",
    )
    sub(474, "Does the thermal result require anharmonicity?")
    rows = []
    for name in ["linear32", "linear64", "weak", "wide", "step"]:
        item = heat[name]["vs_random"]
        v, lo, hi = item["pct"]
        rows.append(
            [
                {
                    "linear32": "Harmonic, 4.01 nm",
                    "linear64": "Harmonic, 8.01 nm",
                    "weak": "Half temperature drive",
                    "wide": "Twice the sheet width",
                    "step": "Smaller time step",
                }[name],
                str(item["n"]),
                f"{v:+.2f}%",
                f"[{lo:+.2f}, {hi:+.2f}]%",
            ]
        )
    table(
        514,
        ["Ordered vs random", "Seed blocks", "Change", "95% interval"],
        rows,
        [55, 328, 421, 571],
        24,
    )
    caption(
        669,
        "On the same eight seeds at 8.01 nm, nonlinear forces reduce the gain from 5.52% to 3.68%. The last three controls cycle the four parents at 4.01 nm. This potential misses the absolute optical line by hundreds of cm⁻¹. Its widths are kept separate from PBE.",
    )
    sources(
        [
            ("Cubic method", LINK + "/SCATTERING.md"),
            ("Independent check", LINK + "/BLOCH-ORACLE.md"),
            ("Heat controls", LINK + "/transport.json"),
        ]
    )
    pdf.showPage()


def measurement():
    header(6, "06    /    TRANSLATION", "What would establish a real gain?")
    para(
        L,
        128,
        "The published work shows an effect of isotope enrichment. To isolate order, compare material with the same isotope fraction and independently verify how the sites are arranged. Neither reference experiment measured this contrast.",
    )
    sub(205, "How a small change can hide in thermoreflectance")
    rows = []
    for p in [1.0, 1.5, 2.0, 3.0, 5.0]:
        v = precision["challenge"][str(p)]
        rows.append(
            [
                f"+{p:g}%",
                f"{v['rms_signal']:.6f}",
                f"{v['best_spot_pct']:+.2f}%",
                f"{100 * v['rms_after_over_before']:.1f}%",
            ]
        )
    table(
        244,
        ["Injected gain", "RMS change", "Spot radius shift", "RMS left"],
        rows,
        [54, 275, 452, 572],
        24,
    )
    caption(
        395,
        "Numerical challenge in the geometry of Yuan’s bulk transient. A smaller pump spot can mimic most of the normalized signal change from increasing radial conductivity. These entries do not extrapolate the short-sheet results to a bulk flake.",
    )
    sub(480, "Three requirements for the next comparison")
    for i, (lead, txt) in enumerate(
        [
            (
                "Control order",
                "Verify isotope fraction, four-site order and domain registration independently. Include a generic repeated pattern and a random sample.",
            ),
            (
                "Control geometry",
                "Match layer count, suspended length, strain, edge quality and contacts. Resolve more than two lengths and measure the temperature profile.",
            ),
            (
                "Calibrate the signal",
                "Use blind paired measurements, record spot sizes and shared errors, then estimate between-device scatter before fixing the sample size.",
            ),
        ]
    ):
        top = 517 + i * 65
        label(L, top, lead, 10, "B", GREEN)
        para(182, top, txt, 395, 10, 14)
    line(L, 705, R, 705)
    label(L, 725, "Current conclusion", 9.5, "B", INK)
    label(174, 725, "A finite-sheet simulation result worth an independent test.", 9.5, "R", INK)
    sources(
        [
            ("Yuan et al.", YUAN),
            ("Cai et al.", CAI),
            ("Measurement plan", LINK + "/MEASUREMENT.md"),
            ("Independent audit", LINK + "/INDEPENDENT.md"),
        ]
    )
    pdf.showPage()


if __name__ == "__main__":
    panels = read("transport")["panels"]
    headline(panels)
    shape(panels)
    defects()
    optics()
    damping(panels)
    measurement()
    pdf.save()
