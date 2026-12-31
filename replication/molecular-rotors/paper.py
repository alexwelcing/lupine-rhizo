"""Render the archived three-page note with ReportLab, NumPy and DejaVu fonts."""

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
LINK = "https://github.com/alexwelcing/lupine-rhizo/tree/research/vif-gln-correspondence/replication/molecular-rotors"
DOI = "https://doi.org/10.1038/nature05037"
SI = "https://www.columbia.edu/~lv2117/SIs/VenkataramanNature2006SI.pdf#page=6"
pdf = canvas.Canvas(sys.argv[1] if len(sys.argv) > 1 else "Rotor.pdf", pagesize=(W, H), invariant=1)
pdf.setTitle("Two rings, 72 modes | Lupine Science")
pdf.setAuthor("Lupine Science")
pdf.setCreator("Lupine Science · Rhizo")
pdf.setSubject("Symmetry and relative electronic energies of 4,4′-diaminobiphenyl")
follow = json.loads((ROOT / "followup.json").read_text())
trials = json.loads((ROOT / "timing.json").read_text())["trials"]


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
    label(164, 38, "RHIZO   /   MOLECULAR MATERIALS", 9, "M", MUTED)
    label(R, 38, section, 9, "B", MUTED, "right")
    line(L, 52, R, 52)
    label(L, 96, title, 27.5, "S")
    line(L, 779, R, 779)
    label(L, 799, "METHODS NOTE    /    RESEARCH CORRESPONDENCE", 8.4, "M", MUTED)
    label(392, 799, "Evidence & code ↗", 8.6, "B", GREEN, url=LINK)
    label(R, 799, f"0{n}   /   03", 8.6, "M", MUTED, "right")


def sub(y, s):
    label(L, y, s, 14.3, "B")


def model(x, y, pose, scale=25):
    v = np.deg2rad(32.0)
    a = np.deg2rad(-14.0)
    rot = np.array([[1, 0, 0], [0, np.cos(v), np.sin(v)], [0, -np.sin(v), np.cos(v)]])
    rot = rot @ np.array([[np.cos(a), np.sin(a), 0], [-np.sin(a), np.cos(a), 0], [0, 0, 1]])
    with np.load(ROOT / "structures.npz") as ar:
        z = ar["numbers"]
        pos = ar[pose]
    p = (pos - pos.mean(0)) @ rot * scale + [x, y, 0]
    for i, j in zip(*np.triu_indices(len(p), 1), strict=True):
        if np.linalg.norm(pos[i] - pos[j]) < (1.21 if 1 in (z[i], z[j]) else 1.65):
            line(
                *p[i, :2],
                *p[j, :2],
                GREEN if (i, j) == (0, 13) else "#697F89",
                3.6 if (i, j) == (0, 13) else 1.65,
            )
    for i in np.argsort(p[:, 2]):
        px, py = p[i, :2]
        r = {1: 3.6, 7: 7.0, 6: 6.0}[z[i]]
        dot(px, py, r + 1, "#9AAFB6" if z[i] == 1 else LIGHT)
        dot(px, py, r, {1: PAPER, 6: INK, 7: BLUE}[z[i]])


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


