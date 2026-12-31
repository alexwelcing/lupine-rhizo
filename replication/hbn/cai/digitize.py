"""Optionally recreate compact numerical observations from two published PDFs.

Usage: python digitize.py main.pdf supplement.pdf > new-observations.json
Requires NumPy, SciPy, Pillow and Poppler pdfimages. Does not fetch files.
"""

import argparse
import hashlib
import json
import subprocess
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image
from scipy.optimize import curve_fit
from scipy.signal import find_peaks

MAIN = "f3527c1496ffddfd5b0d306951e926042694e6ad7ee7e657ffa15293b093d646"
SI = "3a398959072001305b7d541a2afe809f5848613846e13821816f092223ed4e9b"


def images(pdf, digest, start, end):
    if hashlib.sha256(pdf.read_bytes()).hexdigest() != digest:
        raise ValueError(
            "Unexpected PDF version. Recheck axes and extraction against this version."
        )
    with tempfile.TemporaryDirectory() as temp:
        prefix = Path(temp) / "fig"
        subprocess.run(
            ["pdfimages", "-f", str(start), "-l", str(end), "-png", str(pdf), str(prefix)],
            check=True,
        )
        return [
            np.asarray(Image.open(p).convert("RGB"), float)
            for p in sorted(Path(temp).glob("*.png"))
        ]


def profile(x, y):
    # Composite pseudo-Voigt profile. Image coordinates increase downward.
    def model(x, b, a, c, h, r):
        u = ((x - c) / h) ** 2
        return b - a * ((1 - r) * 2 ** (-u) + r / (1 + u))

    p = [y.max(), np.ptp(y), x[y.argmin()], 24, 0.25]
    a, _ = curve_fit(
        model, x, y, p0=p, bounds=([-100, 1, x.min(), 3, 0], [800, 400, x.max(), 70, 1])
    )
    return [round(float(v), 5) for v in (a[2], 2 * a[3])]


def g_modes(img):
    # Search windows are specified in image pixels, not fitted to reported data.
    rows = {}
    for name, xc in [("10", 515), ("nat", 320), ("11", 249)]:
        rows[name] = []
        for y0, y1 in [(26, 192), (195, 302), (340, 418), (450, 521)]:
            x0 = xc - 56
            z = img[y0:y1, x0 : xc + 56]
            if name == "nat":
                w = np.maximum(0, 225 - z.max(axis=2))
            else:
                k = 0 if name == "10" else 2
                w = (z[:, :, k] - z[:, :, 2 - k] - 100).clip(min=0)
            if y0 == 26:  # Mask labels at top of bulk traces.
                w[:34, :37] = 0
                w[:34, 70:] = 0
            y, x = np.where(w > 0)
            ux = np.unique(x)
            if len(ux) < 95:
                raise ValueError("Too few populated columns")
            uy = np.array([np.average(y[x == v], weights=w[y[x == v], v]) for v in ux])
            center, width = profile(ux + x0, uy)
            rows[name].append([center, width])
    return rows


def hot_plate(img):
    marks = {}
    for name, channel, x0, x1 in [("10", 0, 492, 548), ("11", 2, 217, 269)]:
        s = (img[:, :, channel] - img[:, :, 2 - channel]).clip(min=0)
        ys = find_peaks(s[735:1135, x0:x1].sum(axis=1), distance=20)[0] + 735
        if len(ys) != 13:
            raise ValueError("Missing hot-plate marker")
        marks[name] = []
        for row in ys:
            y, x = np.where(s[row - 4 : row + 5, x0:x1] > 230)
            marks[name].append(
                [round(float(x0 + x.mean()), 4), round(float(row - 4 + y.mean()), 4)]
            )
    return marks


