"""Rhizo • GLN + VIF. CPU animation renderer. See README.md to reproduce."""

from pathlib import Path
from functools import lru_cache
from math import pi, cos, sin, sqrt, exp, log
import argparse, json, sys, subprocess, os
import levels

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "energy"))
import crosscheck
import skia as sk
import numpy as np
from PIL import Image

os.chdir(Path(__file__).resolve().parent)
W, H, FPS = 1920, 1080, 24
model = json.loads(Path("models.json").read_text())
tracks = [
    (float(a), float(b), v)
    for a, b, v in [line.split("|") for line in Path("captions.txt").read_text().splitlines()]
]

ink = 0xFF16171D
paper = 0xFFFAF9F6
wash = 0xFFF2EFE7
soft = 0xFF4C4E58
muted = 0xFF686B78
blue = 0xFF3D4DB3
deep = 0xFF2E3A87
pale = 0xFFE0E3F1
sky = 0xFF96A3DD
ochre = 0xFF8A5E1F
grid = 0xFFCDD0D8
white = 0xFFFFFFFF


def clip(x):
    return max(0.0, min(1.0, x))


def ease(x):
    a = clip(x)
    return a * a * (3 - 2 * a)


def q(t, start, end):
    return ease((t - start) / (end - start))


def mix(a, b, x):
    return a + (b - a) * x


def tint(x, y, v):
    return 0xFF000000 | sum(round(mix((x >> k) & 255, (y >> k) & 255, v)) << k for k in (0, 8, 16))


def alpha(col, a):
    return (int(255 * clip(a)) << 24) | (col & 0xFFFFFF)


def paint(col, a=1, width=0):
    p = sk.Paint(Color=alpha(col, a), AntiAlias=True)
    if width:
        p.setStyle(sk.Paint.kStroke_Style)
        p.setStrokeWidth(width)
        p.setStrokeCap(sk.Paint.kRound_Cap)
        p.setStrokeJoin(sk.Paint.kRound_Join)
    return p


files = {
    "r": "Newsreader-Full-400.ttf",
    "b": "Newsreader-Full-500.ttf",
    "i": "Newsreader-FullItalic-400.ttf",
    "m": "IBMPlexMono-Regular.ttf",
    "M": "IBMPlexMono-SemiBold.ttf",
    "p": "proof-unicode.ttf",
    "n": "DejaVuSans.ttf",
}
dirs = [Path("assets"), Path("/usr/share/fonts/truetype/dejavu")]
faces = {
    key: sk.Typeface.MakeFromFile(str(next(d / file for d in dirs if (d / file).is_file())))
    for key, file in files.items()
}


@lru_cache(maxsize=220)
def font(k, sz):
    f = sk.Font(faces[k], float(sz))
    f.setSubpixel(True)
    f.setEdging(sk.Font.Edging.kAntiAlias)
    f.setHinting(sk.FontHinting.kNone)
    return f


def text(x, y, s, sz=32, col=ink, f="r", align="l", a=1, mw=None):
    if a < 0.005:
        return
    s = str(s)
    fo = font(f, sz)
    if fo.unicharToGlyph(ord("−")) == 0 and "−" in s:
        s = s.replace("−", "-")
    if 0 in fo.textToGlyphs(s):
        fo = font("n", sz)
    w = fo.measureText(s)
    if mw and w > mw:
        fo = font(f, round(sz * mw / w - 0.4, 1))
        w = fo.measureText(s)
    if align == "c":
        x -= w * 0.5
    if align == "r":
        x -= w
    cv.drawString(s, x, y, fo, paint(col, a))


def line(x, y, u, v, col=grid, w=2, a=1):
    cv.drawLine(x, y, u, v, paint(col, a, w))


def dot(x, y, r, col, a=1, w=0):
    if r > 0:
        cv.drawCircle(x, y, r, paint(col, a, w))


def rect(x, y, w, h, col, a=1, r=0):
    p = paint(col, a)
    cv.drawRoundRect(sk.Rect.MakeXYWH(x, y, w, h), r, r, p)


def dash(x, y, u, v, col=ochre, a=1, step=20, w=3):
    p = paint(col, a, w)
    p.setPathEffect(sk.DashPathEffect.Make([step * 0.42, step * 0.58], 0))
    cv.drawLine(x, y, u, v, p)


