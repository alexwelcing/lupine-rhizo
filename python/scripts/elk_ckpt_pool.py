#!/usr/bin/env python3
"""Checkpointed Elk SCF worker pool (runs on the remote compute VM).

Reads a JSON-lines queue of single-point SCF jobs, runs them with a process pool
(one OpenMP thread per worker), and writes one result file per finished job to
CKPT_DIR/<key>.json. Jobs whose result file already exists are skipped, so the pool
can be killed and restarted (or moved to a fresh VM) without losing finished work.

Job schema (one JSON object per line):
  key, element, n_atoms_basis ("one"|"b2"), spin ("nm"|"fm"|"b2_afm"), xc ("PBE"|"r2SCAN"),
  cell_ang (3x3, rows = lattice vectors), rmt_cap_bohr, nk, rgkmax, gmaxvr, swidth_ha, stype
Result schema:
  key, energy_ha, energy_ev, moment_mub, n_scf_iters, converged, elapsed_s, host
"""
from __future__ import annotations

import concurrent.futures
import json
import os
import shutil
import socket
import subprocess
import sys
import time
from pathlib import Path

HARTREE_TO_EV = 27.211386245988
BOHR_PER_ANG = 1.0 / 0.529177210903
ELK_BIN = os.environ.get("ELK_BIN", "/usr/local/bin/elk-libxc6")
SPECIES_SRC = Path(os.environ.get("ELK_SPECIES", "/usr/share/elk-lapw/species"))
WORK_ROOT = Path(os.environ.get("ELK_WORK", "/tmp/elk_pool_work"))


def species_file(element: str, rmt_cap_bohr: float, sp_dir: Path) -> float:
    """Copy the stock species file with rmt = min(stock rmt, cap); returns the rmt used."""
    sp_dir.mkdir(parents=True, exist_ok=True)
    out = []
    replaced = False
    for line in (SPECIES_SRC / f"{element}.in").read_text().splitlines():
        if not replaced and "rminsp" in line and "rmt" in line:
            parts = line.split(":")
            nums = parts[0].split()
            rmt_used = min(float(nums[1]), rmt_cap_bohr)
            nums[1] = f"{rmt_used:.4f}"
            out.append("  " + "  ".join(nums) + (f" : {parts[1].strip()}" if len(parts) > 1 else ""))
            replaced = True
        else:
            out.append(line)
    if not replaced:
        raise RuntimeError(f"rmt line not found for {element}")
    (sp_dir / f"{element}.in").write_text("\n".join(out) + "\n")
    return rmt_used


