"""Render the methods note from the recorded study. Use ReportLab and DejaVu fonts."""

from pathlib import Path
import argparse
import json
import math
from reportlab.pdfgen.canvas import Canvas
from reportlab.lib.colors import HexColor
from reportlab.pdfbase import pdfmetrics as pm
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.lib.utils import simpleSplit

here = Path(__file__).resolve().parent
p = argparse.ArgumentParser(description=__doc__)
p.add_argument("--fonts", type=Path, default=Path("/usr/share/fonts/truetype/dejavu"))
p.add_argument("--output", type=Path, default=here / "Copper.pdf")
a = p.parse_args()
for font, file in (
    ("S", "Sans"),
    ("B", "Sans-Bold"),
    ("R", "Serif"),
    ("H", "Serif-Bold"),
    ("M", "SansMono"),
):
    pm.registerFont(TTFont(font, a.fonts / ("DejaVu" + file + ".ttf")))

res = json.loads((here / "results.json").read_text())
cases = res["cases"]
if not (res["primary_met"] and res["matching"]["met"]):
    raise ValueError("Update the article for a changed result")
W, H = 612, 792
L, R = 50, 562
ink = "#15283A"
muted = "#435D6B"
rule = "#C6D2D5"
pine = "#00685D"
ochre = "#A94D13"
wash = "#EBF5F1"
doc = Canvas(str(a.output), pagesize=(W, H), invariant=1, pageCompression=1)
doc.setTitle("Fewer force evaluations for a copper vacancy prefactor")
doc.setAuthor("Lupine Science")
doc.setSubject("Numerical methods for harmonic transition-state theory")


def text(x, y, s, font="S", pt=10, c=ink, align="left"):
    width = pm.stringWidth(s, font, pt)
    x -= width * {"left": 0, "right": 1, "center": 0.5}[align]
    if x < 30 or x + width > W - 30:
        raise ValueError((s, x, width))
    doc.setFont(font, pt)
    doc.setFillColor(HexColor(c))
    doc.drawString(x, H - y, s)


def line(x, y, r, b=None, c=rule, lw=0.6):
    doc.setStrokeColor(HexColor(c))
    doc.setLineWidth(lw)
    doc.line(x, H - y, r, H - (b if b is not None else y))


def rect(x, y, w, h, c=wash):
    doc.setFillColor(HexColor(c))
    doc.rect(x, H - y - h, w, h, stroke=0, fill=1)


def par(y, s, sz=10.6, leading=15.8, f="R", color=ink, x=L, width=R - L, until=734):
    for t in simpleSplit(s, f, sz, width):
        text(x, y, t, f, sz, color)
        y += leading
    if y - leading > until:
        print("Check spacing", s[:37], round(y - leading), until)
    return y


def page(i, section):
    rect(L, 32, 5, 12, pine)
    text(L + 12, 42, "LUPINE SCIENCE", "B", 10, pine)
    text(R, 42, "RHIZO     /     " + section.upper(), "B", 8, muted, "right")
    line(L, 56, R, c=ink, lw=0.85)
    line(L, 749, R)
    text(L, 766, "NUMERICAL METHODS     /     RESEARCH DRAFT FOR REVIEW", "B", 7.9, muted)
    text(R, 766, f"{i:02d}    /    04", "B", 8.5, ink, "right")


def sub(y, title):
    text(L, y, title, "B", 12, pine)


def table(y, widths, items):
    starts = [L]
    for w in widths:
        starts.append(starts[-1] + w)
    assert starts[-1] == R
    for j, row in enumerate(items):
        if j == 0:
            rect(L, y - 15, R - L, 23, ink)
        elif j % 2:
            rect(L, y - 15, R - L, 23, "#EEF4F4")
        for k, field in enumerate(row):
            font = "B" if k == 0 or j == 0 else "S"
            size = 8.5 if j == 0 else 9.5
            assert pm.stringWidth(field, font, size) < widths[k] - 8, field
            text(
                starts[k] + 7 if k == 0 else starts[k + 1] - 7,
                y,
                field,
                font,
                size,
                "#FFFFFF" if j == 0 else ink,
                "left" if k == 0 else "right",
            )
        y += 23
    line(L, y - 15, R)