def stroke(pts, col, w=3, a=1, fill=False):
    if len(pts) < 2 or a < 0.003:
        return
    path = sk.Path()
    path.moveTo(*pts[0])
    for x, y in pts[1:]:
        path.lineTo(x, y)
    if fill:
        path.close()
    cv.drawPath(path, paint(col, a, 0 if fill else w))


@lru_cache(maxsize=64)
def formula(name):
    return sk.Image.open("eq/" + name + ".png")


def eq(x, y, name, width, a=1, align="l"):
    """Use the visual centerline as the vertical anchor for displayed math."""
    if a <= 0.001:
        return
    img = formula(name)
    h = width * img.height() / img.width()
    if align == "c":
        x -= width / 2
    cv.drawImageRect(
        img,
        sk.Rect.MakeXYWH(x, y - h / 2, width, h),
        sk.SamplingOptions(sk.FilterMode.kLinear, sk.MipmapMode.kNone),
        paint(white, a),
    )


ag = model["alloy"]
tx = np.array(ag["t"])
freq = np.array(ag["levels"])
tau = -0.0025


def chart(X, Y, width, height, lo, hi, bottom, top):
    return (
        lambda x: X + width * (x - lo) / (hi - lo),
        lambda y: Y + height * (top - y) / (top - bottom),
    )


pore = model["mof"]
xyz = np.array(pore["xyz"])
els = np.array(pore["symbols"])
i, j = np.triu_indices(len(els), 1)
rs = np.linalg.norm(xyz[i] - xyz[j], axis=1)
oxygen = (els[i] == "O") & (els[j] == "O") & (rs > 3) & (rs <= 3.1)
added = list(zip(i[oxygen].tolist(), j[oxygen].tolist()))
assert len(added) == 24


uu = np.linspace(0, 1, 481)
delta = np.array([levels.L(u) - np.linalg.eigvalsh(levels.matrix(u))[0] for u in uu])
slopes = levels.slopes()
star = -1 / slopes[0]
evidence = crosscheck.check()

logo = sk.Image.open("assets/mark.png")


def label(x, y, s, c=soft, a=1, align="l", size=25):
    text(x, y, s, size, c, "m", align, a)


def title(x, y, s, size=84, a=1, c=ink, fn="r"):
    text(x, y + (1 - a) * 16, s, size, c, fn, "l", a)


def para(y, s, a=1, x=120, c=soft):
    text(x, y, s, 39, c, "r", "l", a)


def focus(x, y, r, c=blue, a=1):
    dot(x, y, r * 2.3, c, 0.09 * a)
    dot(x, y, r + 3, paper, a)
    dot(x, y, r, c, a)


def brand(y=47):
    cv.drawImageRect(
        logo, sk.Rect.MakeXYWH(90, y - 22, 93, 93), sk.SamplingOptions(sk.FilterMode.kLinear)
    )
    text(194, y + 39, "Lupine Science", 43, ink, "b")


def border(k):
    brand()
    label(
        1800,
        79,
        [
            "01    THE HIDDEN CROSSING",
            "02    SILVER–NICKEL",
            "03    IRMOF-1",
            "04    TWO ROWS",
            "05    EQUALITY",
            "06    THE FIRST CONTACT",
        ][k],
        deep,
        1,
        "r",
        24,
    )
    line(118, 121, 1802, 121, grid, 1.6)


def cite(s, a=1):
    label(120, 914, s, muted, a, size=21)


def center(y, s, sz=64, a=1, c=ink):
    text(960, y, s, sz, c, "r", "c", a)


def layer(a):
    cv.saveLayerAlpha(sk.Rect.MakeLTRB(0, 124, W, 950), round(255 * clip(a)))


def finish():
    cv.restore()


def ell(x, y, rx, ry, col, a=1):
    cv.drawOval(sk.Rect.MakeXYWH(x - rx, y - ry, 2 * rx, 2 * ry), paint(col, a))


def sphere(x, y, r, c, a=1):
    p = sk.Paint(AntiAlias=True)
    p.setShader(
        sk.GradientShader.MakeRadial(
            (float(x - 0.32 * r), float(y - 0.48 * r)),
            float(1.64 * r),
            [
                alpha(tint(c, white, 0.79), a),
                alpha(tint(c, white, 0.17), a),
                alpha(c, a),
                alpha(tint(c, ink, 0.62), a),
            ],
            [0, 0.42, 0.62, 1],
        )
    )
    cv.drawCircle(float(x), float(y), float(r), p)
    dot(x, y, r, deep, 0.36 * a, 1.1)


