"""Typeset the research note offline with ReportLab. All paths are relative to this file."""

import sys, os, json
from pathlib import Path
from reportlab.pdfgen import canvas
from reportlab.pdfbase import pdfmetrics as pm
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.lib.colors import HexColor
from PIL import Image
import numpy as np
import levels

os.chdir(Path(__file__).resolve().parent)
sys.path.insert(0, str(Path("../energy").resolve()))
import crosscheck

W, H = 612, 792
L, R = 52, 560
navy = "#16171d"
blue = "#3d4db3"
deep = "#2e3a87"
grey = "#4c4e58"
light = "#dedee8"
paper = "#faf9f6"
wash = "#f2efe7"
ochre = "#8a5e1f"
scene = json.loads(Path("models.json").read_text())
vif = "https://github.com/SinanGokmen/vif-lean/blob/7ee4c9f0b1ce3d613f2033414c6b6c49b6a41dcd/"
rh = "https://github.com/alexwelcing/lupine-rhizo/blob/253a461e39fb82b5a3191298799ef0fd2ddc25b2/"
repo = "https://github.com/alexwelcing/lupine-rhizo/blob/research/vif-gln-correspondence/replication/vif-gln/"
source = "https://github.com/constantterm/gln/blob/2e2c0bfdd88ec0fd0bc137d3b503558aeb2d7474/"
fonts = {
    "p": "proof-unicode",
    "m": "IBMPlexMono-Regular",
    "b": "IBMPlexMono-SemiBold",
    "x": "proof-math",
}
for key, f in fonts.items():
    pm.registerFont(TTFont(key, "assets/" + f + ".ttf"))
os.environ["SOURCE_DATE_EPOCH"] = "1798675200"
c = canvas.Canvas(
    "../brief.pdf", pagesize=(W, H), invariant=True, initialFontName="p", pageCompression=1
)
c.setCreator("Lupine Science / Rhizo")
c.setTitle("Where the count changes | Crystal inertia and the two-row Müller bound")
c.setAuthor("Lupine Science")
c.setSubject("A research note for Sinan Gökmen on an attained minimum and a verified crossing")


def segments(s, font):
    out = []
    for ch in str(s):
        f = next(
            (f for f in [font, "p", "m", "x"] if ord(ch) in pm.getFont(f).face.charWidths), None
        )
        if f is None:
            raise ValueError("Missing glyph " + repr(ch))
        if out and out[-1][0] == f:
            out[-1][1] += ch
        else:
            out.append([f, ch])
    return out


def length(s, font="p", size=11):
    return sum(pm.stringWidth(u, f, size) for f, u in segments(s, font))


def text(x, y, s, size=11, col=navy, font="p", align="l"):
    width = length(s, font, size)
    if align == "c":
        x -= width / 2
    if align == "r":
        x -= width
    if x < 42 or x + width > 572:
        print("width", round(x + width), s)
    c.setFillColor(HexColor(col))
    for f, u in segments(s, font):
        c.setFont(f, size)
        c.drawString(x, H - y, u)
        x += pm.stringWidth(u, f, size)


def label(x, y, s, col=blue, size=8.5, align="l", f="b"):
    text(x, y, s, size, col, f, align)


def body(y, s, x=L, w=508, size=11, leading=16, col=navy, stop=None):
    row = ""
    for word in s.split():
        p = (row + " " + word).strip()
        if length(p, "p", size) > w:
            text(x, y, row, size, col)
            y += leading
            row = word
        else:
            row = p
    if row:
        text(x, y, row, size, col)
    if stop and y > stop:
        print("spill", y, stop, s[:45])
    return y


def line(x, y, X, Y, color=light, width=0.75):
    c.setLineWidth(width)
    c.setStrokeColor(HexColor(color))
    c.line(x, H - y, X, H - Y)


def box(x, y, w, h, bg=wash):
    c.setFillColor(HexColor(bg))
    c.rect(x, H - y - h, w, h, stroke=0, fill=1)


