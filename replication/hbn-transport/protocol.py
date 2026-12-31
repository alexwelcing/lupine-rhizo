"""Frozen rectangular heat-flow experiment. One row per 3 ps time block."""

import argparse
import gzip
import hashlib
import io
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent
CODES = (507, 2034, 5100, 37230)
PANELS = {
    "short": (32, 8, 100, 0.75, 0, 12),
    "long": (64, 8, 100, 0.75, 0, 12),
    "linear32": (32, 8, 100, 0.75, 1, 8),
    "linear64": (64, 8, 100, 0.75, 1, 8),
    "weak": (32, 8, 50, 0.75, 0, 8),
    "wide": (32, 16, 100, 0.75, 0, 8),
    "step": (32, 8, 100, 0.5, 0, 8),
}


def arms(panel, r):
    if panel in ("weak", "wide", "step"):
        return [str(CODES[r % 4]), "random"]
    return [*map(str, CODES), "random"] + ([] if panel.startswith("linear") else ["damaged"])


def settings(panel, r):
    nx, ny, drive, dt, linear, _ = PANELS[panel]
    group = (
        nx
        if panel.startswith("linear") or panel in ("short", "long")
        else {"weak": 101, "wide": 102, "step": 103}[panel]
    )
    seed = 3160000 + 100 * group + r
    return [
        nx,
        ny,
        2.504,
        4,
        dt,
        60,
        300 + drive // 2,
        300 - drive // 2,
        seed,
        round(3000 / dt),
        26,
        linear,
    ]


def mass(panel, r, arm):
    nx, ny, *_ = PANELS[panel]
    seed = settings(panel, r)[8]
    j, i = np.indices((ny, nx))
    rng = np.random.default_rng(seed + 20000000)
    u, w = rng.integers(4, size=2)
    if arm == "matched":
        result = mass(panel, r, str(CODES[r % 4]))
        col = ((2 * i - j + 4) % (2 * nx)) // 2
        free = np.flatnonzero((col % (nx // 2) >= 4).ravel())
        result[free] = rng.permutation(result[free])
        return result
    if arm == "mosaic":
        offsets = np.random.default_rng(seed + 30000000).integers(4, size=(2, ny // 4, nx // 4))
        du, dw = offsets[:, j // 4, i // 4]
        bits = 4 * ((i + u + du) % 4) + (j + w + dw) % 4
        b = (((CODES[r % 4] >> bits) & 1) == 1).ravel()
    elif arm == "tile":
        tile = rng.permutation(np.arange(16)) < 8
        b = tile[(4 * ((i + u) % 4) + (j + w) % 4).ravel()]
    elif arm == "random":
        b = rng.permutation(np.arange(nx * ny)) < nx * ny // 2
    else:
        code = CODES[r % 4] if arm == "damaged" else int(arm)
        b = (((code >> (4 * ((i + u) % 4) + (j + w) % 4)) & 1) == 1).ravel()
        if arm == "damaged":
            ids = np.concatenate(
                [
                    rng.choice(np.flatnonzero(b == s), size=len(b) // 32, replace=False)
                    for s in [True, False]
                ]
            )
            b[ids] = ~b[ids]
    if b.sum() * 2 != nx * ny:
        raise ValueError("composition")
    return np.r_[np.where(b, 11.009305, 10.012937), np.full(nx * ny, 14.0067)]


def task(exe, path, panel, r, arm):
    path.mkdir(exist_ok=True, parents=True)
    name = f"{panel}-{r:02d}-{arm}"
    dest = path / (name + ".txt.gz")
    if dest.exists():
        return
    sig = settings(panel, r)
    vals = mass(panel, r, arm)
    data = subprocess.check_output(
        [str(exe), *map(str, sig)], input=(" ".join(map(str, vals)) + "\n").encode()
    )
    x = np.loadtxt(io.BytesIO(data))
    if x.shape != (26, 7 + sig[0]) or not np.isfinite(x).all():
        raise ValueError(name)
    header = f"# {name} parameters {' '.join(map(str, sig))} masses {hashlib.sha256(vals.astype('<f8').tobytes()).hexdigest()}\n".encode()
    dest.write_bytes(gzip.compress(header + data, mtime=0))
    print(name, flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("exe", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("panels", nargs="*")
    extra = p.add_mutually_exclusive_group()
    extra.add_argument("--challenge", action="store_true")
    extra.add_argument("--mosaic", action="store_true")
    p.add_argument("--workers", type=int, default=1)
    a = p.parse_args()
    jobs = [
        (a.exe.resolve(), a.output, panel, r, arm)
        for panel in (a.panels or PANELS)
        for r in range(PANELS[panel][-1])
        for arm in arms(panel, r)
    ]
    if a.challenge or a.mosaic:
        jobs = [
            (a.exe.resolve(), a.output, panel, r, arm)
            for panel in ("short", "long")
            for r in range(12)
            for arm in (("mosaic",) if a.mosaic else ("matched", "tile"))
        ]
    with ThreadPoolExecutor(a.workers) as pool:
        list(pool.map(lambda row: task(*row), jobs))
