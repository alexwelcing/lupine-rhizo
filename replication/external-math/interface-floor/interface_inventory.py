"""How much of a two-phase cubic cell must lie near an interface, whatever the shape?

The neighbourhood of a region grows at least as fast as its least possible area allows:
dV/ds >= I(V) / L. Integrating that from both phases bounds from below the share of the cell within
`delta` of the other phase.

    python interface_inventory.py                      the floor, for delta = 5 A
    python interface_inventory.py DIR [VOXELS]         measured share in the last frame of DIR/traj_*.txt

Distances between voxel centres miss about half a voxel, so the measured share rises towards its true
value as VOXELS grows (64, 96, 128).
"""
import glob
import itertools
import math
import sys

import numpy as np


def least_area(v):
    v = min(v, 1 - v)
    return 0.0 if v <= 0 else min((36 * math.pi) ** (1 / 3) * v ** (2 / 3), 2 * math.sqrt(math.pi * v), 2.0)


def grow(v, delta, side, n=4000):
    h = delta / n / side
    for _ in range(n):
        v = min(1.0, v + h * least_area(min(1.0, v + 0.5 * h * least_area(v))))
    return v


def floor_share(v, delta, side):
    return (grow(v, delta, side) - v) + (grow(1 - v, delta, side) - (1 - v))


def density(x, side, n, width=1.0):
    counts, _ = np.histogramdd(x % side, bins=(n,) * 3, range=[(0, side)] * 3)
    k = 2 * np.pi * np.fft.fftfreq(n, side / n)
    k2 = sum(np.meshgrid(k * k, k * k, k * k, indexing="ij"))
    return np.fft.ifftn(np.fft.fftn(counts) * np.exp(-0.5 * k2 * width**2)).real * (n / side) ** 3


def near(region, delta, h):
    reach, out = int(delta / h) + 1, region.copy()
    for d in itertools.product(range(-reach, reach + 1), repeat=3):
        if 0 < h * math.sqrt(sum(q * q for q in d)) <= delta:
            out |= np.roll(region, d, (0, 1, 2))
    return out


def table():
    sides = (30, 50, 100, 200, 400)
    print("least share of the cell within 5 A of the other phase, by side of the cubic cell")
    print("phase fraction" + "".join(f"{s:>7} A" for s in sides))
    for v in (0.05, 0.10, 0.25, 0.50):
        print(f"{v:>14.2f}" + "".join(f"{100 * floor_share(v, 5.0, s):>8.1f}%" for s in sides))


def measured(directory, n, delta=1.5):
    print(f"within {delta} sigma of the other phase, {n}^3 voxels\n{'run':<9}{'V':>7}{'measured':>10}{'floor':>8}{'ratio':>7}")
    for path in sorted(glob.glob(f"{directory}/traj_*.txt")):
        lines = open(path).read().split("FRAME ")[-1].split("\n")
        if len(lines[0].split()) != 4:
            continue
        _, atoms, side, _ = (float(q) for q in lines[0].split())
        x = np.array([q.split() for q in lines[1 : int(atoms) + 1]], float)
        if len(x) != atoms:
            continue
        liquid = density(x, side, n) > 0.40
        v = liquid.mean()
        share = (near(liquid, delta, side / n) & ~liquid).mean() + (near(~liquid, delta, side / n) & liquid).mean()
        low = floor_share(v, delta, side)
        print(f"{path.split('traj_')[1][:-4]:<9}{v:>7.3f}{100 * share:>9.1f}%{100 * low:>7.1f}%{share / low:>7.3f}")


if __name__ == "__main__":
    if len(sys.argv) > 1:
        measured(sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else 64)
    else:
        table()
