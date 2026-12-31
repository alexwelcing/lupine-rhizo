"""Render the archived five-page brief with ReportLab, NumPy and DejaVu fonts."""

import os
import sys
from pathlib import Path

import numpy as np
from lattice import mask, masses, matrices, read, split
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
LINK = "https://github.com/alexwelcing/lupine-rhizo/tree/research/vif-gln-correspondence/replication/hbn"
pdf = canvas.Canvas(
    sys.argv[1] if len(sys.argv) > 1 else "BoronNitride.pdf", pagesize=(W, H), invariant=1
)
pdf.setTitle("Isotope order in hexagonal boron nitride | Lupine Science")
pdf.setAuthor("Lupine Science")
pdf.setCreator("Lupine Science · Rhizo")
pdf.setSubject("Isotope patterns, harmonic spectra and mirror-resolved counts")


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
    label(164, 38, "RHIZO   /   HEXAGONAL BORON NITRIDE", 9, "M", MUTED)
    label(R, 38, section, 9, "B", MUTED, "right")
    line(L, 52, R, 52)
    label(L, 96, title, 25.8, "S")
    line(L, 779, R, 779)
    label(L, 799, "RESEARCH BRIEF    /    31 DECEMBER 2026", 8.4, "M", MUTED)
    label(392, 799, "Evidence & code ↗", 8.6, "B", GREEN, url=LINK)
    label(R, 799, f"0{n}   /   05", 8.6, "M", MUTED, "right")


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
response = read("response.json")
expanded = read("strain.json")
fine = response["fine"]


def sources(pairs):
    x = L
    for name, url in pairs:
        if url.startswith(LINK + "/") and "." in url.rsplit("/", 1)[-1]:
            url = url.replace("/tree/", "/blob/")
        label(x, 757, name + " ↗", 9.2, "B", GREEN, url=url)
        x += pdfmetrics.stringWidth(name + " ↗", "B", 9.2) + 23


def picture(code, origin):
    grid = mask(code).reshape(4, 4)

    def site(i, j):
        return origin + 31 * (i - j / 2), 212 + 31 * np.sqrt(3) / 2 * j

    for i, j in np.ndindex(4, 4):
        x, y = site(i, j)
        nx, ny = site(i + 1 / 3, j + 2 / 3)
        for u, v in [(i, j), (i, j + 1), (i + 1, j + 1)]:
            if max(u, v) < 4:
                line(nx, ny, *site(u, v), GRID, 1.4)
        dot(nx, ny, 3.6, MUTED)
    for i, j in np.ndindex(4, 4):
        dot(*site(i, j), 6.9 if grid[i, j] else 5.4, ORANGE if grid[i, j] else GREEN)


def cover():
    header(1, "01    /    RESULT", "What three-site statistics miss")
    para(
        L,
        128,
        "Two periodic hBN sheets have the same isotope fraction and identical counts for every pair and triangle of boron sites. Can a phonon calculation still tell them apart?",
        size=11.6,
        dy=17,
    )
    rect(L, 173, 540, 196, LIGHT)
    for j, code in enumerate([507, 2034]):
        x = 179 + 270 * j
        picture(code, x - 24)
        label(x, 331, "MASK  " + str(code), 9, "M", MUTED, "center")
        label(x, 351, f"{fine['pairs'][0]['w'][j]:.2f} cm⁻¹", 13.5, "B", INK, "center")
    line(315, 194, 315, 351)
    for x, col, txt, r in [
        (87, GREEN, "¹⁰B", 5.4),
        (145, ORANGE, "¹¹B", 6.9),
        (207, MUTED, "N", 3.6),
    ]:
        dot(x, 391, r, col)
        label(x + 12, 395, txt, 10, "B")
    label(R, 395, "Sorted in-plane rank 53   /   PBE, 64 Ry", 9, "R", MUTED, "right")
    sub(441, "Both pairs differ at higher cutoff")
    para(
        L,
        467,
        "We found two pairs like this among 845 inequivalent isotope arrangements in a 4 × 4 cell. At higher plane-wave cutoff, the same ranks still differ by 5.48 and 5.63 cm⁻¹. These are differences between constructed sheets. Neither reference paper reports testing these arrangements.",
    )
    sub(558, "The practical implication for Rhizo")
    para(
        L,
        584,
        "A search that merges structures with matching three-site statistics would discard two distinct predictions. One additional four-site count distinguishes the remaining patterns in this cell. A separate symmetry test reveals when a constant count of modes hides an exchange between mirror sectors.",
    )
    rect(L, 658, 540, 63, LIGHT)
    rect(L, 658, 3, 63, GREEN)
    para(
        L + 15,
        680,
        "The two experimental checks constrain isotope shifts. The proposed order effect still needs a measurement. Harmonic frequencies alone cannot determine heat transport.",
        width=505,
        size=10.1,
    )
    sources(
        [
            ("Full study", LINK),
            ("Structure files", LINK + "/sheets.extxyz"),
            ("Replay", LINK + "/REPLAY.md"),
        ]
    )
    pdf.showPage()