def dot(x, y, r, color):
    c.setFillColor(HexColor(color))
    c.circle(x, H - y, r, stroke=0, fill=1)


def image(x, y, s, w):
    p = Path(s)
    im = Image.open(p)
    height = w * im.height / im.width
    c.drawImage(str(p), x, H - y - height / 2, width=w, height=height, mask="auto")


def eq(y, name, w, x=None):
    image((W - w) / 2 if x is None else x, y, "eq/" + name + ".png", w)


def link(x, y, txt, url, sz=9.5):
    text(x, y, txt, sz, deep)
    w = length(txt, "p", sz)
    line(x, y + 2, x + w, y + 2, deep, 0.43)
    c.linkURL(url, (x, H - y - 4, x + w, H - y + sz + 1), relative=0, thickness=0)


def heading(i, name, title):
    if i > 1:
        c.showPage()
    c.bookmarkPage("p" + str(i))
    c.addOutlineEntry(name.title(), "p" + str(i))
    box(0, 0, W, H, paper)
    image(46, 45, "assets/mark.png", 37)
    text(87, 50, "Lupine Science", 13)
    label(R, 49, name, deep, 8.5, "r")
    line(L, 70, R, 70)
    line(L, 734, R, 734)
    label(L, 756, "RHIZO   /   VIF × GLN     ·     WHERE THE COUNT CHANGES", grey, 7.4)
    label(R, 756, f"{i:02d}    /    08", deep, 8, "r")
    if title:
        text(L, 117, title, 23)


def table(y, head, rows, offsets, ht=26):
    def write(y, row, h):
        for n, s in enumerate(row):
            label(
                L + offsets[n], y, s, deep if h else navy, 8.3 if h else 10, "l", "b" if h else "m"
            )

    write(y, head, 1)
    line(L, y + 9, R, y + 9, blue, 0.75)
    for i, row in enumerate(rows):
        yy = y + (i + 1) * ht
        write(yy, row, 0)
        line(L, yy + 8, R, yy + 8)


def caption(y, s):
    body(y, s, size=9, leading=12.6, col=grey)


def nav(i, y, txt):
    text(53, y, txt, 11, deep)
    label(559, y, str(i).zfill(2), blue, 9, "r")
    line(52, y + 8, 560, y + 8, light)
    c.linkRect("", f"p{i}", (52, H - y - 7, 560, H - y + 14), relative=0, thickness=0)


