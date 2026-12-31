"""Render the archived six-page note with ReportLab, NumPy and DejaVu fonts."""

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
LINK = "https://github.com/alexwelcing/lupine-rhizo/tree/research/vif-gln-correspondence/replication/rotor-observables"
DOI = "https://doi.org/10.1038/nature05037"
SI = "https://www.columbia.edu/~lv2117/SIs/VenkataramanNature2006SI.pdf#page=6"
pdf = canvas.Canvas(
    sys.argv[1] if len(sys.argv) > 1 else "HiddenCrossing.pdf", pagesize=(W, H), invariant=1
)
pdf.setTitle("What a total count conceals | Lupine Science")
pdf.setAuthor("Lupine Science")
pdf.setCreator("Lupine Science · Rhizo")
pdf.setSubject("Symmetry and relative electronic energies of 4,4′-diaminobiphenyl")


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
    label(L, 96, title, 25.8, "S")
    line(L, 779, R, 779)
    label(L, 799, "MANUSCRIPT FOR REVIEW     /     HARMONIC MODEL", 8.4, "M", MUTED)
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
CURVE = np.array(json.loads((ROOT / "curves.json").read_text()))
TRANSFER = json.loads((ROOT / "transfer.json").read_text())
TAG = "#534B84"


def plot(top, height, tag=False):
    left, right = 86.0, 568.0

    def x(t):
        return left + t * (right - left)

    def y(v):
        return top + height * (689 - v) / 28

    for level in range(662, 690, 5):
        line(
            left,
            y(level),
            right,
            y(level),
            GRID if level != 672 else MUTED,
            0.55 if level != 672 else 1.0,
        )
        label(left - 9, y(level) + 3, str(level), 8.6, "M", MUTED, "right")
    label(45, top - 3, "cm⁻¹", 9, "R", MUTED)
    for i in range(6):
        label(x(i / 5), top + height + 13, f"{i / 5:.1f}", 8.4, "M", MUTED, "center")
    for col, c in [(3, INK), (4, TAG)] if tag else [(1, GREEN), (2, ORANGE)]:
        path = pdf.beginPath()
        for n, row in enumerate(CURVE):
            (path.moveTo if n == 0 else path.lineTo)(x(row[0]), H - y(row[col]))
        pdf.setStrokeColor(HexColor(c))
        pdf.setLineWidth(2.15)
        pdf.drawPath(path)
        for row in CURVE[[0, -1]]:
            dot(x(row[0]), y(row[col]), 3.7, c)
    if not tag:
        for t, c in ((0.119553394, ORANGE), (0.394350591, GREEN)):
            dot(x(t), y(672), 4.2, PAPER)
            dot(x(t), y(672), 2.6, c)
        a, b = x(0.1871334), y(674.228)
        line(a, b, a + 27, b - 43, INK, 0.8)
        dot(a, b, 4.4, PAPER)
        dot(a, b, 3, INK)
        label(a + 32, b - 44, "674.23 cm⁻¹", 10.5, "B")
        label(a + 32, b - 30, "t ≈ 0.187", 8.8, "R", MUTED)
        label(x(0.98), y(672) - 6, "672 threshold", 8.3, "B", MUTED, "right")
    label(left, top + height + 31, "D on sites 6 and 19", 8.9, "B", MUTED)
    label(right, top + height + 31, "D on sites 7 and 20", 8.9, "B", MUTED, "right")
    label((left + right) / 2, top + height + 31, "Mass interpolation  t", 9.1, "R", MUTED, "center")