def page_one():
    header(1, "01    /    THE QUESTION", "Two rings, 72 modes")
    para(
        L,
        124,
        "Can Rhizo use molecular symmetry to halve the gradient calls for a vibrational Hessian when an electronic perturbation reaches the other end of the molecule?",
        size=12.3,
        dy=18,
    )
    rect(L, 167, 540, 177, LIGHT)
    model(200, 248, "minimum", 24)
    label(367, 202, "4,4′-Diaminobiphenyl", 13, "B")
    label(367, 222, "C₁₂H₁₂N₂   ·   26 atoms   ·   singlet", 10, "R", MUTED)
    para(
        367,
        249,
        "The central bond joins two aromatic rings. The computed inter-ring twist at this local minimum is 39.26°.",
        197,
        10.1,
        15,
    )
    for i, (s, col) in enumerate((("C", INK), ("H", PAPER), ("N", BLUE))):
        px = 372 + i * 47
        dot(px, 315, 5, "#91ABB5")
        dot(px, 315, 4.4, col)
        label(px + 10, 319, s, 9.3, "B")
    label(62, 328, "GFN2-xTB reference geometry   /   projected view", 8.2, "R", MUTED)
    sub(381, "The result that transfers from copper")
    para(
        L,
        405,
        "Rhizo can save force calls by identifying equivalent displacements. Here it rotates the entire electronic gradient from one ring to the other. The copper shortcut based on spatially disjoint force responses would need a separate justification.",
    )
    table(
        484,
        ["Three geometries", "Gradient calls", "Median time", "Paired wins"],
        [
            ["Direct differences", "468", "30.46 s", "0 / 6"],
            ["Twofold rotation", "234", "13.47 s", "6 / 6"],
        ],
        [55, 323, 458, 574],
    )
    para(
        L,
        567,
        "The largest change among all 72 signed wavenumbers at any pose was 2.68 × 10⁻⁹ cm⁻¹ or less. Timings cover the single-thread gradient-to-spectrum calculation. Each trial used the same three inputs. The call count is the more portable result.",
        size=10.2,
    )
    sub(643, "A separate question about the physics")
    para(
        L,
        666,
        "Columbia’s junction study calculated a 34° gas-phase angle. Our first model differs by 5.26°. Changing the electronic method moves the torsional energies closer to the paper at both endpoints. The larger remaining difference is 0.314 kcal/mol at 0°.",
    )
    label(L, 737, "Venkataraman et al.  ·  Nature 442, 904–907 (2006)  ↗", 9.3, "B", GREEN, url=DOI)
    label(
        L,
        756,
        "Molecule 4   /   We test the isolated molecule. The paper measured conductance in a gold junction.",
        9,
        "R",
        MUTED,
    )
    pdf.showPage()


def page_two():
    header(2, "02    /    METHODS", "What the rotation buys")
    para(
        L,
        125,
        "The nitrogen atoms are 9.85 Å apart at the reference minimum. The largest absolute entry in their cross-Hessian block is 0.294 eV/Å². A calculation that discards this distant response would change the matrix.",
    )
    sub(199, "Keep the full response to every probe")
    para(
        L,
        222,
        "For 78 Cartesian directions and both signs, the direct stencil evaluates 156 gradients per pose. The twofold rotation exchanges the rings, preserves species and reverses x and y. It pairs every signed displacement with exactly one other displacement.",
    )
    rect(L, 277, 540, 56, LIGHT)
    label(61, 299, "g(X + h R eⱼ) = R g(X + h eⱼ)", 12.4, "B", GREEN)
    label(
        61,
        319,
        "R includes the atom permutation. The relation assumes RX = X and an invariant energy.",
        9.3,
        "R",
        MUTED,
    )
    para(
        L,
        358,
        "We difference at ±0.001 Å and compare unsymmetrized matrices before projecting out six rigid motions. A separate momentum-elimination calculation checks all 72 modes. The maximum raw matrix disagreement was 6.80 × 10⁻¹¹ eV/Å² or less.",
    )
    sub(428, "Primary timing pairs")
    label(585, 427, "Seconds for three geometries", 9.1, "R", MUTED, "right")
    for j in range(0, 36, 5):
        x = 99 + j * 13
        line(x, 451, x, 578, GRID, 0.5)
        label(x, 594, str(j), 8.3, "M", MUTED, "center")
    for i in range(6):
        y = 461 + i * 21
        label(54, y + 3, f"0{i + 1}", 8.5, "M", MUTED)
        t = {d["arm"]: d["wall"] for d in trials if d["pair"] == i}
        a, b = [99 + t[k] * 13 for k in ("orbit", "direct")]
        line(a, y, b, y, "#AABDC5", 2)
        dot(a, y, 4.2, GREEN)
        dot(b, y, 4.2, INK)
    for x, s, c in ((53, "Rotation", GREEN), (147, "Direct", INK)):
        dot(x, 616, 4, c)
        label(x + 10, 619, s, 9.3, "B", c)
    label(
        585,
        619,
        "Ratio of medians  2.26×    /    individual pairs  1.24–2.44×",
        9.1,
        "R",
        MUTED,
        "right",
    )
    sub(660, "When the shortcut must stop")
    para(
        L,
        683,
        "Move one nitrogen by 0.014 Å. The detector switches to 156 calls and recovers the direct matrix. Forcing the old symmetry shifts one wavenumber by 70.20 cm⁻¹ even though the mode signs still agree. The displaced spectrum is a curvature diagnostic.",
    )
    para(
        L,
        744,
        "The primary run shared the host with other calculations. A second series after those jobs finished gave 22.07 vs 11.09 s (1.99×), with six wins. Both series exclude optimization, I/O, external checks and PBE.",
        size=8.8,
        dy=13,
        color=MUTED,
    )
    pdf.showPage()