def intro(t):
    # Four repeated low levels. Height is strictly schematic, no interpolation of endpoint guards.
    show = 1 - q(t, 11.78, 12.57)
    if show:
        layer(show)
        title(119, 266, "What a determinant misses", 95)
        label(121, 340, "TWO ROWS    /    THREE ELECTRONS    /    56 STATES", blue)
        pattern(0.19 + 0.81 * q(t, 0, 4.2), 1264, 321, 9.3, 1 - q(t, 4.02, 4.51))
        for i, x in enumerate([121, 1004]):
            a = 1 if i == 0 else q(t, 4.36, 5.05)
            y = 451
            label(x, y, "u = " + evidence["u"][i + 1], ink, a, size=40)
            eq(x, 540, "det", 490, a * q(t, 1.89 + i * 2.95, 2.88 + i * 2.95))
            f = q(t, 6.41 + i * 0.68, 7.38 + i * 0.68)
            dash(x, 706, x + 709, 706, muted, a, 17, 2.1)
            label(x + 722, 715, "L", muted, a, size=26)
            for j in range(4):
                z = (
                    q(t, 6.25 + j * 0.24, 7.42 + j * 0.24)
                    if not i
                    else q(t, 7.93 + j * 0.19, 9.95 + j * 0.19)
                )
                xj = x + j * 164 + 73
                yj = 706 - 68 * z if not i else 706 - 68 + 136 * z
                line(xj - 58, yj, xj + 58, yj, [ink, blue][i], 5, a * f)
                focus(xj, yj, 8, [ink, blue][i], a * f)
            d = q(t, 7.56 if not i else 10.42, 8.21 if not i else 11)
            label(x, 855, "STATES BELOW L", soft, d, size=26)
            text(x + 305, 859, str(evidence["counts"][i + 1]), 80, blue, "b", a=d)
        line(946, 400, 946, 851, grid, 1.5, q(t, 4.35, 4.91))
        cite(
            "L is the exact Müller minimum   ·   schematic levels   /   exact counts from energy/crosscheck.py"
        )
        finish()
    if t > 12:
        a = q(t, 12.05, 12.89)
        layer(a)
        label(124, 266, "RHIZO     /     A RESEARCH NOTE FOR SINAN GÖKMEN", blue, size=26)
        title(117, 461, "Where the", 131)
        title(117, 612, "count changes", 135, q(t, 12.66, 13.5), blue, "i")
        para(760, "Crystal inertia and the two-row Müller bound")
        label(123, 853, "VIF    ×    GLN", deep, size=28)
        # Draw a view of the same normalized spectral lines used at the close.
        for i, d in enumerate(np.unique(np.round(slopes, 10))):
            x0, y0 = 1026, 426
            u = 0.67 + 0.33 * q(t, 12.15 + i * 0.08, 18.95)
            x1 = x0 + 738 * u
            y1 = y0 - 322 * d * u
            col = blue if i == 0 else tint(deep, sky, 0.45 + 0.38 * i / 10)
            line(x0, y0, x1, y1, col, 4 if i == 0 else 2.1)
            dot(x1, y1, 7.3, col)
        dash(1015, 748, 1792, 748, ochre, 0.74, 22, 2.3)
        focus(1026 + 738 * star, 748, 11, blue, q(t, 15.6, 16.6))
        label(1791, 861, "CONGRUENT PENCIL    /    I + uK", soft, 1, "r", 21)
        finish()


def spectrum(X, Y, w, h, lo, hi, low, high, f=1):
    xx, yy = chart(X, Y, w, h, lo, hi, low, high)
    cv.save()
    cv.clipRect(sk.Rect.MakeXYWH(X, Y, w, h))
    rect(X, yy(tau), w, h, blue, 0.046)
    for l, r, d, n in ag["boxes"]:
        if n == 1 and l < hi and r > lo:
            rect(xx(l), Y, xx(r) - xx(l), h, blue, 0.11)
    dash(X, yy(tau), X + w, yy(tau), ochre, 1, 24, 2.4)
    cv.clipRect(sk.Rect.MakeXYWH(X, Y, w * f, h))
    idx = np.arange(
        max(0, tx.searchsorted(lo) - 1),
        min(len(tx), tx.searchsorted(hi) + 2),
        max(1, int((hi - lo) * 12)),
    )
    for j, c in [(1, ink), (0, blue)]:
        linepts = list(zip(xx(tx[idx]), yy(freq[idx, j])))
        stroke(linepts, c, 4.8)
    cv.restore()
    return xx, yy