def first():
    header(1, "01    /    PREDICTION", "What a total count conceals")
    para(
        L,
        124,
        "In a molecular model of 4,4′-diaminobiphenyl, two placements of deuterium give the same number of vibrations below 672 cm⁻¹. Symmetry shows that two of the vibrations must exchange order.",
        size=12,
        dy=17.3,
    )
    rect(L, 192, 540, 83, LIGHT)
    label(59, 213, "THE DECISION THAT CAME FROM SINAN GÖKMEN’S VIF WORK", 9.4, "B", GREEN)
    para(
        59,
        235,
        "Retain the count in each symmetry sector. Gökmen’s formal results tell us why adding them can erase the evidence of a crossing. We used his criterion to choose the isotope comparison before examining the path between its endpoints.",
        510,
        9.7,
        14.2,
    )
    dot(55, 307, 4, GREEN)
    label(66, 310, "Even mode  ·  axial", 9.2, "B", GREEN)
    dot(202, 307, 4, ORANGE)
    label(213, 310, "Odd mode  ·  transverse", 9.2, "B", ORANGE)
    label(R, 310, "GFN2-xTB   /   harmonic", 9.3, "R", MUTED, "right")
    plot(335, 185)
    table(
        596,
        ["D sites", "Even below 672", "Odd below 672", "Total below 672"],
        [["6, 19", "12", "11", "23"], ["7, 20", "13", "10", "23"]],
        [58, 286, 424, 573],
    )
    para(
        L,
        681,
        "The dots on the horizontal line mark distinct threshold contacts. The dark dot is a separate event where the two frequencies coincide. Only the endpoints represent physical isotope assignments. Intermediate masses define a computational path.",
    )
    label(
        L,
        748,
        "Sinan Gökmen  /  VIF notes, section 1  ↗",
        9.1,
        "B",
        GREEN,
        url=VIF + "notes/one_law.md#L5-L25",
    )
    label(R, 748, "Lupine Science  ·  independent application", 9.1, "R", MUTED, "right")
    pdf.showPage()


def second():
    header(2, "02    /    PROOF", "From a theorem to an experiment")
    para(
        L,
        123,
        "The molecule has 26 atoms. A half-turn exchanges its rings. Deuterating a matched hydrogen on each ring preserves this symmetry. The experiment transfers both labels from a pair adjacent to the bridge to the next pair along the rings.",
    )
    sub(193, "1   Keep the representation")
    para(
        L,
        217,
        "Write R for the orthogonal site exchange and Cartesian rotation. The two characters of the order-two group give projectors (I + R)/2 and (I − R)/2. Each sector has 39 coordinates. Removing two even and four odd rigid motions leaves 37 and 35 internal modes.",
    )
    label(L, 272, "GLN   /   finite-group character identity ↗", 9, "B", GREEN, url=GLN)
    sub(311, "2   Apply Gökmen’s path criterion twice")
    rect(L, 332, 540, 53, LIGHT)
    label(60, 354, "A(t) = K − ν² M(t)        M(t) = (1 − t) M₀ + t M₁", 13.3, "S")
    label(
        60,
        373,
        "K is the converted force matrix. M is positive and diagonal. Here ν = 672 cm⁻¹.",
        9.1,
        "R",
        MUTED,
    )
    para(
        L,
        410,
        "The negative index of each block counts levels below the threshold. Including rigid modes, (14, 15) becomes (15, 14). The global index of 29 permits a gap-preserving deformation among unrestricted symmetric matrices. Gökmen’s symmetry theorem rules it out when the two sectors remain separate.",
    )
    para(
        L,
        485,
        "His path theorem forces at least one hit per sector. Separately, the 15th ordered level of each full block lies on opposite sides at the two ends. Continuous ordered frequencies must therefore coincide somewhere. Their intersection need not occur at 672 cm⁻¹.",
    )
    label(
        L,
        547,
        "Gökmen   /   path_touches ↗",
        9.1,
        "B",
        GREEN,
        url=VIF + "lean/VifGeneral/Rooms.lean#L98-L104",
    )
    label(
        259,
        547,
        "same_room_species ↗",
        9.1,
        "B",
        GREEN,
        url=VIF + "lean/VifGeneral/Rooms.lean#L437-L449",
    )
    label(R, 547, "Lean extension ↗", 9.1, "B", GREEN, "right", LINK + "/theory")
    sub(588, "3   Challenge the endpoint choice")
    para(
        L,
        612,
        "We screened all 15 pair transfers on 3,976 integer thresholds. Of 59,640 combinations, 105 had cancelling changes. We froze the largest endpoint clearance, 3.756 cm⁻¹, before evaluating interiors. This is an exploratory selection on one molecule.",
    )
    para(
        L,
        674,
        "For the rounded matrix, exact leading-minor signs verify the endpoint indices. Six changing coordinates per sector give a determinant of degree at most six. Rational root isolation gives one contact per sector, at t ≈ 0.119553 and 0.394351.",
    )
    para(
        L,
        741,
        "Lean checks implications given matrix hypotheses. A separate integer calculation supplies the counts. Neither proof authenticates the underlying electronic model.",
        size=9,
        dy=13,
        color=MUTED,
    )
    pdf.showPage()