def run_job(job: dict, ckpt_dir: str) -> dict:
    key = job["key"]
    out_path = Path(ckpt_dir) / f"{key}.json"
    if out_path.exists():
        return {"key": key, "skipped": True}
    t0 = time.time()
    wd = WORK_ROOT / key
    if wd.exists():
        shutil.rmtree(wd)
    sp_dir = wd / "sp"
    rmt_used = species_file(job["element"], float(job["rmt_cap_bohr"]), sp_dir)

    xc_line = {"PBE": "100 101 130", "r2SCAN": "100 497 498"}[job["xc"]]
    cb = [[x * BOHR_PER_ANG for x in row] for row in job["cell_ang"]]
    el = job["element"]
    spin = job["spin"]
    if spin == "nm":
        spin_block = "spinpol\n  .false.\n"
        atoms = f"atoms\n  1\n  '{el}.in'\n  1\n  0.0 0.0 0.0   0.0 0.0 0.0\n"
    elif spin == "fm":
        bfz = 0.05 if el == "Fe" else 0.025
        spin_block = "spinpol\n  .true.\n\nreducebf\n  0.75\n"
        atoms = f"atoms\n  1\n  '{el}.in'\n  1\n  0.0 0.0 0.0   0.0 0.0 {bfz:.4f}\n"
    elif spin == "b2_afm":
        spin_block = "spinpol\n  .true.\n\nreducebf\n  0.75\n"
        atoms = (f"atoms\n  1\n  '{el}.in'\n  2\n"
                 f"  0.0 0.0 0.0   0.0 0.0  0.0450\n  0.5 0.5 0.5   0.0 0.0 -0.0450\n")
    else:
        raise ValueError(spin)

    nk = int(job["nk"])
    elk_in = f"""tasks
  0

sppath
  '{sp_dir.as_posix()}/'

autormt
  .false.

xctype
  {xc_line}

{spin_block}
avec
  {cb[0][0]:.12f}  {cb[0][1]:.12f}  {cb[0][2]:.12f}
  {cb[1][0]:.12f}  {cb[1][1]:.12f}  {cb[1][2]:.12f}
  {cb[2][0]:.12f}  {cb[2][1]:.12f}  {cb[2][2]:.12f}

{atoms}
ngridk
  {nk}  {nk}  {nk}

vkloff
  0.5  0.5  0.5

rgkmax
  {float(job['rgkmax']):.2f}

gmaxvr
  {float(job['gmaxvr']):.2f}

stype
  {int(job.get('stype', 1))}

swidth
  {float(job['swidth_ha']):.5f}

mixtype
  3

epspot
  1.0e-7

epsengy
  1.0e-8

maxscl
  150
"""
    (wd / "elk.in").write_text(elk_in)
    env = dict(os.environ, OMP_NUM_THREADS="1", OPENBLAS_NUM_THREADS="1", MKL_NUM_THREADS="1")
    with open(wd / "elk.log", "w") as fh:
        rc = subprocess.run([ELK_BIN], cwd=wd, env=env, stdout=fh, stderr=subprocess.STDOUT).returncode
    tot = [ln.strip() for ln in (wd / "TOTENERGY.OUT").read_text().splitlines() if ln.strip()] \
        if (wd / "TOTENERGY.OUT").exists() else []
    info = (wd / "INFO.OUT").read_text(errors="ignore") if (wd / "INFO.OUT").exists() else ""
    converged = ("Self-consistent loop stopped" in info) and ("Reached self-consistent loops maximum" not in info)
    moment = 0.0
    if spin != "nm" and (wd / "MOMENTM.OUT").exists():
        ml = [ln.strip() for ln in (wd / "MOMENTM.OUT").read_text().splitlines() if ln.strip()]
        if ml:
            try:
                moment = float(ml[-1].split()[-1])
            except ValueError:
                pass
    res = {
        "key": key,
        "returncode": rc,
        "energy_ha": float(tot[-1]) if tot else None,
        "energy_ev": float(tot[-1]) * HARTREE_TO_EV if tot else None,
        "moment_mub": moment,
        "rmt_bohr": rmt_used,
        "n_scf_iters": len(tot),
        "converged": bool(converged and rc == 0 and tot),
        "elapsed_s": round(time.time() - t0, 1),
        "host": socket.gethostname(),
        "job": job,
    }
    tmp = out_path.with_suffix(".json.tmp")
    tmp.write_text(json.dumps(res) + "\n")
    tmp.replace(out_path)
    shutil.rmtree(wd, ignore_errors=True)
    return res


def main() -> int:
    queue_path = Path(sys.argv[1])
    ckpt_dir = Path(sys.argv[2])
    workers = int(sys.argv[3]) if len(sys.argv) > 3 else max(1, (os.cpu_count() or 4) - 2)
    ckpt_dir.mkdir(parents=True, exist_ok=True)
    jobs = [json.loads(ln) for ln in queue_path.read_text().splitlines() if ln.strip()]
    todo = [j for j in jobs if not (ckpt_dir / f"{j['key']}.json").exists()]
    # Most expensive first (dense meshes, r2SCAN, magnetic) to keep the tail short.
    cost = lambda j: (j["nk"] ** 3) * (2.5 if j["xc"] == "r2SCAN" else 1.0) * (2.0 if j["spin"] != "nm" else 1.0)
    todo.sort(key=cost, reverse=True)
    print(f"[pool] {len(jobs)} jobs, {len(todo)} to run, {workers} workers", flush=True)
    done = 0
    with concurrent.futures.ProcessPoolExecutor(max_workers=workers) as ex:
        futs = {ex.submit(run_job, j, str(ckpt_dir)): j["key"] for j in todo}
        for f in concurrent.futures.as_completed(futs):
            done += 1
            try:
                r = f.result()
                print(f"[pool] {done}/{len(todo)} {r['key']} E={r.get('energy_ev')} conv={r.get('converged')} "
                      f"{r.get('elapsed_s')}s", flush=True)
            except Exception as exc:  # keep the pool alive; failed jobs are retried on the next launch
                print(f"[pool] {done}/{len(todo)} {futs[f]} FAILED: {exc}", flush=True)
    print("[pool] queue drained", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