def alloy(t):
    a = 1 - q(t, 8.48, 9.21)
    if a:
        layer(a)
        title(117, 243, "The uniform scan misses both windows", 80)
        label(119, 311, "B1 AgNi   /   EMPIRICAL POTENTIAL   /   RETROSPECTIVE", blue, size=24)
        label(1801, 310, "q = (t, ¼, ¾)", soft, 1, "r", 28)
        X, Y, w, h = 250, 381, 1509, 384
        xx, yy = spectrum(X, Y, w, h, 0.25, 0.5, -0.83, 0.62, 0.08 + 0.92 * q(t, 0, 4.1))
        for v in [-0.5, 0, 0.5]:
            label(213, yy(v) + 7, f"{v:g}", soft, 1, "r")
        label(120, 383, "THz²", muted)
        for j in range(5):
            label(xx(0.25 + j / 16), 819, ["¼", "5/16", "3/8", "7/16", "½"][j], soft, 1, "c")
        for i, (u, f, g) in enumerate(ag["uniform"]):
            b = q(t, 2.7 + i * 0.144, 3.25 + i * 0.144)
            line(xx(u), Y, xx(u), Y + h, muted, 1, 0.36 * b)
            dot(xx(u), yy(f), 11, paper, b)
            dot(xx(u), yy(f), 7, ink, b)
            label(xx(u), 358, str(int(f < tau) + int(g < tau)), blue, b, "c", 26)
        label(1800, 820, "t", blue)
        label(807, yy(tau) - 23, "τ = −0.0025 THz²", ochre)
        for z in (0.27946, 0.47054):
            focus(xx(z), yy(tau), 10, blue, q(t, 6.91, 7.63))
        cite(
            "Two lowest signed squared frequencies   /   16³ Fourier model   ·   points from a separate 64 × 4 × 4 calculation"
        )
        finish()
    if t > 8.5:
        layer(q(t, 8.5, 9.2))
        title(117, 241, "One mode lies below the cutoff", 79)
        a = 1 - q(t, 13.26, 14.15)
        eq(120, 342, "phase", 533, a)
        label(786, 335, "GLN   /   TRANSLATION PHASE", deep, a, size=23)
        label(786, 381, "RHIZO   /   INTERVAL BOUND AND BISECTION", soft, a, size=23)
        label(
            119,
            331,
            "2 TARGETS     /     2 DISPLACEMENT SCALES     /     ONE CORRELATED TEST",
            blue,
            1 - a,
            size=25,
        )
        for j, (u, f, g) in enumerate(ag["targets"]):
            X = 184 + 865 * j
            Y, h, w = 457, 302, 725
            m = [0.27946, 0.47054][j]
            z = 0.00035 + 0.0023 * (1 - q(t, 8.91, 12.55))
            xx, yy = spectrum(X, Y, w, h, m - z, m + z, tau - 16 * z, tau + 16 * z)
            line(X, Y, X, Y + h, grid, 1.7)
            line(X, Y + h, X + w, Y + h, grid, 1.7)
            label(X - 11, yy(tau) + 9, "τ", ochre, 1, "r", 30)
            label(X + w, 428, "THz²", soft, 1, "r", 21)
            label(X - 12, Y + 12, f"{tau + 16 * z:.3f}", muted, 1, "r", 20)
            label(X - 12, Y + h, f"{tau - 16 * z:.3f}", muted, 1, "r", 20)
            for k, v in enumerate([u - z * 0.76, u + z * 0.77]):
                v = m + (-z if k == 0 else z)
                label(xx(v), 806, f"{v:.5f}", soft, 1, "l" if not k else "r", 23)
            b = q(t, 13.6 + j * 0.42, 14.49 + j * 0.42)
            line(xx(u), Y, xx(u), Y + h, ink, 2, b)
            label(xx(u), 434, "t = " + ["19/68", "32/68"][j], deep, b, "c", 29)
            for level, col in [(f, blue), (g, ink)]:
                focus(xx(u), yy(level), 10, col, q(t, 14.41 + j * 0.51, 15.35 + j * 0.51))
        label(
            119,
            905,
            "93 boxes   /   4 bands unresolved at depth 16   /   assumed numerical allowance 10⁻⁵ THz²",
            soft,
            a,
            size=22,
        )
        label(
            119,
            905,
            "Compact and rectangular cells agree at both steps   /   max matrix discrepancy 9.88 × 10⁻⁹ THz²",
            soft,
            1 - a,
            size=22,
        )
        finish()