def third():
    header(3, "03    /    FAILURE CONTROL", "When one isotope matters")
    para(
        L,
        126,
        "Replace just one nitrogen with ¹⁵N. The geometry and force matrix are unchanged in this model. The nuclear masses no longer commute with the half-turn, so the two symmetry sectors can mix.",
        size=11.2,
        dy=16,
    )
    # Resolution of the narrow avoided crossing uses a direct generalized solve.
    from pencil import full, spectrum, split
    from reduction import placements

    k = full(split("primary")[0])
    a, b = placements("tag")
    j, last = placements("force")

    def xy(t, v):
        return 87 + (t - 0.12) * 480 / 0.05, 393 - (v - 671.35) * 167 / 2.55

    for tick in [671.5, 672, 672.5, 673, 673.5]:
        px, py = xy(0.12, tick)
        line(px, py, 567, py, GRID)
        label(77, py + 3, f"{tick:.1f}", 8.5, "M", MUTED, "right")
    for t in np.linspace(0.12, 0.17, 6):
        label(xy(t, 672)[0], 405, f"{t:.2f}", 8.3, "M", MUTED, "center")
    label(L, 213, "cm⁻¹", 9, "R", MUTED)
    label(86, 197, "One ¹⁵N   /   coupled levels", 9.4, "B", TAG)
    label(R, 197, "Dashed   /   artificially averaged N masses", 9, "R", MUTED, "right")
    for u, v, c, dash in [(j, last, "#89979E", True), (a, b, TAG, False)]:
        grid = np.linspace(0.12, 0.17, 181)
        points = np.array([spectrum(k, (1 - t) * u + t * v)[28:30] for t in grid])
        for row in points.T:
            pdf.setDash([3, 2] if dash else [])
            for index in range(len(row) - 1):
                if dash and index % 4 >= 2:
                    continue
                line(
                    *xy(grid[index], row[index]),
                    *xy(grid[index + 1], row[index + 1]),
                    c,
                    1.25 if dash else 2,
                )
        pdf.setDash([])
    label(326, 425, "Mass interpolation  t", 9.3, "R", MUTED, "center")
    rect(L, 450, 540, 62, LIGHT)
    label(60, 475, "0.190 < minimum separation < 0.200 cm⁻¹", 14.7, "B", TAG)
    label(
        60,
        497,
        "Ranks 29 and 30, rigid modes included. The bound covers the entire rounded path.",
        9.6,
        "R",
        MUTED,
    )
    para(
        L,
        542,
        "The verifier covers the mass path with 29 intervals. Coordinatewise mass bounds sandwich the shifted matrices in each interval. Integer inertia at two rational separators proves the lower bound. One witness at t = 0.1452 gives the upper bound.",
    )
    sub(615, "Why a plausible shortcut fails")
    para(
        L,
        639,
        "Replacing the two nitrogen masses by their average makes the rotation exact again and produces a spurious crossing. The global threshold count is wrong at just one of 1,001 grid points. A 99.9% agreement score would hide the change of physical interpretation.",
    )
    para(
        L,
        708,
        "Restoring both nitrogen masses and the original isotope pairs reinstates the symmetry. The study uses coupled counts for mismatched masses and restricts the symmetry theorem to the invariant force model.",
        size=9.8,
        dy=14.1,
        color=MUTED,
    )
    pdf.showPage()


