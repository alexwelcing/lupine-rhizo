"""Run one task of the elastic-matrix DFT request, and keep its finished pieces as it goes.

    python3 run_request.py --list               what there is to run
    python3 run_request.py --dry-run            how many calculations each task still needs
    python3 run_request.py --check              recompute a stored silicon point with this build of pw.x
    python3 run_request.py --task 3 --results /results

Without --task the index comes from CLOUD_RUN_TASK_INDEX or BATCH_TASK_INDEX.
"""
from __future__ import annotations

import argparse
import contextlib
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

import numpy as np
from ase import Atoms

from response import campaign_dft
from response.espresso import Cores, EspressoSurface
from response.surface import Point

HERE = Path(__file__).resolve().parent
TASKS = json.loads((HERE / "plan.json").read_text())
START = HERE / "start"


def copy_new(source: Path, target: Path):
    """Records are written once, so a file already there is left alone. Each copy appears whole or not at all."""
    for path in [*source.glob("*.json"), *source.glob("points/*.json")]:
        to = target / path.relative_to(source)
        if to.is_file():
            continue
        try:
            json.loads(path.read_text())
        except ValueError:  # still being written
            continue
        to.parent.mkdir(parents=True, exist_ok=True)
        part = to.with_suffix(".part")
        shutil.copyfile(path, part)
        part.replace(to)


def jobs_of(task: int, procs: int) -> list[dict]:
    jobs = json.loads(json.dumps(TASKS[task]["jobs"]))
    for job in jobs:
        for setting in job["settings"]:
            setting["procs"] = procs
    return jobs


def run(task: int, a) -> int:
    results = a.results / f"task-{task:02d}"
    results.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="dft-"))
    out = work / "out"
    shutil.copytree(START, out)
    given = {p.relative_to(out) for p in out.rglob("*.json")}
    copy_new(results, out)  # a stopped task goes on from here
    plan = work / "plan.json"
    plan.write_text(json.dumps(jobs_of(task, a.procs)))
    new = work / "new"

    def keep():
        for path in out.rglob("*.json"):
            name = path.relative_to(out)
            if name not in given and "work" not in name.parts and not (new / name).exists():
                (new / name).parent.mkdir(parents=True, exist_ok=True)
                (new / name).symlink_to(path)
        copy_new(new, results)

    done = threading.Event()

    def keeper():
        while not done.wait(60):
            try:
                keep()
            except OSError as ex:  # the next minute tries again, and the last copy below must succeed
                print("could not copy yet:", ex, flush=True)

    print(f"task {task}: {TASKS[task]['task']}", flush=True)
    thread = threading.Thread(target=keeper, daemon=True)
    thread.start()
    code = subprocess.run([sys.executable, "-u", "-m", "response.campaign_dft", "--home", str(a.home), "--out", str(out),
                           "--cores", str(a.cores), "--at-once", "1", str(plan)], cwd=HERE).returncode
    done.set()
    thread.join()
    keep()
    print(f"task {task}: {'finished' if code == 0 else 'FAILED'}", flush=True)
    return code


def check(a) -> int:
    """The same crystal, settings and potential as a stored point must give the same energy, force and stress."""
    row = min((r for r in map(lambda p: json.loads(p.read_text()), START.glob("points/*.json")) if set(r["symbols"]) == {"Si"}),
              key=lambda r: r["wall"])
    atoms = Atoms(row["symbols"], cell=row["cell"], scaled_positions=row["scaled"], pbc=True, magmoms=row["start_moments"])
    c = row["cfg"]
    with tempfile.TemporaryDirectory() as store:
        surface = EspressoSurface(a.home, store, Cores(a.cores), xc=c["xc"], pseudo=c["pseudo"], ecut=c["ecut"], grid=c["grid"],
                                  degauss=c["degauss"], smearing=c["smearing"], conv=c["conv"], fft=c["fft"], procs=a.procs)
        p = surface.one(atoms)
    gaps = dict(energy_ev=abs(p.energy - row["energy"]), force_ev_per_a=float(np.abs(p.forces - np.array(row["forces"])).max()),
                stress_gpa=float(np.abs(p.stress - np.array(row["stress"])).max()))
    limits = dict(energy_ev=1e-5, force_ev_per_a=1e-4, stress_gpa=0.01)
    good = all(gaps[k] <= limits[k] for k in limits)
    print(json.dumps(dict(check="passed" if good else "FAILED", difference=gaps, limit=limits)))
    return 0 if good else 1


def dry_run():
    """Count what is missing: every calculation not stored yet is answered with a crystal at rest."""
    for i, task in enumerate(TASKS):
        missing = []

        class Counter(EspressoSurface):
            def one(self, atoms):
                real, subprocess.run = subprocess.run, _refuse
                try:
                    return super().one(atoms)
                except _Missing:
                    missing.append(len(atoms))
                    return Point(0.0, np.zeros((len(atoms), 3)), np.zeros((3, 3)), {})
                finally:
                    subprocess.run = real

            def evaluate_many(self, structures):
                return [self.one(s) for s in structures]

        campaign_dft.EspressoSurface = Counter
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "out"
            shutil.copytree(START, out)
            for job in jobs_of(i, 1):
                with contextlib.redirect_stdout(io.StringIO()):
                    campaign_dft.run(job, ARGS.home, out, Cores(1))
        print(f"{i:3d}  {len(missing):3d} calculations  {task['task']}")


class _Missing(Exception):
    pass


def _refuse(*_, **__):
    raise _Missing


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--list", action="store_true")
    p.add_argument("--dry-run", action="store_true")
    p.add_argument("--check", action="store_true")
    p.add_argument("--task", type=int, default=os.environ.get("CLOUD_RUN_TASK_INDEX", os.environ.get("BATCH_TASK_INDEX")))
    p.add_argument("--results", type=Path, default=Path("/results"))
    p.add_argument("--home", type=Path, default=Path(os.environ.get("QE_HOME", "/qe")), help="folder with pw.x and sg15/")
    p.add_argument("--cores", type=int, default=len(os.sched_getaffinity(0)))
    p.add_argument("--procs", type=int, default=4, help="processes for each calculation")
    ARGS = p.parse_args()
    ARGS.procs = min(ARGS.procs, ARGS.cores)
    if ARGS.list:
        for i, t in enumerate(TASKS):
            print(f"{i:3d}  {t['task']}")
    elif ARGS.dry_run:
        dry_run()
    elif ARGS.check:
        sys.exit(check(ARGS))
    elif ARGS.task is None:
        p.error("give --task, or run as an indexed cloud job")
    else:
        sys.exit(run(int(ARGS.task), ARGS))