def url(y, s, link):
    text(L, y, s, "B", 9.2, pine)
    doc.linkURL(
        link, (L, H - y - 3, L + pm.stringWidth(s, "B", 9.2), H - y + 10), relative=0, thickness=0
    )


page(1, "Copper vacancy migration")
text(L, 100, "Fewer force evaluations for a", "H", 26)
text(L, 133, "copper vacancy prefactor", "H", 26)
text(
    L,
    161,
    "An exact scheduling bound and a full Cartesian check in two periodic cells",
    "S",
    11.5,
    pine,
)
par(
    196,
    "Can a harmonic transition-state calculation use fewer force evaluations without changing the frequency factor? For vacancy migration in fcc copper, we paired atomic displacements whose possible force responses do not overlap. We compared each result with every centered Cartesian difference and a complete eigenspectrum.",
    11.3,
    17,
    until=263,
)
sub(291, "01    A paired test from stationary coordinates to frequency")
rows = [["Cell", "Atoms", "Force calls", "Wall time (s)", "Speedup", "Wins"]]
for k, m in cases.items():
    w = m["wall"]
    b, d = w["seconds"]
    u, v = m["calls"]
    rows.append(
        [
            k,
            f"{4 * int(k[-1]) ** 3 - 1:,}",
            f"{u:,} → {v:,}",
            f"{b:.3f} → {d:.3f}",
            f"{w['ratio']:.2f}×",
            f"{w['wins']}/8",
        ]
    )
table(323, [62, 62, 103, 130, 87, 68], rows)
par(
    402,
    "Table 1. Sequential to packed, including two reference calls. Speedup is the ratio of median wall times. Both methods already use symmetry. Cu6 and Cu7 are six and seven conventional cells per edge.",
    9.25,
    13.7,
    "S",
    muted,
    until=433,
)
text(L, 459, "All sixteen paired speed ratios", "B", 10.3)
text(R, 459, "Sequential time / packed time", "S", 8.8, muted, "right")
lo, hi = 121, 539


def xc(v):
    return lo + (hi - lo) * (v - 1) / 1.2


for v in (1, 1.2, 1.4, 1.6, 1.8, 2, 2.2):
    line(xc(v), 474, xc(v), 551, c=ochre if v == 1.2 else rule, lw=1.05 if v == 1.2 else 0.5)
    text(xc(v), 566, f"{v:.1f}×", "S", 8.2, ochre if v == 1.2 else muted, "center")
for y, (k, m) in zip((496, 534), cases.items()):
    text(L, y + 3, k, "B", 10)
    ratios = sorted(m["wall"]["paired"])
    line(xc(min(ratios)), y, xc(max(ratios)), c=pine, lw=1.2)
    for j, v in enumerate(ratios):
        z = y + (-5 if j % 2 else 5)
        doc.setFillColor(HexColor(pine))
        doc.circle(xc(v), H - z, 3.1, stroke=0, fill=1)
par(
    590,
    "Figure 1. Each dot is one timing pair. Vertical offsets separate observations. The orange line marks the 1.20× criterion for the ratio of medians. All individual pairs exceeded it.",
    9.2,
    13.7,
    "S",
    muted,
    until=623,
)
line(L, 639, R)
par(
    664,
    "The maximum relative error against the full Cartesian frequency factor was below 2.72 × 10⁻¹⁰. We also verified that 477 calls is the minimum for our Cu6 displacement list and masks. A separate 716-call schedule attains the Cu7 minimum. Its cost in seconds remains unmeasured.",
    10.7,
    15.9,
    until=730,
)
doc.showPage()