def experiments():
    header(2, "02    /    EXPERIMENT", "What the papers let us recover")
    para(
        L,
        127,
        "We reconstructed the published observations first. Separately, we calculated optical frequencies at fixed geometry with no fitted frequency scale. Bulk and suspended specimens require different calculations.",
    )
    sub(204, "Yuan et al.  ·  bulk boron nitride")
    table(
        242,
        ["¹¹B fraction", "Reported", "Figure refit", "PBE displacement"],
        [
            [f"{f}% ", str(x), f"{r:.2f}", f"{q:.2f}"]
            for f, x, r, q in zip(
                [1, 48, 78, 99],
                [1393, 1379, 1367, 1357],
                [1392.95, 1378.79, 1366.82, 1357.23],
                read("raman.json")["Yuan"]["pw"]["cm"],
                strict=True,
            )
        ],
        [56, 283, 403, 572],
        24,
    )
    label(
        L,
        364,
        "Raman peak centers in cm⁻¹. The four refitted centers round to the published values.",
        9.1,
        "R",
        MUTED,
    )
    para(
        L,
        396,
        "The linewidths were 0.86–1.11 cm⁻¹ broader in the figure fits. A separate heat-flow model fitted to the ¹⁰B-rich transient yielded 564 W m⁻¹ K⁻¹ in plane, within the reported 585 ± 80. The fit depends on pulse timing, thickness and heat capacity. Other compositions lack equivalent published transients in this analysis.",
    )
    sub(486, "Cai et al.  ·  suspended monolayers")
    table(
        524,
        ["Sample", "Figure estimate", "PBE response", "Residual"],
        [
            [name, f"{x:.1f}", f"{q:.2f}", f"{q - x:+.2f}"]
            for name, x, q in zip(
                ["¹⁰B-rich", "Natural", "¹¹B-rich"],
                read("raman.json")["Cai_1L"]["observed"],
                read("raman.json")["Cai_1L"]["fine"]["cm"],
                strict=True,
            )
        ],
        [56, 300, 445, 572],
        24,
    )
    label(
        L,
        623,
        "Wavenumbers in cm⁻¹. Fig. 2a carries roughly 1–2 cm⁻¹ reading sensitivity.",
        9.1,
        "R",
        MUTED,
    )
    para(
        L,
        652,
        "We recovered both temperature slopes and the Gaussian beam factor (0.967 versus 0.97). The plotted monolayer markers average to 896 and 974 W m⁻¹ K⁻¹, compared with 958 and 1009 reported. Unknown averaging and subpixel peak sensitivity leave the absolute conductivities unresolved.",
    )
    sources(
        [
            ("Yuan et al. (2019)", YUAN),
            ("Cai et al. (2020)", CAI),
            ("Inverse heat model", LINK + "/yuan/THERMAL.md"),
        ]
    )
    pdf.showPage()