heading(1, "RESEARCH CORRESPONDENCE   /   31 DEC 2026", None)
label(52, 114, "FOR SINAN GÖKMEN    /    TECHNICAL REVIEW    /    VERSION 1.1", deep, 9)
text(50, 176, "Where the count changes", 37)
text(52, 212, "Crystal inertia and the two-row Müller bound", 18, blue)
body(
    268,
    "Sinan, your two-row example led us to a more precise question. At what repulsion does the minimum of the Müller functional first exceed the true ground energy? We proved a single crossing near 0.80824 in Lean. One fixed state witnesses the violation above it.",
    w=287,
    size=11.65,
    leading=17.4,
    stop=410,
)
image(349, 334, "assets/cage.png", 209)
caption(
    447,
    "Fig. 1    IRMOF-1 cage fragment, drawn from RASPA2 geometry. The periodic calculation is on page 6.",
)
line(L, 468, R, 468)
label(52, 494, "WHY LUPINE ASKED")
body(
    519,
    "Models can propose more materials than a lab can test. Lupine began by asking which predictions deserve that time. Founder Alex Welcing described an early success in terms of the team’s own errors. The same statistical check caught two of them. What could a simulation miss even when its summary looks right? [6, 7]",
    stop=588,
)
nav(2, 610, "The crossing, a witness, and a way to challenge it")
nav(5, 640, "What changed in the alloy and framework tests")
nav(7, 670, "The fixed trial state and the full Lean proof")
nav(8, 700, "Replay, sources, and attribution")
heading(2, "01   /   ENERGY ORDERING", "The determinant misses four levels")
body(
    151,
    "Use three electrons in eight spin orbitals. Hopping along a row is −1. Double occupation costs 1, and an occupied pair on opposite rows of a column costs u. Use hopping units. Gökmen proved a violation on [0.98, 1]. We compare the minimum L with the ground energy E₀ of H. [1]",
    stop=199,
)
eq(247, "star", 364)
label(52, 292, "TABLE 1    /    INTEGER INERTIA OF A = H − L I")
r = crosscheck.check()
table(
    319,
    ["REPULSION u", "BELOW L", "DET SIGN", "ORDERING"],
    [[u, str(n), "+", "L < E₀" if n == 0 else "L > E₀"] for u, n in zip(r["u"], r["counts"])],
    [0, 184, 289, 406],
    23,
)
caption(
    438,
    "Each shift is enclosed using rational bounds on √17 and a guard of ±10⁻¹⁴. With ±10⁻¹³ on the left interior input the two counts disagree. The wider test returns unresolved. Source   energy/crosscheck.py",
)
label(52, 497, "WHY THESE FOUR INPUTS SUFFICE")
body(
    522,
    "Both H and the minimum L are affine in u. A(0) is positive definite. A fixed congruence by S, the inverse square root of A(0), gives I + uK. Each transformed level starts at one. Once negative it stays negative. Inertia therefore pins down the first contact and the loss of the ordering.",
    stop=590,
)
body(
    624,
    "The four counts alone do not establish simultaneity. The symmetry argument in energy/transition.md gives four equivalent sectors. An independent Lean proof bounds every complex state on the 56 triples and exhibits a state at contact.",
    stop=688,
)
link(52, 713, "Read the integer calculation", repo + "energy/crosscheck.md")
link(299, 713, "Inspect the independent reduction", repo + "energy/transition.md")
heading(3, "02   /   VARIATIONAL ARGUMENT", "Can one density attain the floor?")
body(
    151,
    "Work over all 0 ≤ γ ≤ I with trace three. Write s = √γ and ρ = diag γ. Following Gökmen’s numerical comparison [1], set rᵢ = 3/8 and the penalty B = 0. The column interaction W includes its unit diagonal. Set c = (1 + √17)/4, v = 3(1 + u)/4 and t = 2v − 2c.",
    stop=211,
)
eq(239, "gap", 418)
body(
    282,
    "Here L = 9(1 + u)/8 − 3c and P adds left and right multiplication by h + vI, then subtracts the entrywise product with W. The direct term is nonnegative. W is a convex combination of the site and column indicator Gram matrices at u = 0 and 1.",
    stop=335,
)
label(52, 363, "THE PAIR TERM    /    ONE ORDERED PAIR OF ROW–SPIN CHANNELS")
body(
    390,
    "Within the block, take p and m to be the sum and difference of the 00 and 11 column entries, normalized by √2. Form q and n in the same way from 01 and 10. Take w = 1 for matching rows, w = u otherwise. Using 2c − 1 = 2/c gives the block contribution",
    stop=447,
)
eq(475, "gap1", 442)
body(
    518,
    "The coefficients are nonnegative for 0 ≤ u ≤ 1. For the witness below each nonzero block has w = 1, p = cq and m = n = 0. Hence every term vanishes. Its diagonal densities equal r, so the direct term vanishes too.",
    stop=570,
)
eq(608, "root", 239)
body(
    673,
    "The root is positive because c > 1. The largest occupation is at most 3/4. This gives an admissible density without imposing spin or row populations. See energy/identity.md for the full argument and energy/vif/Witness.lean for the matrix proof.",
    stop=721,
)
heading(4, "03   /   EQUALITY CASES", "Same occupations, different energies")
body(
    152,
    "The minimizing density need not be unique. Order orbitals by column, row, then spin. Replace the identity on the four channels with F. The reference witness uses F = I. The two alternatives below preserve trace, the eight diagonal densities and the spectrum of γ.",
    stop=211,
)
eq(270, "F", 238, 63)
eq(270, "spin", 134, 390)
label(52, 344, "TABLE 2    /    WHAT THE MIXING CHANGES")
table(
    372,
    ["CHANNEL MATRIX", "MIXES", "ATTAINS THE FLOOR"],
    [
        ["I₂ tensor Q", "spins in a row", "all 0 ≤ u ≤ 1"],
        ["Q tensor I₂", "different rows", "only u = 1"],
    ],
    [0, 153, 326],
    28,
)
body(
    469,
    "For the row mixture the exchange term changes. Its excess is strictly positive for u < 1 and disappears at unit repulsion. Here tensor denotes the Kronecker product. The spin mixture stays in the pair kernel throughout.",
    stop=517,
)
eq(552, "delta", 256)
label(52, 610, "WHAT CHANGES AT THE ENDPOINT")
body(
    634,
    "For w < 1 a zero block contribution forces p, q, m and n all to vanish. At u = 1 cross-row blocks can also attain equality. The complex pair space doubles from 8 to 16 dimensions. For physical densities Lean also requires 3/2 per column and, below unit repulsion, 3/4 per site. See energy/vif/Equality.lean.",
    stop=702,
)
label(52, 715, "EXACT CHECK     python -B energy/identity.py", deep, 9)
heading(5, "04   /   PERIODIC RESPONSE", "Two windows a uniform scan missed")
body(
    151,
    "Along q = (t, ¼, ¾) in one B1 AgNi configuration, the 17 direct samples returned only 0 or 2 modes below τ = −0.0025 THz². The negative index of D(q) − τI gives the strict count. A change forces contact on a continuous path. Equal endpoint counts can hide crossings. [2]",
    stop=210,
)
label(52, 237, "FIG. 2    /    TWO LOWEST SIGNED SQUARED FREQUENCIES    ·    THz²")
ag = scene["alloy"]
xs = np.array(ag["t"])
vals = np.array(ag["levels"])
for j, (u, f, g) in enumerate(ag["targets"]):
    x = 90 + 258 * j
    mid = [0.27946, 0.47054][j]
    lo = mid - 0.00031
    hi = mid + 0.00031
    tau = -0.0025
    xx = lambda v: x + 199 * (v - lo) / (hi - lo)
    yy = lambda v: 337 - (v - tau) * 10400
    for l, r, d, n in ag["boxes"]:
        if n == 1 and lo < l < hi:
            box(xx(l), 266, xx(r) - xx(l), 142, "#E4E6F2")
    line(x, 266, x, 408)
    line(x, 408, x + 199, 408)
    for v in [0.003, -0.0025, -0.008]:
        if v == tau:
            c.setDash([3, 2])
            line(x, yy(v), x + 199, yy(v), ochre, 1)
            c.setDash()
        label(x - 6, yy(v) + 2.5, str(v), grey, 7.5, "r", "m")
    for v, align in [(lo, "l"), (hi, "r")]:
        label(xx(v), 423, f"{v:.5f}", grey, 8, align, "m")
    line(xx(u), 266, xx(u), 408, grey, 0.7)
    label(xx(u), 259, ("19/68", "32/68")[j], deep, 8.5, "c")
    for b, col in [(0, blue), (1, navy)]:
        tt = np.linspace(lo, hi, 49)
        zz = np.interp(tt, xs, vals[:, b])
        for m in range(48):
            line(xx(tt[m]), yy(zz[m]), xx(tt[m + 1]), yy(zz[m + 1]), col, 1.35)
        dot(xx(u), yy([f, g][b]), 3.6, paper)
        dot(xx(u), yy([f, g][b]), 2.5, col)