def page_three():
    header(3, "03    /    INTERPRETATION", "A second way to twist")
    para(
        L,
        124,
        "Following the unstable mode near 90° led to a second minimum. Its terminal amines tilt in a different relative direction. The two arrangements have nearly identical inter-ring angles and small electronic energy differences.",
    )
    sub(197, "Rotation profile at GFN2-xTB")
    label(R, 197, "Energy relative to the 39.26° reference", 9, "R", MUTED, "right")
    x0 = 81
    y0 = 356
    for tick in (0, 0.5, 1, 1.5, 2):
        y = y0 - 53 * tick
        line(x0, y, 569, y)
        label(71, y + 3, f"{tick:.1f}", 8.3, "M", MUTED, "right")
    label(48, 227, "kcal/mol", 8.7, "R", MUTED)
    for deg in range(0, 91, 15):
        label(x0 + deg * 488 / 90, 374, f"{deg}°", 8.4, "R", MUTED, "center")
    profile = follow["scan"]
    for k, color in (("cis", GREEN), ("trans", ORANGE)):
        coords = [
            (x0 + t * 488 / 90, y0 - e * 53)
            for t, e in zip(profile["degrees"], profile[k]["relative_profile"], strict=True)
        ]
        for a, b in zip(coords[:-1], coords[1:], strict=True):
            line(*a, *b, color, 1.4)
        for x, y in coords:
            dot(x, y, 2.55 if k == "cis" else 1.4, color)
    dot(54, 399, 4, GREEN)
    label(64, 402, "Reference", 9.1, "B", GREEN)
    dot(146, 399, 4, ORANGE)
    label(156, 402, "Opposite amine", 9.1, "B", ORANGE)
    label(
        R,
        402,
        "19 relaxed points per branch. The curves nearly coincide.",
        9.1,
        "R",
        MUTED,
        "right",
    )
    table(
        443,
        ["Energy cost (kcal/mol)", "GFN2-xTB", "PBE, fixed", "Published PBE"],
        [
            ["Planar rings", "2.067", "1.286", "1.6"],
            ["Perpendicular rings", "2.232", "2.690", "2.6"],
        ],
        [55, 315, 426, 574],
    )
    para(
        L,
        526,
        "Our PBE/6-311G** single points use the three original xTB geometries. The source uses its own minimum. Grid refinement changed each cost by less than 0.024 kcal/mol. The planar discrepancy remains unresolved.",
    )
    sub(598, "What the additional checks establish")
    para(
        L,
        622,
        "A free Newton step shifted the perpendicular pose to 89.95°. Each refined saddle has one unstable mode. All four downhill releases ended at local minima with 72 positive modes. A separate amine inversion start also found the second minimum.",
    )
    para(
        L,
        681,
        "The second geometry lies lower by 0.0159 kcal/mol at xTB and 0.0146 kcal/mol at fixed-pose PBE. Both gaps are small compared with RT ≈ 0.59 kcal/mol at 298 K. Determining populations would require free energies and a fuller conformer search.",
    )
    label(L, 748, "Columbia supplement, pp. 5–6  ↗", 9.1, "B", GREEN, url=SI)
    label(R, 748, "Next test   /   relax both orientations at PBE", 9.1, "B", GREEN, "right")
    pdf.showPage()


page_one()
page_two()
page_three()
pdf.save()