def information():
    header(3, "03    /    REPRESENTATION", "Where the phase information goes")
    para(
        L,
        127,
        "Use 16 translations and six point operations preserving both B and N. Inverting about a boron site alone would send nitrogen to an empty site. After quotienting the 65,536 masks by the valid symmetries, 157 of the 845 classes have eight heavy sites.",
    )
    table(
        216,
        ["Information at 50% ¹¹B", "Keys", "Unresolved pairs", "Error floor"],
        [
            [s, str(r["keys"]), n, f"{r['minimax']:.3f}"]
            for s, n, r in zip(
                ["Composition", "All pairs", "All triples", "Triples + four-site count"],
                ["12,246", "258", "2", "0"],
                read("information.json")["fine"]["limits"],
                strict=True,
            )
        ],
        [56, 294, 450, 571],
        25,
    )
    para(
        L,
        348,
        "The error floor is the smallest possible worst absolute error in cm⁻¹ for a single spectrum per key on this 64 Ry table. A shared input forces at least half the largest same-rank difference. A zero floor only says a lookup can identify each row.",
        size=9.6,
        dy=14,
        color=MUTED,
    )
    sub(423, "A translation explains the failure")
    para(
        L,
        449,
        "Write s = +1 for ¹¹B and −1 for ¹⁰B. In both pairs a translation h reverses every sign. Translating any product of an odd number of signs then negates it. Its sum over the sheet must vanish, at every choice of offsets.",
    )
    rect(L, 504, 540, 52, LIGHT)
    label(
        315,
        536,
        "s(g + h) = −s(g)       ⇒       ∑  s(g) s(g + d) s(g + e) = 0",
        13.2,
        "S",
        INK,
        "center",
    )
    para(
        L,
        581,
        "In the character language used in GLN, supported frequencies have sign −1 on h. Adding two gives sign +1, so the centered bispectrum vanishes. A four-site count breaks the tie. The two pairs have counts 4 versus 7 and 3 versus 2.",
    )
    para(
        L,
        655,
        "Translation averaging also fixes the first three power sums of squared frequencies. The fourth differs in both PBE examples. Removing inversion asymmetry only in the B–B stiffness block cancels that fourth-trace effect. Other spectral differences persist.",
    )
    sources(
        [
            ("GLN characters", GLN),
            ("Lean proofs", LINK + "/theory"),
            ("Larger cells", LINK + "/LIFT.md"),
        ]
    )
    pdf.showPage()


def mirror():
    header(4, "04    /    VIF", "Both endpoints count 46 modes")
    para(
        L,
        127,
        "Sinan Gökmen’s formalization of VIF suggested a different test. Count modes below 1325 cm⁻¹ separately by mirror parity. From mask 17767 to 19909 the even count rises from 22 to 23, while the odd count falls from 24 to 23.",
    )
    k = matrices("fine")[0]
    m, n = map(masses, [17767, 19909])
    ts = np.linspace(0, 1, 241)
    levels = np.array([split(k, (1 - t) * m + t * n)[[0, 1], [22, 23]] for t in ts])

    def x(t):
        return 86 + 480 * t

    def y(v):
        return 399 - 14.7 * (v - 1316)

    label(L, 201, "cm⁻¹", 9, "B", MUTED)
    for i in [1316, 1319, 1322, 1325, 1328]:
        label(78, y(i) + 3, str(i), 9, "M", MUTED, "right")
        line(x(0), y(i), x(1), y(i), MUTED if i == 1325 else GRID, 1 if i == 1325 else 0.5)
    for t in np.arange(6) / 5:
        label(x(t), 416, f"{t:.1f}", 8.6, "M", MUTED, "center")
    for j, color in enumerate([GREEN, ORANGE]):
        path = pdf.beginPath()
        for t, v in zip(ts, levels[:, j], strict=True):
            (path.lineTo if t else path.moveTo)(x(t), H - y(v))
        pdf.setStrokeColor(HexColor(color))
        pdf.setLineWidth(2.2)
        pdf.drawPath(path)
        for i in [0, -1]:
            dot(x(ts[i]), y(levels[i, j]), 3.3, color)
    label(87, 204, "Even rank 23", 9.3, "B", GREEN)
    label(566, 204, "Odd rank 24", 9.3, "B", ORANGE, "right")
    p = fine["mirror"]["intersection"]
    xx, yy = x(p["t"]), y(p["cm"])
    line(xx, yy, xx - 24, yy - 50, INK)
    dot(xx, yy, 5, PAPER)
    dot(xx, yy, 3, INK)
    label(xx - 27, yy - 57, "1323.645 cm⁻¹", 10.5, "B", INK, "center")
    label(315, 439, "Linear interpolation of isotope masses, t", 9.3, "R", MUTED, "center")
    para(
        L,
        466,
        "PBE at 64 Ry. The two curves are ordered levels within each sector. The path between the two discrete isotope arrangements is mathematical. Both translations enter the counts.",
        size=9.5,
        dy=14,
        color=MUTED,
    )
    sub(523, "Two conclusions require different arguments")
    para(
        L,
        549,
        "Gökmen’s path theorem forces a contact with the threshold in each block. Integer calculations isolate them near t = 0.266 and 0.716. Separately, the levels reverse order, so continuity forces an intersection. The dense calculation places it near t = 0.613 at full ranks 46 and 47.",
    )
    para(
        L,
        638,
        "The first pair selected with an empirical potential failed its fixed test in PBE. We selected this second pair at 46 Ry and froze it before testing 64 Ry. Any broken mass or force symmetry invalidates the block argument. The verifier rejects both controls.",
    )
    sources(
        [
            ("Gökmen’s source", VIF + "lean/VifGeneral/Rooms.lean"),
            ("Rhizo proof", LINK + "/theory/Sheet.lean"),
            ("Transfer record", LINK + "/paths.json"),
        ]
    )
    pdf.showPage()