caption(
    450,
    "Horizontal axis   fractional t. Shading marks accepted one-mode intervals in the finite Fourier model. Dots are direct probes at the smaller displacement, the dashed line is τ. Source   periodic/results/path.json and target.json.",
)
label(52, 506, "WHAT GLN AND VIF CONTRIBUTE")
body(
    530,
    "GLN supplies the translation identity for the Fourier phases [3]. Subtracting the displaced cell’s origin fixes the phase. We bisect a segment unless a scaled derivative and curvature bound keeps the count constant. At depth 16, four transition bands remain unresolved, about 0.0092% of this segment. The numerical allowance of 10⁻⁵ THz² is assumed.",
    stop=605,
)
body(
    629,
    "Compact and rectangular force calculations agree on a count of one at both probes and both displacement scales. The reflected probes are correlated. This retrospective test uses an empirical potential and an already unstable structure. It measures missed regions, without establishing discovery or a speed gain.",
    stop=706,
)
link(52, 714, "Read the interval rule", repo + "periodic/methods.md")
link(299, 714, "Inspect the broken reflection", repo + "periodic/symmetry.md")
heading(6, "05   /   PERIODIC REDUCTION", "When reuse still costs a full solve")
body(
    151,
    "On the original IRMOF-1 spring graph, interior image shifts sum to zero around every closed walk. Relabeling the cells removes the corresponding phases. With a fixed shifted interior block C, count its negative directions and those of the interface Schur complement. [4]",
    stop=207,
)
eq(239, "schur", 233)
body(
    285,
    "An interface of 24 zinc coordinates and a 294-coordinate interior reproduced every direct count on a 4 × 4 × 4 grid at four thresholds. We then changed the graph to test the condition that made reuse possible.",
    stop=343,
)
label(52, 373, "TABLE 3    /    AUGMENTED GRAPHS    ·    8 WAVEVECTORS × 4 THRESHOLDS")
table(
    401,
    ["CUTOFF", "INTERFACE", "SIZE", "REDUCED", "FULL SOLVES"],
    [
        ["3.0 Å", "Zn", "24", "32 / 32", "0 / 8"],
        ["3.1 Å", "Zn", "24", "0 / 32", "8 / 8"],
        ["3.1 Å", "Zn + O", "102", "24 / 32", "8 / 8"],
        ["3.1 Å", "Zn + O + H", "174", "32 / 32", "0 / 8"],
    ],
    [0, 88, 215, 286, 399],
    24,
)
caption(
    525,
    "Size counts coordinates. The final column counts full solves needed after reduction, excluding independent reference solves. The last three rows use the same 422 springs. Source   framework/stress.md.",
)
body(
    579,
    "Increasing the cutoff adds 24 weak O–O contacts. Together with existing contacts, they close a walk with net shift (−1, 0, 0). Moving O onto the interface interrupts the walk. At τ = 0.005 the numerical margin still fails at every wavevector. Each full solve answers all four thresholds.",
    stop=652,
)
body(
    672,
    "Adding H avoids the fallbacks at the cost of a larger interface. The springs are artificial. The next test requires independent force constants.",
    stop=698,
)
link(52, 716, "Follow the winding path", repo + "framework/stress.md")
link(299, 716, "Inspect the baseline", repo + "framework/MODEL.md")
heading(7, "06   /   LEAN PROOF", "A single trial state suffices")
body(
    151,
    "Gökmen’s theorem uses the same trial state at every u from 0.98 to 1. Can we retain that quantifier all the way down to first contact? Yes. The argument below gives a state at contact and a second, explicit choice at the upper bracket endpoint.",
    stop=214,
)
label(52, 233, "01    /    THE MATRIX MINIMUM")
body(
    259,
    "Minimum.lean applies Partner.partner_floor to every complex pair state. The positive square root comes from functional calculus. An explicit block factorization proves that the same density is admissible and attains L throughout. The equality test separates the pair condition from the charge condition on page 4.",
    stop=326,
)
label(52, 357, "02    /    THE 56 OCCUPATION STATES")
body(
    383,
    "At E = L set a = 1 + 2u − E, b = 1 − E and d = u − 1 − E. For three distinct channels take amplitudes 2(b + 1) when all columns agree, 2(a + 1) when only the same-row pair agrees, and ab − 1 when that pair splits. The residual (H − EI)x vanishes except in the split class. There it equals",
    stop=456,
)
text(306, 480, "P(u) = (ab − 1)d − 2(a + b) − 4.", 15, deep, "p", "c")
body(
    514,
    "P decreases strictly through zero. For a lower bound we extend the positive vector by ones on doubled channels and sum a weighted square over each hop. For a trial state we set those extra entries to zero. Fock.ordering proves both comparisons.",
    stop=578,
)
label(52, 601, "03    /    FREEZE THE VECTOR AT CONTACT")
body(
    626,
    "For fixed x the excess of its energy over L is affine in u. It is positive at zero and vanishes at contact, so it stays negative thereafter. In Gökmen’s sector, fixed_violation_hi uses the vector at 0.808240087240 and covers that endpoint through 1.",
    stop=688,
)
link(52, 711, "Read the fixed-state proof", repo + "energy/vif/Fixed.lean")
link(307, 711, "Inspect the occupation proof", repo + "energy/vif/Fock.lean")
heading(8, "07   /   REPLICATION AND CREDITS", "Replication and sources")
body(
    153,
    "From an extracted copy, open lab.html for the interactive figures. To check the finite arithmetic first, run these commands from the folder containing this note with Python 3.12. Neither needs third-party packages.",
    stop=199,
)
box(52, 212, 508, 62)
label(65, 235, "python -B energy/identity.py", deep, 10)
label(65, 256, "python -B energy/crosscheck.py", deep, 10)
body(
    304,
    "The first checks the Gram identity and the second returns counts 0, 0, 4, 4. To replay the matrix proof, follow energy/vif/README.md with Lean 4.35.0 and the pinned VIF checkout. Run python -B energy/vif/check.py PATH_TO_VIF_LEAN and compare its JSON with energy/vif/audit.json. The separate --lean flag in verify.py runs only the standalone checks.",
    stop=385,
)
label(52, 410, "PRIMARY SOURCES    /    SELECT A REFERENCE")
refs = [
    (
        "01",
        "S. Gökmen, Müller manuscript, § IV A, and the three-electron theorem",
        vif + "lean/VifGeneral/TwoRows.lean#L99-L110",
    ),
    (
        "02",
        "S. Gökmen, VIF.metal_of_count, Roads.lean",
        vif + "lean/VifGeneral/Roads.lean#L111-L135",
    ),
    (
        "03",
        "GLN, Fourier translation identity on the torus",
        source + "ForMathlib/Analysis/Fourier/Torus.lean#L116-L136",
    ),
    (
        "04",
        "E. V. Haynsworth, Determination of the inertia of a partitioned Hermitian matrix, 1968",
        "https://doi.org/10.1016/0024-3795(68)90050-5",
    ),
    (
        "05",
        "Dubbeldam et al., RASPA2, IRMOF-1 coordinates and license",
        repo + "framework/README.md",
    ),
    (
        "06",
        "Lupine Science, Why Lupine Science? Revised launch essay",
        "https://lupine.science/articles/why-lupine-science/",
    ),
    (
        "07",
        "A. Welcing, The Loop That Caught Itself, historical account",
        rh + "docs/research_evolution_2026_05_05.md#L7-L32",
    ),
]
for i, (n, s, url) in enumerate(refs):
    label(52, 438 + 22 * i, n, grey, 8.3)
    link(82, 438 + 22 * i, s, url, 9.7)
label(52, 625, "SCOPE AND ATTRIBUTION")
body(
    650,
    "Prepared by Lupine Science with AI research and production assistance. We invite independent review. No endorsement by the recipient is implied. These results concern finite models. They leave the continuum question open.",
    size=10.5,
    leading=15,
    stop=700,
)
label(52, 716, "Rhizo   ·   edition 1.1   /   vif-lean 7ee4c9f   /   GLN 2e2c0bf   /   CC BY 4.0", grey, 8)
c.save()