def carbon_page():
    header(4, "04    /    CARBON TEST", "Which carbon opens the largest gap?")
    para(
        L,
        126,
        "A single ¹³C label mixes the two sectors. At the crossing, each mode gives a displacement vector on the labelled atom. Can those two vectors tell us which substitution will split the modes most?",
    )
    sub(187, "A failed prediction")
    para(
        L,
        211,
        "First-order theory predicts a gap proportional to the absolute dot product of the two vectors. At site 2 they are almost perpendicular. The predicted gap drops from 3.02 to 0.15 cm⁻¹ when direction is included. The full calculation gives 0.09. But the rule picks site 3 as the strongest. GFN2 gives site 0.",
    )
    sub(291, "Allow the modes to change shape")
    para(
        L,
        315,
        "We added four response vectors to the two crossing modes. Each mode can now change as the deuterium masses move and as one carbon gains mass. We froze the predictions before solving the full carbon problems in a second model, GFN1-xTB.",
    )
    data = json.loads((ROOT / "challenge.json").read_text())
    estimates = json.loads((ROOT / "response.json").read_text())
    label(L, 384, "MINIMUM GAP   /   cm⁻¹      ·      0.08 ≤ t ≤ 0.30", 9.4, "B", GREEN)
    rows = []
    for i in range(6):
        v = [str(i) + ("   bridge" if i == 0 else "   amine-bearing" if i == 3 else "")]
        for name in ("primary", "gfn1_a"):
            v.extend(
                [
                    f"{estimates[name]['sites'][i]['six']['gap']:.4f}",
                    f"{data[name]['refs'][i]['gap']:.4f}",
                ]
            )
        rows.append(v)
    table(
        414,
        ["Carbon site", "GFN2 · six", "GFN2 · full", "GFN1 · six", "GFN1 · full"],
        rows,
        [57, 288, 383, 477, 573],
        23,
    )
    rect(L, 576, 540, 77, LIGHT)
    label(59, 598, "GFN1   /   MEAN ABSOLUTE ERROR ACROSS SIX SITES", 9, "B", GREEN)
    label(59, 624, "0.31991  →  0.00664 cm⁻¹", 15, "B", INK)
    label(
        59,
        642,
        "Two fixed modes compared with six vectors. Both methods pick site 3 in GFN1.",
        9.2,
        "R",
        MUTED,
    )
    para(
        L,
        679,
        "The six-vector prediction gets the full ordering right in both models. Integer bounds separate all six minima in the rounded matrices over the stated window. Site 0 wins in GFN2 and site 3 in GFN1. The two models also use different relaxed geometries.",
        size=10.2,
        dy=14.5,
    )
    para(
        L,
        737,
        "The basis is specific to each site and uses a full unlabelled eigensystem. The result measures approximation error on one molecule. It supplies no general error bound or timing result.",
        size=9.2,
        dy=13.4,
        color=MUTED,
    )
    pdf.showPage()


def fourth():
    header(5, "05    /    OBSERVABLES", "What the labels predict")
    para(
        L,
        123,
        "Even displacements preserve the molecular half-turn. A dipole derivative for such a mode must point along the rotation axis. An odd displacement changes sign, so its derivative must be perpendicular to the axis. Either response could be zero.",
    )
    sub(191, "A test using the molecular dipole")
    table(
        233,
        ["D sites", "Symmetry", "Direction", "cm⁻¹", "Relative strength"],
        [
            ["6, 19", "Odd", "Transverse", "667.79", "3.23%"],
            ["6, 19", "Even", "Axial", "675.76", "2.34%"],
            ["7, 20", "Even", "Axial", "663.85", "0.96%"],
            ["7, 20", "Odd", "Transverse", "686.82", "0.37%"],
        ],
        [58, 203, 333, 425, 572],
    )
    para(
        L,
        371,
        "We computed 312 displaced electronic dipoles at two step sizes. Eight additional displacements along the selected modes checked the derivatives directly. All four responses were nonzero in the model. The lower line switches from transverse to axial.",
    )
    para(
        L,
        431,
        "Strength is the squared dipole derivative divided by the largest value at that endpoint. These weak harmonic lines have stronger neighbors. No experimental detectability or bulk polarization is inferred.",
        size=9.6,
        dy=14,
        color=MUTED,
    )
    sub(499, "A faster test at one fixed threshold")
    para(
        L,
        523,
        "Only six coordinates in each sector change mass. Applying Gökmen’s formal elimination rule once per fixed block preserves the inertia of 33 eliminated coordinates and leaves a six-dimensional problem at each mass. The eliminated blocks contribute 12 and 13 negative levels.",
    )
    table(
        612,
        ["1,001 queries", "Matrix sizes", "Median time", "Count errors"],
        [
            ["Full Cartesian", "78", "438.54 ms", "Reference"],
            ["Symmetry only", "39 + 39", "334.12 ms", "0"],
            ["Elimination", "6 + 6", "8.34 ms", "0"],
        ],
        [58, 303, 440, 573],
        24,
    )
    para(
        L,
        716,
        "Six order-balanced repetitions on a shared CPU include the reduction and all counts. The 52.6× ratio excludes force generation, rigid projection, root isolation and dipole calculations. This benchmark compares dense routines on one system.",
        size=9.3,
        dy=13.3,
        color=MUTED,
    )
    label(
        L,
        763,
        "Gökmen  /  LPI_eliminate ↗",
        8.8,
        "B",
        GREEN,
        url=VIF + "lean/VifGeneral/Metal.lean#L30-L49",
    )
    pdf.showPage()