def framework(t):
    b = q(t, 9.32, 10.16)
    title(117, 248, "A reusable interior", 82, 1 - b)
    title(117, 248, "A path that winds", 82, b)
    label(121, 323, "IRMOF-1   /   SPRING MODEL", deep)
    a = 1 - b
    eq(121, 451, "schur", 684, a)
    para(558, "294 interior coordinates", a)
    para(612, "24 at the zinc interface", a)
    z = q(t, 5.09, 6.55) * a
    title(116, 786, "256 / 256", 102, z, blue)
    label(122, 846, "64 WAVEVECTORS   ×   4 THRESHOLDS", soft, z, size=23)
    cite("Baseline   /   128 contacts   ·   106 sites in the primitive cell", a)
    label(122, 423, "SEPARATE STRESS TEST    /    3.0 → 3.1 Å", ochre, b, size=24)
    para(494, "24 extra oxygen contacts", b)
    eq(121, 598, "gauge", 401, q(t, 10.31, 11.13))
    for j, (v, n, k) in enumerate(
        [
            ("Interface", "Reduced", "Full solves"),
            ("Zn", "0/32", "8/8"),
            ("Zn + O", "24/32", "8/8"),
            ("Zn + O + H", "32/32", "0/8"),
        ]
    ):
        aa = q(t, 11.74 + j * 1.4, 12.35 + j * 1.4)
        for xx, tv in [(120, v), (431, n), (685, k)]:
            label(xx, 693 + 52 * j, tv, blue if j == 2 else ink, aa, size=(24 if not j else 28))
    cite("Zn + O   /   at τ = 0.005 the margin test fails at all eight points", q(t, 16.36, 17.49))
    # A finite cage reconstructed from the actual RASPA2 geometry.
    yaw = -0.34 + 0.058 * t
    ax = 0.22 + 0.17 * sin(0.34 * t)
    X, Y, Z = (
        xyz
        @ np.array([[cos(yaw), 0, sin(yaw)], [0, 1, 0], [-sin(yaw), 0, cos(yaw)]])
        @ np.array([[1, 0, 0], [0, cos(ax), -sin(ax)], [0, sin(ax), cos(ax)]])
    ).T
    scale = (27 + 1.2 * sin(t * 0.43)) / (1 - Z / 96)
    X, Y = 1360 + X * scale, 519 + Y * scale
    parts = [(v, 0, i, 0) for i, v in enumerate(Z)]
    for j, edges in enumerate([pore["edges"], added]):
        if j and not b:
            continue
        parts.extend([((Z[u] + Z[v]) / 2, j + 1, u, v) for u, v in edges])
    for z, k, u, v in sorted(parts):
        d = clip(0.56 + 0.041 * z)
        if k == 0:
            el = els[u]
            col = dict(Zn=deep, O=blue, C=0xFF7E8597, H=0xFFDBDBE2)[el]
            r = dict(Zn=0.58, O=0.36, C=0.284, H=0.182)[el] * scale[u]
            if el == "O":
                dot(X[u], Y[u], r + 5, ochre, b * 0.55, 1.35)
            sphere(X[u], Y[u], r, tint(paper, col, 0.59 + 0.41 * d))
        elif k == 1:
            line(X[u], Y[u], X[v], Y[v], tint(grid, soft, d), 4.4)
        else:
            dash(X[u], Y[u], X[v], Y[v], ochre, b, 12, 4.2)
    label(1362, 916, "CAGE FRAGMENT   /   RASPA2   ·   Zn, O, C, H", muted, 1, "c", 20)


def axes(X, Y, w, h, ylo, yhi, ticks):
    xx, yy = chart(X, Y, w, h, 0, 1, ylo, yhi)
    for y, s in ticks:
        if y == 0:
            dash(X, yy(y), X + w, yy(y), ochre, 1, 19, 2.4)
        else:
            line(X, yy(y), X + w, yy(y), grid, 1.7)
        label(X - 13, yy(y) + 9, s, ochre if y == 0 else soft, 1, "r", 23)
    for u, s in [(0, "0"), (0.25, "¼"), (0.5, "½"), (0.75, "¾"), (1, "1")]:
        line(xx(u), Y, xx(u), Y + h, grid, 1.25)
        label(xx(u), Y + h + 43, s, soft, 1, "c")
    label(X + w + 36, Y + h + 43, "u", deep, size=29)
    return xx, yy


