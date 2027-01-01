"""Create a frozen workload and exact masses. This module never starts dynamics."""

import csv
import hashlib
import json
from dataclasses import asdict, dataclass
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
INPUTS = HERE.parent / "hbn-transport"
PARENTS = (507, 2034, 5100, 37230)
STAGES = ("pilot", "core", "checks")
CORE = ("aligned", "random", "d4", "d8", "d16", "tile", "swaps", "interior")
TESTS = ("wide", "low", "fine", "longer", "bath")
A = 2.504
BATH = 4
INITIAL = 2
SETTLE = 12
DISCARD = INITIAL + SETTLE
SOURCE = "2cdee01f03f4832d8f014588b6f0a234925b36e3840acc9f3290e43e113cdb67"
PREVIOUS = "e828256636ee35d3822637db7855929a545c383c107a152302819e6919d8d836"


def sha(data):
    return hashlib.sha256(data).hexdigest()


@dataclass(frozen=True)
class Case:
    stage: str
    panel: str
    nx: int
    ny: int
    block: int
    parent: int
    seed: int
    arm: str

    @property
    def key(self):
        return f"{self.stage}-{self.panel}-{self.block:02d}-{self.arm}"

    @property
    def atoms(self):
        return 2 * self.nx * self.ny

    @property
    def args(self):
        dt = 0.25 if self.panel == "fine" else 0.5
        gap = 25.0 if self.panel == "low" else 50.0
        tau = 120 if self.panel == "bath" else 60
        return [
            self.nx,
            self.ny,
            A,
            BATH,
            dt,
            tau,
            300 + gap / 2,
            300 - gap / 2,
            self.seed,
            round(12000 / dt),
            DISCARD + (48 if self.panel == "longer" else 24),
            0,
        ]

    @property
    def work(self):
        return self.atoms * self.args[9] * (self.args[10] + INITIAL)

    def stream(self, index):
        return np.random.default_rng([self.seed, index])

    def masses(self):
        nx, ny = self.nx, self.ny
        if nx % 8 or ny % 8:
            raise ValueError("invalid rectangular period")
        j, i = np.indices((ny, nx))
        u, v = self.stream(0).integers(4, size=2)
        bits = 4 * ((i + u) % 4) + (j + v) % 4
        b = ((self.parent >> bits) & 1).astype(bool)
        if self.arm == "random":
            b = self.stream(1).permutation(nx * ny).reshape(ny, nx) < nx * ny // 2
        elif self.arm == "tile":
            b = (self.stream(2).permutation(16) < 8)[bits]
        elif self.arm == "swaps":
            rng = self.stream(3)
            ids = np.concatenate(
                [
                    rng.choice(np.flatnonzero(b == s), nx * ny // 32, replace=False)
                    for s in (False, True)
                ]
            )
            b.flat[ids] = ~b.flat[ids]
        elif self.arm == "interior":
            col = ((2 * i - j + BATH) % (2 * nx)) // 2
            free = (col % (nx // 2)) >= BATH
            b[free] = self.stream(4).permutation(b[free])
        elif self.arm in ("d4", "d8", "d16"):
            d = int(self.arm[1:])
            x, y = self.domain_ids(d)
            offsets = self.stream(100 + d).integers(4, size=(2, ny // d, nx // d))
            du, dv = offsets[:, y, x]
            index = 4 * ((i + u + du) % 4) + (j + v + dv) % 4
            b = ((self.parent >> index) & 1).astype(bool)
        elif self.arm != "aligned":
            raise ValueError(self.arm)
        if 2 * b.sum() != nx * ny:
            raise ValueError("composition")
        return np.r_[np.where(b.ravel(), 11.009305, 10.012937), np.full(nx * ny, 14.0067)].astype(
            "<f8"
        )

    def domain_ids(self, d):
        if d % 4 or self.nx % d or self.ny % (2 * d):
            raise ValueError("incompatible oblique domain and vertical wrap")
        j, i = np.indices((self.ny, self.nx))
        x, y = self.stream(5).integers([self.nx, self.ny])
        # Wrapping j down by ny also subtracts ny/2 from i.
        return ((i - x - ((j - y) // self.ny) * (self.ny // 2)) % self.nx) // d, (
            (j - y) % self.ny
        ) // d

    def row(self):
        return {
            "key": self.key,
            **asdict(self),
            "atoms": self.atoms,
            "length_nm": round(self.nx * A / 20, 6),
            "width_nm": round(self.ny * A * np.sqrt(3) / 20, 6),
            "step_fs": self.args[4],
            "initial_step_fs": self.args[4] / 2,
            "initial_ps": INITIAL * 12,
            "settling_ps": SETTLE * 12,
            "damping_fs": self.args[5],
            "hot_K": self.args[6],
            "cold_K": self.args[7],
            "steps": self.work // self.atoms,
            "production_ps": (self.args[10] - DISCARD) * 12,
            "atom_steps": self.work,
            "mass_sha256": sha(self.masses().tobytes()),
        }


def cases(stage):
    if stage == "pilot":
        for r, (nx, ny) in enumerate([(512, 64), (512, 32), (256, 32), (128, 32)]):
            for arm in ("aligned", "random"):
                yield Case(stage, f"p{nx}x{ny}", nx, ny, r, PARENTS[r], 6100000 + r, arm)
    elif stage == "core":
        for nx, count in [(512, 32), (256, 16), (128, 16)]:
            for r in range(count):
                for arm in CORE:
                    yield Case(
                        stage, f"n{nx}", nx, 32, r, PARENTS[r % 4], 6200000 + 100 * nx + r, arm
                    )
    elif stage == "checks":
        for panel in TESTS:
            for r in range(8):
                for arm in ("aligned", "random", "d4", "d16"):
                    yield Case(
                        stage,
                        panel,
                        512,
                        64 if panel == "wide" else 32,
                        r,
                        PARENTS[r % 4],
                        6251200 + r,
                        arm,
                    )
    else:
        raise ValueError(stage)


def summary(stage, workers=4, rate=3.0):
    if workers < 1 or not np.isfinite(rate) or rate <= 0:
        raise ValueError("workers and rate must be positive")
    jobs = list(cases(stage))
    total = sum(c.work for c in jobs)
    times = [0.0] * workers
    for job in sorted(jobs, key=lambda c: -c.work):
        idx = times.index(min(times))
        times[idx] += job.work / (rate * 1e6 * 3600)
    return {
        "stage": stage,
        "jobs": len(jobs),
        "atom_steps": total,
        "max_atoms": max(c.atoms for c in jobs),
        "aggregate_ns": sum(c.args[10] for c in jobs) * 12 / 1000,
        "production_ns": sum(c.args[10] - DISCARD for c in jobs) * 12 / 1000,
        "workers": workers,
        "assumed_M_atom_steps_per_worker_s": rate,
        "worker_hours": round(sum(times), 3),
        "scheduled_hours": round(max(times), 3),
    }


def write_manifest(path):
    with path.open("x", newline="") as f:
        for k, c in enumerate(c for stage in STAGES for c in cases(stage)):
            row = c.row()
            if k == 0:
                writer = csv.DictWriter(f, fieldnames=list(row), lineterminator="\n")
                writer.writeheader()
            writer.writerow(row)


def check_manifest():
    with (HERE / "jobs.csv").open() as f:
        rows = csv.DictReader(f)
        for row, c in zip(rows, (c for stage in STAGES for c in cases(stage)), strict=True):
            if row != {k: str(v) for k, v in c.row().items()}:
                raise ValueError("job or mass mismatch " + c.key)
    if (
        sha((HERE / "sheet.cpp").read_bytes()) != SOURCE
        or sha((HERE / "guard.h").read_bytes())
        != "1eb70c54947917132eaf54d40f1a5d809212c29e29cffe2563db6ccad34bd175"
        or sha((INPUTS / "runs.csv").read_bytes()) != PREVIOUS
    ):
        raise ValueError("source or baseline digest mismatch")


if __name__ == "__main__":
    import argparse

    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--write", type=Path)
    p.add_argument("--rate", type=float, default=3.0, help="Million atom-steps per worker-second")
    p.add_argument("--workers", type=int, default=4)
    a = p.parse_args()
    if a.write:
        write_manifest(a.write)
    else:
        check_manifest()
    print(json.dumps([summary(stage, a.workers, a.rate) for stage in STAGES], indent=2))
