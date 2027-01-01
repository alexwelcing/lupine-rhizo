"""Single-host CPU launcher. Default to planning. Never create cloud resources."""

import argparse
import csv
import json
import math
import platform
import shutil
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor, as_completed
from datetime import datetime, timezone
from pathlib import Path
from threading import Event

import numpy as np
import scipy
from analysis import observe, read_stage
from plan import HERE, STAGES, cases, check_manifest, sha, summary


def save(path, data):
    with path.open("x") as f:
        json.dump(data, f, indent=2, allow_nan=False)
        f.write("\n")


def identity(exe):
    return {
        "binary_sha256": sha(exe.read_bytes()),
        "revision": "order03",
        "inputs": {
            s: sha((HERE / s).read_bytes())
            for s in ["jobs.csv", "analysis.py", "plan.py", "launch.py", "sheet.cpp", "guard.h"]
        },
        "python": platform.python_version(),
        "numpy": np.__version__,
        "scipy": scipy.__version__,
    }


def execute(job, exe, folder, tag, deadline, stop):
    if stop.is_set():
        return
    path = folder / job.key
    trace = path.with_suffix(".txt")
    values = job.masses()
    data = " ".join(map(str, values)).encode() + b"\n"
    start = time.monotonic()
    if start >= deadline:
        raise TimeoutError("time allocation exhausted")
    try:
        with trace.open("xb") as f, path.with_suffix(".log").open("xb") as log:
            subprocess.run(
                [str(exe), *map(str, job.args)],
                input=data,
                stdout=f,
                stderr=log,
                check=True,
                timeout=deadline - start,
            )
        seconds = time.monotonic() - start
        observe(job, trace, path.with_suffix(".log"))
        save(
            path.with_suffix(".json"),
            {
                "identity": tag,
                "case": job.row(),
                "args": job.args,
                "seconds": seconds,
                "trace_sha256": sha(trace.read_bytes()),
                "guard_sha256": sha(path.with_suffix(".log").read_bytes()),
            },
        )
        print("complete", job.key, round(seconds, 2), flush=True)
    except BaseException:
        stop.set()
        raise


def run(args):
    if not 1 <= args.workers <= 32:
        raise ValueError("use 1 to 32 workers")
    check_manifest()
    stage = args.stage
    if args.approve is None and not args.audit:
        print(json.dumps(summary(stage, args.workers, args.rate), indent=2))
        return
    if args.engine is None or args.root is None:
        raise ValueError("supply --engine and --root")
    root = args.root.resolve()
    folder = root / stage
    exe = args.engine.resolve(strict=True)
    tag = identity(exe)
    if args.audit:
        _, report = read_stage(stage, folder, tag)
        print(json.dumps(report, indent=2, allow_nan=False))
        if not report["engineering_ok"]:
            raise SystemExit(2)
        return
    if (
        stage != args.approve
        or args.hours is None
        or not math.isfinite(args.hours)
        or args.hours <= 0
    ):
        raise ValueError("approval must match this stage with a positive --hours wall budget")
    if stage == "pilot" and (args.workers > 4 or args.hours > 18):
        raise ValueError("pilot exceeds four workers or 18 hours")
    if root.is_relative_to(HERE) or root.is_relative_to(HERE.parent / "hbn-transport"):
        raise ValueError("use a separate output directory")
    prior_stages = STAGES[: STAGES.index(stage)]
    if prior_stages and args.reviewed != prior_stages[-1]:
        raise ValueError("review the preceding stage and explicitly acknowledge it with --reviewed")
    for prior in prior_stages:
        if not (root / prior / "report.json").is_file():
            raise ValueError(prior + " lacks a completed report")
        _, result = read_stage(prior, root / prior, tag)
        if result != json.loads((root / prior / "report.json").read_text()):
            raise ValueError(prior + " report differs from the raw records")
        if not result["engineering_ok"]:
            raise ValueError(prior + " is on hold")
    root.mkdir(exist_ok=True, parents=True)
    if shutil.disk_usage(root).free < (256 if stage == "pilot" else 1024) * 2**20:
        raise ValueError("insufficient free disk")
    folder.mkdir()
    allocation = {
        "stage": stage,
        "reviewed": args.reviewed,
        "workers": args.workers,
        "hours": args.hours,
        "identity": tag,
        "start_utc": datetime.now(timezone.utc).isoformat(),
    }
    save(folder / "allocation.json", allocation)
    deadline = time.monotonic() + args.hours * 3600
    stop = Event()
    try:
        with ThreadPoolExecutor(args.workers) as pool:
            jobs = sorted(cases(stage), key=lambda j: -j.work)
            futures = [pool.submit(execute, job, exe, folder, tag, deadline, stop) for job in jobs]
            try:
                for future in as_completed(futures):
                    future.result()
            except BaseException:
                stop.set()
                for item in futures:
                    item.cancel()
                raise
        rows, report = read_stage(stage, folder, tag)
        with (folder / "runs.csv").open("x", newline="") as f:
            w = csv.DictWriter(
                f,
                fieldnames=[k for k in rows[0] if k != "settling"],
                extrasaction="ignore",
                lineterminator="\n",
            )
            w.writeheader()
            w.writerows(rows)
        save(folder / "report.json", report)
        print(json.dumps(report, indent=2))
    except BaseException as e:
        save(
            folder / "incomplete.json",
            {
                "reason": type(e).__name__,
                "instruction": "Retain records and review before a new allocation.",
            },
        )
        raise
    if not report["engineering_ok"]:
        raise SystemExit(2)


def parser():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("stage", choices=STAGES)
    action = p.add_mutually_exclusive_group()
    action.add_argument("--approve", choices=STAGES)
    action.add_argument("--audit", action="store_true")
    p.add_argument("--rate", type=float, default=3.0, help="Assumed M atom-steps/s, dry plan only")
    p.add_argument("--hours", type=float)
    p.add_argument("--workers", type=int, default=4)
    p.add_argument("--reviewed", choices=STAGES[:-1], help="preceding stage manually reviewed")
    p.add_argument("--engine", type=Path)
    p.add_argument("--root", type=Path)
    return p


if __name__ == "__main__":
    run(parser().parse_args(sys.argv[1:]))
