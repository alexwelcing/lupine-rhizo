"""Recover numerical coordinates from the publisher's open-access PDF. No images exported."""

import argparse
import hashlib
from pathlib import Path

import numpy as np
import pymupdf

DIGEST = "7d442f77dacfc588863aec4b083f3a4ac07a0ab05fe14b1762cda63cf50353f7"


def digitize(source, folder):
    if hashlib.sha256(source.read_bytes()).hexdigest() != DIGEST:
        raise ValueError("Expected exact CC BY article PDF identified in README")
    folder.mkdir(parents=True, exist_ok=True)
    with pymupdf.open(source) as doc:
        image = pymupdf.Pixmap(doc, 147)
        pixels = np.frombuffer(image.samples, np.uint8).reshape(440, 595, 3).astype(float)
        red, green, blue = pixels.transpose(2, 0, 1)
        colors = (
            blue - np.maximum(green, red),
            green - np.maximum(red, blue),
            red - np.maximum(green, blue),
            np.minimum(blue, green) - red,
        )
        rows = []
        for abundance, contrast in zip((1, 48, 78, 99), colors, strict=True):
            # Omit the legend and overlapping low-intensity tails. Save column medians.
            y, x = np.where(
                (contrast > 120)
                & (np.arange(440)[:, None] >= 116)
                & (np.arange(440)[:, None] < 405)
            )
            for col in np.unique(x):
                rows.append([abundance, col, np.median(y[x == col])])
        paths = doc[3].get_drawings()
        x_ticks = [
            (paths[i]["rect"].x0, t)
            for i, t in zip(
                range(1, 21),
                [
                    *(10 * np.arange(2, 10)),
                    *(100 * np.arange(2, 10)),
                    2000,
                    3000,
                    100,
                    1000,
                ],
                strict=True,
            )
        ]
        y_ticks = [
            (paths[i]["rect"].y0, v)
            for i, v in zip([70, 69, 68, 67], [1, 0.1, 0.01, 0.001], strict=True)
        ]
        # Black measured trace. Omit the first starting point, left of the frame.
        trace = [tuple(item[-1]) for item in paths[100]["items"]]
    for file, head, table, fmt in [
        ("raman", "boron11_percent,x_pixel,y_pixel", rows, ["%d", "%d", "%.1f"]),
        ("time_ticks", "x_pt,ns", x_ticks, "%.6f"),
        ("signal_ticks", "y_pt,normalized", y_ticks, "%.6f"),
        ("ttr", "x_pt,y_pt", trace, "%.6f"),
    ]:
        target = folder / (file + ".csv")
        if target.exists():
            raise FileExistsError(target)
        np.savetxt(target, table, fmt=fmt, delimiter=",", header=head, comments="")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("article", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    digitize(args.article, args.output)