def tworows(t):
    a = 1 - q(t, 8.31, 9.12)
    if a:
        layer(a)
        title(119, 254, "Where does the bound first fail?", 86)
        label(119, 346, "VIF   /   TwoRows.three_electrons", deep, size=26)
        eq(122, 465, "violate", 478, q(t, 1.4, 2.37))
        para(585, "Proved for  0.98 ≤ u ≤ 1", q(t, 3.92, 4.59), c=blue)
        para(658, "Three electrons, two spin states", 1)
        para(715, "and hopping −1 along each row.", 1)
        # Schematic of the four sites in TwoRows.W. Each site has two spin orbitals.
        for j in range(2):
            y = 384 + 304 * j
            line(1110, y, 1664, y, blue, 5)
            label(1387, y - 20, "−1", blue, 1, "c", 30)
            for x in [1110, 1664]:
                dash(x, 384, x, 688, ochre, 0.8, 19, 3)
                label(x - 27, 548, "u", ochre, size=31)
        for j in range(2):
            for x in (1110, 1664):
                y = 384 + 304 * j
                dot(x, y, 77, blue, 0.075)
                dot(x, y, 77, blue, 1, 2)
                for l in range(2):
                    sphere(x - 28 + 56 * l, y, 25, deep if l == 0 else sky)
        label(1387, 837, "SITE ENERGY 1 FOR DOUBLE OCCUPANCY", soft, 1, "c", 23)
        cite("Gökmen   /   two-row model   ·   § IV A   /   all energies in hopping units")
        finish()
    if t > 8.48:
        layer(q(t, 8.48, 9.19))
        label(119, 221, "GÖKMEN   /   mueller_circles.py", deep, size=24)
        eq(118, 341, "r", 435)
        for i in range(8):
            f = q(t, 9.42 + 0.14 * i, 10.69 + 0.14 * i)
            x = 123 + i * 85
            rect(x, 458, 64, 112, pale, 1)
            rect(x, 570 - 42 * f, 64, 42 * f, blue)
        para(641, "Uniform orbital densities", q(t, 11.08, 11.9))
        label(122, 716, "RHIZO   /   ATTAINED MINIMUM", deep, q(t, 13.42, 14.36), size=24)
        eq(122, 809, "minimum", 687, q(t, 13.42, 14.36))
        label(1022, 221, "ENERGY GAP     L(u) − E₀(u)", deep)
        xx, yy = axes(
            1025,
            282,
            688,
            445,
            -0.177,
            0.076,
            [(-0.15, "−0.15"), (-0.10, "−0.10"), (-0.05, "−0.05"), (0, "0"), (0.05, "0.05")],
        )
        rect(xx(0.98), 282, xx(1) - xx(0.98), 445, blue, 0.15)
        u = 0.02 + 0.98 * q(t, 9.14, 16.46)
        sub = max(1, int(480 * u))
        stroke(list(zip(xx(uu[: sub + 1]), yy(delta[: sub + 1]))), blue, 5)
        focus(xx(u), yy(np.interp(u, uu, delta)), 8, blue, 1 - q(t, 16.77, 17.23))
        b = q(t, 14.34, 15.13)
        line(xx(star), yy(0), xx(star), 727, ochre, 2, b)
        focus(xx(star), yy(0), 9, ochre, b)
        label(1024, 859, "First contact near 0.80824", ochre, b, size=29)
        cite(
            "Density domain   /   0 ≤ γ ≤ I,  trace 3   ·   c = (1 + √17) / 4   ·   no fixed row or spin populations"
        )
        finish()