page(2, "The call-count argument")
text(L, 99, "When two probes can share a call", "H", 21.5)
par(
    131,
    "A probe is one positive or negative Cartesian displacement. Crystal symmetry lets us evaluate one representative of each orbit of probes. It also lets us move that representative to a different site. Which placements leave the outputs separable?",
    until=181,
)
sub(204, "02    Construct the support of a displacement")
par(
    229,
    "The embedded-atom energy [1] sums contributions centered on atoms. Connect sites within the cutoff of 5.506786 Å plus twice the displacement and a 10⁻⁸ Å margin. Include the center. Moving one atom can affect a neighboring center’s energy and forces on any neighbor of that center. The two-hop set therefore covers its possible force outputs for this stencil.",
    until=298,
)
par(
    321,
    "If two such masks are disjoint, no center term sees both displacements. Subtract the unperturbed force once. Restrict the change to each mask, then undo the signed rotation. This gives the changes from the two individual probes even for a nonlinear potential. Related sparse differentiation methods group independent columns [4].",
    until=386,
)
sub(411, "03    A lower bound with an attaining schedule")
par(
    435,
    "Join two sites when their masks are disjoint. Exhaustive intersection of neighbor lists finds no triangles in any of the four graphs. Thus each call admits at most two probes. Of m seeds, let u have no compatible site under any allowed image. These u require individual calls. The remaining m − u require at least half as many calls, rounded up.",
    until=505,
)
rect(L, 517, R - L, 34)
text(
    (L + R) / 2,
    539,
    "Minimum required calls per state  ≥  u + ⌈(m − u) / 2⌉",
    "B",
    11,
    pine,
    "center",
)
rows = [["State", "Seeds m", "Isolated u", "Bound", "Timed", "Attained"]]
for k, r in res["certificate"]["cases"].items():
    for t, label in zip("xy", ("minimum", "saddle")):
        s = r["states"][t]
        rows.append(
            [k + " " + label]
            + [
                f"{s[j]:,}"
                for j in ("signed_seeds", "isolated_seeds", "lower", "candidate", "witness")
            ]
        )
table(577, [130, 75, 82, 65, 72, 88], rows)
par(
    701,
    "Table 2. Add one reference per state. An explicit pairing attains every lower bound. Optimality applies only to these fixed signed probes and masks. New directions, overlapping codes and analytical derivatives lie outside the argument.",
    9.15,
    13.1,
    "S",
    muted,
    until=737,
)
doc.showPage()

page(3, "Independent validation")
text(L, 99, "Where precision changed the verdict", "H", 20.8)
par(
    131,
    "At each stationary point, the direct reference applies ±0.001 Å separately to all 3N coordinates. It uses no symmetry to reconstruct a column. We compared the raw Hessians before symmetrizing. An orthonormal Helmert basis then removes the three translations. We diagonalized the entire remaining matrix.",
    until=196,
)
sub(218, "04    Comparing the observable")
par(
    243,
    "Each minimum has zero negative modes and each saddle has one. For equal masses the natural log of the Vineyard prefactor [3] equals half the difference of the positive log stiffness sums, plus the conversion to ordinary frequencies. The reference converts every positive mode separately using 63.546 u for Cu.",
    until=309,
)
table(
    339,
    [75, 133, 126, 89, 89],
    [
        ["Cell", "Direct calls", "Factor (THz)", "Log error", "Rel. error"],
        [
            "Cu6",
            "10,356",
            f"{cases['Cu6']['reference']['thz']:.9f}",
            "6.02 × 10⁻¹⁰",
            "5.02 × 10⁻¹¹",
        ],
        ["Cu7", "16,452", f"{cases['Cu7']['reference']['thz']:.9f}", "1.84 × 10⁻⁹", "2.71 × 10⁻¹⁰"],
    ],
)
par(
    420,
    "Table 3. Worst absolute error in either positive log stiffness sum and worst relative prefactor error across both timed methods. Limits were 10⁻⁶ and 10⁻⁷. Numerical digits describe solver agreement only.",
    9.15,
    13.4,
    "S",
    muted,
    until=452,
)
sub(479, "05    Why an earlier benchmark failed")
par(
    503,
    "The original Cu6 test compared fresh results with an archive rounded to 10⁻¹¹ eV/Å. Even the sequential control missed the prefactor tolerance. Reapplying that grid to the new sequential responses reproduced every archived integer. The same rounding reduced the Cu7 prefactor slightly and stayed inside tolerance.",
    until=567,
)
text(L, 592, "Relative prefactor error against the direct spectrum", "B", 10.0)


def xp(v):
    return 121 + (math.log10(v) + 11) / 5 * 411