def conductivity(main, s7):
    # Rectangle seeds contain exactly one error-bar center. The dominant colored
    # column/row identify the vertical/horizontal bars independently of the legend.
    seeds = {
        "1L10": [(899, 186), (961, 298), (1014, 390), (1100, 438), (1182, 461)],
        "1L11": [(902, 216), (964, 231), (1023, 330), (1107, 395), (1205, 454)],
        "2L10": [(264, 98), (296, 108), (324, 117), (371, 123)],
        "2L11": [(272, 287), (301, 297), (337, 309), (375, 327)],
        "3L10": [(687, 97), (720, 113), (751, 128), (790, 130)],
        "3L11": [(689, 294), (716, 310), (755, 309), (796, 312)],
    }
    markers = {}
    for name, centers in seeds.items():
        img = main if name.startswith("1L") else s7
        c = 0 if name.endswith("10") else 2
        color = np.maximum(0, img[:, :, c] - img[:, :, 2 - c])
        markers[name] = []
        for x, y in centers:
            rx, ry = (13, 20) if img is main else (8, 8)
            window = color[y - ry : y + ry + 1, x - rx : x + rx + 1]

            def center(offset, weights):
                select = weights >= 0.7 * weights.max()
                return round(
                    float(offset + np.average(np.flatnonzero(select), weights=weights[select])), 3
                )

            markers[name].append([center(x - rx, window.sum(0)), center(y - ry, window.sum(1))])
    return markers


def power_series(img):
    # At each abscissa recover the 17 vertically offset traces in order.
    series = {}
    for label, xc in [("10", 282), ("11", 771)]:
        rows = []
        for x in range(xc - 60, xc + 61):
            dark = 255 - img[15:605, x].mean(1)
            peaks, meta = find_peaks(dark, distance=7, height=47)
            if len(peaks) > 17:
                peaks = peaks[np.sort(np.argsort(meta["peak_heights"])[-17:])]
            if len(peaks) != 17:
                continue
            centers = []
            for p in peaks:
                wh = np.arange(p - 2, p + 3)
                centers.append(15 + np.average(wh, weights=dark[wh]))
            rows.append([x, *centers])
        z = np.array(rows)
        if len(z) < 115:
            raise ValueError("Stacked traces unresolved")
        series[label] = [profile(z[:, 0], y)[0] for y in z[:, 1:].T]
    return series


def optics(s5, s6):
    # Fit Gaussian 1/e radius to dark derivative points and separately to red fit.
    def gaussian(x, b, g, c, w):
        return b - g * np.exp(-(((x - c) / w) ** 2))

    frame = s5[12:186, 705:780]
    widths = []
    for select in (frame.max(axis=2) < 100, frame[:, :, 0] - frame[:, :, 2] > 35):
        y, x = np.where(select)
        p, _ = curve_fit(gaussian, x + 705, y + 12, p0=[164, 145, 741, 7])
        widths.append(round(float(p[-1]), 5))
    limits = []
    for col in (608, 667, 725):
        y = np.flatnonzero((s6[10:201, col - 3 : col + 4].mean(2) < 150).any(1)) + 10
        limits.append([int(y.min()), int(y.max())])
    return widths, limits


def extract(main, si):
    (f,) = images(main, MAIN, 3, 3)
    _, s4, s5, s6, s7 = images(si, SI, 6, 10)
    if [i.shape[:2] for i in [f, s4, s5, s6, s7]] != [
        (1274, 1356),
        (707, 1048),
        (221, 839),
        (250, 760),
        (396, 836),
    ]:
        raise ValueError("Unexpected raster dimensions")
    widths, limits = optics(s5, s6)
    return {
        "fig2a_center_width_px": g_modes(f),
        "fig2b_xy_px": hot_plate(f),
        "fig2c_s7_xy_px": conductivity(f, s7),
        "s4_centers_px": power_series(s4),
        "s5d_widths_px": widths,
        "s6c_limits_px": limits,
    }


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("main", type=Path)
    p.add_argument("supplement", type=Path)
    args = p.parse_args()
    print(json.dumps(extract(args.main, args.supplement), indent=2, allow_nan=False))