def strain():
    header(5, "05    /    DECISION", "Which tests survive strain?")
    para(
        L,
        127,
        "Increasing the lattice spacing from 2.504 to 2.514 Å lowers the natural reference by 22.38 cm⁻¹. The two same-rank contrasts survive. A fixed threshold for the separate mirror example gives the wrong direction of change.",
    )
    sub(202, "Frequency contrast under numerical and physical changes")
    data = []
    for name, r in [
        ("Coarse mesh, 46 Ry", response["coarse"]),
        ("Reference, 46 Ry", response["pbe"]),
        ("Higher cutoff, 64 Ry", fine),
        ("Expanded, 46 Ry", expanded["response"]),
    ]:
        a, b = r["pairs"]
        data.append(
            [
                name,
                f"{a['gap']:.2f}",
                f"{b['gap']:.2f}",
                f"{100 * a['TV_4_8'][1]:.2f}%",
                f"{100 * b['TV_4_8'][1]:.2f}%",
            ]
        )
    table(
        239,
        ["Calculation", "A, ν₅₃", "B, ν₄₆", "A, TV", "B, TV"],
        data,
        [56, 288, 385, 481, 570],
        25,
    )
    para(
        L,
        371,
        "A compares masks 507 and 2034. B compares 5100 and 37230. Frequency differences are in cm⁻¹. TV is half the integrated absolute difference of normalized dipole weights after 8 cm⁻¹ Gaussian broadening. This optical proxy is distinct from the Raman calibration.",
        size=9.6,
        dy=14,
        color=MUTED,
    )
    sub(451, "A reference line helps under strain")
    para(
        L,
        477,
        "Rescaling 1325 cm⁻¹ by the computed natural-frequency ratio gives 1303.323 cm⁻¹. This restores the original mirror counts under dilation. The same idea fails on the coarse electronic mesh. Independent checks on force accuracy remain necessary.",
    )
    sub(561, "Tests suggested by the TMS 2027 program")
    for j, (name, txt) in enumerate(
        [
            (
                "2D materials",
                "Test whether the dipole contrast survives realistic domain size, strain variation and line broadening.",
            ),
            (
                "Algorithms",
                "Challenge the four-site representation on new cells. Track every case where an invalid reduction is accepted.",
            ),
            (
                "Materials discovery",
                "Repeat both pairs with independent, relaxed force constants before attempting a transport prediction.",
            ),
        ]
    ):
        y = 596 + j * 47
        label(L, y, name, 10.3, "B", GREEN)
        para(185, y, txt, width=398, size=10, dy=14)
    sources(
        [
            ("Symposium sources", LINK + "/TMS.md"),
            ("Strain record", LINK + "/strain.json"),
            ("Measured controls", LINK + "/EXPERIMENT.md"),
        ]
    )
    pdf.showPage()


cover()
experiments()
information()
mirror()
strain()
pdf.save()