def fifth():
    header(6, "06    /    LIMITS", "Which conclusions transfer?")
    sub(135, "The mode order transfers further than the threshold")
    para(
        L,
        159,
        "Halving or doubling the 0.001 Å gradient displacement preserves both opposite count changes. With GFN1-xTB, the same ordered pair exchanges at 667.01 cm⁻¹ in the first geometry, while the fixed 672 cm⁻¹ criterion fails. Neither alternate amine geometry reproduces that criterion.",
    )
    para(
        L,
        231,
        "Aligning the alternate carbon skeleton reverses the site order on one ring. Keeping the closest spatial isotope placement then breaks the original symmetry. This comparison cannot isolate an amine-only effect.",
    )
    sub(305, "A small energy difference needs another check")
    para(
        L,
        329,
        "Gökmen’s area law motivated an independent sum over the harmonic count in wavenumber. Adding zero-point energy reduces the GFN2-xTB gap from 0.0159 to 0.0096 kcal/mol with light hydrogens. The alternate orientation stays lower for all 4,096 indexed H/D patterns after carbon alignment.",
    )
    para(
        L,
        406,
        "PBE/6-311G** forces reach 0.49 eV/Å at both xTB poses. Moving four amine hydrogens per pose by 0.00044 Å along opposing gradient directions changes the gap from −0.01459 to +0.01459 kcal/mol on the finer grid. Both grids show the reversal. Equilibrium ordering remains open.",
    )
    sub(506, "What this work adds")
    para(
        L,
        531,
        "Sinanoğlu introduced VIF. Sinan Gökmen’s formalization supplies the criteria and proof dependencies used here. GLN documents the character identities. Rhizo contributes the isotope test, the matrix certificates, the calculation of dipole derivatives and the failure controls. This is an independent application for review.",
    )
    label(L, 625, "SELECTED SOURCES   /   CLICK TO OPEN", 9, "B", GREEN)
    for y, name, url in [
        (
            649,
            "S. Gökmen  ·  VIF notes and Lean source, revision 7ee4c9f",
            VIF + "notes/one_law.md",
        ),
        (
            668,
            "A. Wu & D. Cremer  ·  Correlation of isotope spectra (2003)",
            "https://doi.org/10.1021/jp030653c",
        ),
        (
            687,
            "E. Akalın & S. Akyüz  ·  Structure and vibrational spectra of benzidine (2003)",
            "https://doi.org/10.1016/S0022-2860(02)00680-4",
        ),
        (706, "L. Venkataraman et al.  ·  Molecular conformation and conductance (2006)", DOI),
        (
            725,
            "M. Izydorek et al.  ·  Equivariant spectral flow (2021), section 2.4",
            "https://arxiv.org/pdf/2104.01586#page=9",
        ),
        (
            744,
            "Lupine Science  ·  Proof sources, numerical limitations and independent replay",
            LINK,
        ),
    ]:
        label(L, y, name + "  ↗", 9.4, "R", MUTED, url=url)
    pdf.showPage()


first()
second()
third()
carbon_page()
fourth()
fifth()
pdf.save()