for n, lbl in enumerate(["10⁻¹¹", "10⁻¹⁰", "10⁻⁹", "10⁻⁸", "10⁻⁷", "10⁻⁶"]):
    x = xp(10 ** (n - 11))
    line(x, 605, x, 673, c=ochre if n == 4 else rule, lw=1.1 if n == 4 else 0.5)
    text(x, 686, lbl, "S", 8.3, ochre if n == 4 else muted, "center")
for y, (k, m) in zip((625, 657), cases.items()):
    text(L, y + 3, k, "B", 9.5)
    x1, x2 = xp(m["max_relative"]), xp(m["grid"]["relative_to_direct"])
    line(x1, y, x2, c=muted)
    doc.setFillColor(HexColor(pine))
    doc.circle(x1, H - y, 3.7, stroke=0, fill=1)
    rect(x2 - 3.7, y - 3.7, 7.4, 7.4, ochre)
par(
    710,
    "Figure 2. Green circles show the largest unrounded error. Squares show the rounded sequential result. The vertical line is the original limit. Rounded Cu6 exceeds it by about 9.3%.",
    9.2,
    13.5,
    "S",
    muted,
    until=734,
)
doc.showPage()

page(4, "Scope and reproduction")
text(L, 99, "What a second lab can test", "H", 22)
sub(137, "06    Material and stationary states")
par(
    162,
    "We used the Mishin Cu01 embedded-atom model [1] and the vacancy mechanism studied by Ball, Alexander and Schuh [2]. The earlier 8³ reference check reproduced the reported 0.689 eV migration energy to its displayed precision. Our timed 6³ and 7³ cells address a different question. The periodic lattice constant was 3.615 Å. We removed the origin and moved a nearest neighbor toward it along [110].",
    until=243,
)
par(
    264,
    "The Cu7 barrier was 0.688570 eV. Moving the migrating atom 0.20 Å either side of the midpoint and relaxing without symmetry reached the intended minima. Endpoint energies matched within 3.1 × 10⁻¹¹ eV. This checks connectivity for the selected hop. Other paths and experimental agreement remain open.",
    until=329,
)
sub(354, "07    What the timer includes")
par(
    378,
    "Each arm starts after loading coordinates and creating the force calculators. It includes planning, all calls, response recovery, matrix construction, translation treatment and the final product. The packed arm also changes the analysis to eight reflection sectors. Both arms check the sign count and solve for the unstable mode. A separate comparison is needed to attribute the wall gain to either change alone.",
    until=457,
)
par(
    481,
    "We shuffled eight pairs per cell, balancing which method ran first. The Linux host was shared. Each timed process used one pinned CPU and one numerical thread. Some direct reference work ran on another core. The trials repeat two structures per size within one model. These timings exclude relaxation, path search and trajectory integration.",
    until=550,
)
sub(578, "08    References and data")
citations = [
    ("1    Mishin et al. (2001). Physical Review B 63, 224106.", "10.1103/PhysRevB.63.224106"),
    (
        "2    Ball, Alexander & Schuh (2018). Model. Simul. Mater. Sci. Eng. 26, 015007.",
        "10.1088/1361-651X/aa9587",
    ),
    (
        "3    Vineyard (1957). Journal of Physics and Chemistry of Solids 3, 121–127.",
        "10.1016/0022-3697(57)90059-8",
    ),
    (
        "4    Curtis, Powell & Reid (1974). IMA Journal of Applied Mathematics 13, 117–119.",
        "10.1093/imamat/13.1.117",
    ),
]
for j, (s, doi) in enumerate(citations):
    y = 602 + j * 20
    text(L, y, s, "S", 8.25)
    text(R, y, doi, "S", 8, pine, "right")
    doc.linkURL("https://doi.org/" + doi, (L, H - y - 3, R, H - y + 9), relative=0, thickness=0)
url(
    692,
    "Open the review branch, calculation records and replay instructions  →",
    "https://github.com/alexwelcing/lupine-rhizo/tree/research/vif-gln-correspondence/replication/vif-gln/experiments/pipeline/return",
)
par(
    715,
    "Internal design and verification. The new full-precision comparison is separate from the earlier archive test, whose failed outcome remains in the record. External replication is outstanding.",
    9.1,
    13.2,
    "S",
    muted,
)
doc.showPage()
doc.save()