def witness(t):
    change = q(t, 11.7, 12.51)
    if 1 - change:
        layer(1 - change)
        title(118, 247, "The gap is a sum of squares", 84)
        label(120, 333, "ONE ORDERED PAIR OF ROW–SPIN CHANNELS", deep)
        eq(124, 464, "pair", 584)
        para(577, "Within a row, w = 1.")
        para(639, "Across rows, w = u.")
        para(746, "p, q are normalized sums.")
        para(808, "m, n are normalized differences.")
        line(909, 297, 909, 827, grid, 2)
        for j, n in enumerate(["a", "b", "m", "n"]):
            y = 365 + 134 * j
            a = q(t, 3.39 + j * 1.12, 4.38 + j * 1.12)
            label(1013, y + 6, "0" + str(j + 1), blue, a, size=23)
            eq(1121, y + 10 * (1 - a), n, [354, 328, 383, 178][j], a)
            z = q(t, 9.1 + 0.25 * j, 9.64 + 0.25 * j)
            label(1720, y + 9, "≥ 0", blue, z, "r", 34)
            if j < 3:
                line(1012, y + 65, 1720, y + 65, grid, 1.5, a)
        cite("Partner.partner_floor   /   a block of the pair operator minus t I   ·   0 ≤ u ≤ 1")
        finish()
    if change:
        layer(change)
        title(119, 252, "One witness for the whole interval", 80)
        eq(119, 453, "root", 802)
        eq(119, 651, "null", 701, q(t, 13.75, 14.61))
        eq(119, 797, "sat", 442, q(t, 15.96, 16.72))
        x0, y0, step = 1155, 297, 67
        for k in range(8):
            for j in range(8):
                x = x0 + k * step
                y = y0 + j * step
                rect(x, y, step - 4, step - 4, grid, 0.39)
                if k // 2 == j // 2:
                    a = q(t, 12.02 + 0.47 * (k // 2), 12.79 + 0.47 * (k // 2))
                    rect(x, y, step - 4, step - 4, deep if k == j else sky, a)
                    text(
                        x + 31,
                        y + 47,
                        "c" if k == j else "1",
                        46,
                        white if k == j else ink,
                        "i" if k == j else "r",
                        "c",
                        a,
                    )
        label(1419, 875, "√γ    /    UP TO SCALE", soft, 1, "c", 22)
        cite("Each nonzero block has w = 1   ·   the Coulomb term also attains equality")
        finish()


hops = np.array(crosscheck.shifted(crosscheck.Q(4, 5), crosscheck.Q(-1)))


def pattern(t, x0, y0, step, a):
    rect(x0 - 7, y0 - 7, 56 * step + 14, 56 * step + 14, pale, a * 0.61)
    for i in range(56):
        r = a * (0.12 + 0.88 * clip(t * 58 - i))
        for j in np.flatnonzero(hops[i]):
            c = ink if i == j else ochre if hops[i, j] > 0 else blue
            rect(x0 + j * step, y0 + i * step, step - 0.6, step - 0.6, c, r)
    if t < 1:
        line(x0, y0 + t * 56 * step, x0 + 56 * step, y0 + t * 56 * step, blue, 2, 0.67 * a)


def pencil(t):
    a = 1 - q(t, 4.61, 5.25)
    if a:
        layer(a)
        title(119, 241, "Count negative pivots", 83)
        label(122, 336, "SPIN → COLUMN → ROW    /    SIGNED BASIS CHANGE", blue)
        eq(125, 450, "shift", 571)
        for i in (0, 1):
            b = q(t, 1.26 + i * 0.79, 2.15 + i * 0.79)
            label(121, 600 + i * 91, evidence["u"][i + 1], ink, b, size=41)
            label(
                604,
                600 + i * 91,
                "→   " + str(evidence["counts"][i + 1]) + " below",
                blue,
                b,
                size=39,
            )
        para(801, "Both counts survive a ±10⁻¹⁴ energy guard.", q(t, 2.79, 3.57))
        pattern(q(t, 0, 3.84), 1121, 221, 10.45, 1)
        label(1411, 864, "40 POSITIVE AND 80 NEGATIVE DIRECTED HOPS", soft, 1, "c", 21)
        cite(
            "Integer Bareiss elimination   /   the wider ±10⁻¹³ guard leaves the left input unresolved"
        )
        finish()
    b = q(t, 4.9, 5.53) * (1 - q(t, 13.46, 14.16))
    if b:
        layer(b)
        title(121, 259, "One contact with the ground energy", 82)
        eq(124, 408, "scale", 644)
        eq(124, 571, "pencil", 536)
        para(710, "Congruence preserves inertia.", 1)
        label(1015, 326, "TRANSFORMED LEVELS    /    1 + uβᵢ", deep, size=22)
        xx, yy = axes(
            1017, 349, 699, 382, -0.35, 1.62, [(0, "0"), (0.5, "½"), (1, "1"), (1.5, "1½")]
        )
        u = q(t, 5.41, 12.3)
        for d in np.unique(np.round(slopes, 11))[::-1]:
            col = blue if d < -1 else muted
            line(xx(0), yy(1), xx(1), yy(1 + d), col, 1.8, 0.24)
            line(xx(0), yy(1), xx(u), yy(1 + u * d), col, 4.9 if d < -1 else 2.6)
            dot(xx(u), yy(1 + u * d), 6.2, col)
        focus(xx(star), yy(0), 10, ochre, q(t, 10.32, 11))
        eq(960, 883, "star", 1164, q(t, 8.75, 9.55), "c")
        finish()
    if t > 13.93:
        layer(q(t, 13.93, 14.56))
        label(122, 239, "CHECKED IN LEAN    /    VIF.TwoRows    /    THREE ELECTRONS", blue)
        title(116, 393, "The same density attains the minimum.", 82)
        title(116, 516, "Above contact, a fixed state lies lower.", 88, 1, blue, "i")
        line(119, 611, 1798, 611, grid, 2)
        label(121, 695, "MÜLLER MINIMUM", deep)
        label(998, 695, "FIXED TRIAL STATE", deep)
        para(770, "All physical densities of trace three")
        para(770, "From u = 0.808240087240 to 1", x=998)
        label(121, 855, "Minimum.lean    /    minimum", soft, size=24)
        label(998, 855, "Fixed.lean    /    fixed_violation_hi", soft, size=24)
        finish()


scenes = [intro, alloy, framework, tworows, witness, pencil]
buf = np.zeros((H, W, 4), np.uint8)
srf = sk.Surface.MakeRasterDirect(sk.ImageInfo.MakeN32Premul(W, H), buf)


def render(t, subs=True):
    global cv
    cv = srf.getCanvas()
    cv.clear(paper)
    k = min(5, int(t // 20))
    local = t - 20 * k
    scenes[k](local)
    if k > 0 and local < 0.31:
        rect(0, 121, W, 825, paper, 1 - q(local, 0, 0.31))
    if local > 19.69 and k != 5:
        rect(0, 121, W, 825, paper, q(local, 19.69, 20))
    border(k)
    line(119, 948, 1802, 948, grid, 1.5)
    if subs:
        for start, stop, s in tracks:
            if start <= t < stop:
                text(960, 1026, s, 46, ink, "b", "c", 1, 1680)
    return buf


def srt():
    def ts(t):
        m, s = divmod(t, 60)
        return "00:%02d:%06.3f" % (m, s)

    rows = []
    for j, (a, b, s) in enumerate(tracks):
        a, b = [ts(v).replace(".", ",") for v in (a, b)]
        if len(s) > 48:
            i = min([i for i, c in enumerate(s) if c == " "], key=lambda i: abs(i - len(s) * 0.5))
            s = s[:i] + "\n" + s[i + 1 :]
        rows.append(f"{j + 1}\n{a} --> {b}\n{s}\n")
    Path("Count.srt").write_text("\n".join(rows), encoding="utf-8")


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--frames", nargs="+", type=float)
    p.add_argument("--audio", default="../Count.mp4", help="Reuse the published audio track")
    p.add_argument("--out", default="Rebuilt.mp4")
    p.add_argument("--clean", action="store_true")
    args = p.parse_args()
    if args.frames:
        Path("stills").mkdir(exist_ok=True)
        for t in args.frames:
            Image.fromarray(render(t, not args.clean)[:, :, 2::-1]).resize(
                (960, 540), Image.Resampling.LANCZOS
            ).save(f"stills/{t:06.2f}.png")
        return
    if Path(args.out).resolve() == Path(args.audio).resolve():
        p.error("Choose a new output file")
    srt()
    command = [
        "ffmpeg",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "rawvideo",
        "-pixel_format",
        "bgra",
        "-video_size",
        "1920x1080",
        "-framerate",
        str(FPS),
        "-i",
        "-",
        "-i",
        args.audio,
        "-i",
        "chapters.txt",
        "-map",
        "0:v",
        "-map",
        "1:a",
        "-map_metadata",
        "2",
        "-map_chapters",
        "2",
        "-c:a",
        "copy",
        "-threads",
        "4",
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "15",
        "-pix_fmt",
        "yuv420p",
        "-vf",
        "scale=in_range=pc:out_range=tv:out_color_matrix=bt709",
        "-color_primaries",
        "bt709",
        "-color_trc",
        "bt709",
        "-colorspace",
        "bt709",
        "-movflags",
        "+faststart",
        args.out,
    ]
    with subprocess.Popen(command, stdin=subprocess.PIPE) as proc:
        for i in range(FPS * 120):
            proc.stdin.write(render(i / FPS, not args.clean))
            if i % (FPS * 10) == 0:
                print(i // FPS, flush=True)
        proc.stdin.close()
        if proc.wait():
            sys.exit(1)


if __name__ == "__main__":
    main()
