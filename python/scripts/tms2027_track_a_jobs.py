#!/usr/bin/env python3
"""TMS 2027 v2 Track A — job generation and analysis for checkpointed all-electron elastic runs.

Compute (Elk SCF single points) runs remotely via elk_ckpt_pool.py; everything here runs locally:
  gen-conv  <queue.jsonl>            k-mesh convergence queue (Al, Cu; 4 deformation modes)
  analyze-conv <ckpt_dir>            fit C11, C12, C44 per (element, nk) and cross-check trig vs mono
  gen-anchor <queue.jsonl> --nk N    production queue phase 1 (EOS) / phase 2 (strains at fitted a0)
  analyze-anchor <ckpt_dir>          production fits -> results-elastic-AE-{pbe,r2scan}-v1.json

Deformations (all volume-conserving except iso, so residual pressure does not leak into the shear curvatures):
  iso   F = (1+e) I                                  E''(0)/V0 = 9 K
  ortho F = diag(exp e, exp -e, 1)                   E''(0)/V0 = 2 (C11 - C12)
  trig  F = exp(-e/2)(I - nn^T) + exp(e) nn^T, n=[111]  E''(0)/V0 = 3 C44
  mono  F = (1-e^2)^(-1/3) [[1,e,0],[e,1,0],[0,0,1]]   E''(0)/V0 = 4 C44
"""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path

import numpy as np

GPA_PER_EV_A3 = 160.21766208
NNT = np.ones((3, 3)) / 3.0
DIV = {"iso": 9.0, "ortho": 2.0, "trig": 3.0, "mono": 4.0}


def prim(structure: str, a: float) -> np.ndarray:
    h = 0.5 * a
    if structure == "fcc":
        return np.array([[0.0, h, h], [h, 0.0, h], [h, h, 0.0]])
    if structure == "bcc":
        return np.array([[-h, h, h], [h, -h, h], [h, h, -h]])
    if structure == "b2":  # simple-cubic 2-atom cell for B2-AFM Cr
        return np.eye(3) * a
    raise ValueError(structure)


def deform(mode: str, e: float) -> np.ndarray:
    if mode == "iso":
        return np.eye(3) * (1.0 + e)
    if mode == "ortho":
        return np.diag([math.exp(e), math.exp(-e), 1.0])
    if mode == "trig":
        return math.exp(-0.5 * e) * (np.eye(3) - NNT) + math.exp(e) * NNT
    if mode == "mono":
        f = np.eye(3)
        f[0, 1] = f[1, 0] = e
        return f * (1.0 - e * e) ** (-1.0 / 3.0)
    raise ValueError(mode)


def rmt_cap(structure: str, a: float) -> float:
    """Muffin-tin cap safe for a lattice 4% smaller than `a` (fixed for a given element)."""
    bohr = 1.0 / 0.529177210903
    dnn = a * 0.96 * (1.0 / math.sqrt(2.0) if structure == "fcc" else math.sqrt(3.0) / 2.0)
    return round(0.90 * 0.5 * dnn * bohr, 4)


def key_of(el, xc, structure, spin, nk, a, mode, e):
    return f"{el}_{xc}_{structure}_{spin}_k{nk}_a{a:.5f}_{mode}_{e:+.5f}"


def job(el, xc, structure, spin, nk, a, mode, e, rmt, swidth=0.008, rgkmax=8.0):
    cell = prim(structure, a) @ deform(mode, e).T if mode != "zero" else prim(structure, a)
    return {
        "key": key_of(el, xc, structure, spin, nk, a, mode, e),
        "element": el, "xc": xc, "structure": structure, "spin": spin, "nk": nk,
        "a_ang": a, "mode": mode, "eps": e,
        "cell_ang": cell.tolist(), "rmt_cap_bohr": rmt,
        "rgkmax": rgkmax, "gmaxvr": 16.0 if xc == "r2SCAN" else 15.0,
        "swidth_ha": swidth, "stype": 1,
    }


# ---------------------------------------------------------------- convergence study
CONV_SET = [("Al", 4.040, (18, 24, 30)), ("Cu", 3.630, (18, 24))]
CONV_EPS = (0.007, 0.014)
CONV_MODES = ("iso", "ortho", "trig", "mono")


def gen_conv(path: Path) -> None:
    jobs = []
    for el, a, nks in CONV_SET:
        rmt = rmt_cap("fcc", a)
        for nk in nks:
            jobs.append(job(el, "PBE", "fcc", "nm", nk, a, "zero", 0.0, rmt))
            for mode in CONV_MODES:
                for e in CONV_EPS:
                    for s in (+1, -1):
                        jobs.append(job(el, "PBE", "fcc", "nm", nk, a, mode, s * e, rmt))
    path.write_text("".join(json.dumps(j) + "\n" for j in jobs))
    print(f"wrote {len(jobs)} jobs -> {path}")


def load_ckpt(ckpt: Path) -> dict:
    out = {}
    for p in ckpt.glob("*.json"):
        r = json.loads(p.read_text())
        if r.get("energy_ev") is not None:
            out[r["key"]] = r
    return out


def curvature(e0, pairs, v0, div):
    """pairs: {eps_mag: (E(+e), E(-e))}. Returns (modulus from 5-pt quadratic fit, per-ring secant moduli)."""
    xs, ys = [0.0], [e0]
    ring = {}
    for m, (ep, em) in sorted(pairs.items()):
        xs += [m, -m]
        ys += [ep, em]
        ring[m] = (ep + em - 2.0 * e0) / (m * m) / v0 / div * GPA_PER_EV_A3
    c = np.polyfit(xs, ys, 4 if len(xs) >= 5 else 2)
    mod = 2.0 * c[-3] / v0 / div * GPA_PER_EV_A3
    return mod, ring


def analyze_conv(ckpt: Path) -> dict:
    res = load_ckpt(ckpt)
    report = {}
    for el, a, nks in CONV_SET:
        v0 = abs(np.linalg.det(prim("fcc", a)))
        for nk in nks:
            k0 = key_of(el, "PBE", "fcc", "nm", nk, a, "zero", 0.0)
            if k0 not in res:
                continue
            e0 = res[k0]["energy_ev"]
            mods, rings, missing = {}, {}, []
            for mode in CONV_MODES:
                pairs = {}
                for e in CONV_EPS:
                    kp = key_of(el, "PBE", "fcc", "nm", nk, a, mode, +e)
                    km = key_of(el, "PBE", "fcc", "nm", nk, a, mode, -e)
                    if kp in res and km in res:
                        pairs[e] = (res[kp]["energy_ev"], res[km]["energy_ev"])
                    else:
                        missing.append(f"{mode}{e}")
                if len(pairs) == len(CONV_EPS):
                    mods[mode], rings[mode] = curvature(e0, pairs, v0, DIV[mode])
            row = {"missing": missing}
            if {"iso", "ortho"} <= mods.keys():
                K, cp2 = mods["iso"], mods["ortho"]
                row.update(C11=K + 2 * cp2 / 3, C12=K - cp2 / 3, K=K)
            for m in ("trig", "mono"):
                if m in mods:
                    row[f"C44_{m}"] = mods[m]
            row["ring_secants"] = {m: {str(k): round(v, 2) for k, v in r.items()} for m, r in rings.items()}
            row["unconverged_scf"] = sum(1 for k, r in res.items()
                                         if k.startswith(f"{el}_PBE_fcc_nm_k{nk}_") and not r.get("converged"))
            report[f"{el}_k{nk}"] = row
            c44 = "  ".join(f"C44[{m}]={row[f'C44_{m}']:6.1f}" for m in ("trig", "mono") if f"C44_{m}" in row)
            base = (f"C11={row['C11']:6.1f} C12={row['C12']:6.1f} K={row['K']:6.1f}" if "C11" in row else "C11/C12 pending")
            print(f"{el} nk={nk:2d}: {base}  {c44}  missing={len(missing)} unconv={row['unconverged_scf']}")
    return report


def main() -> int:
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("gen-conv").add_argument("queue")
    p = sub.add_parser("analyze-conv")
    p.add_argument("ckpt")
    p.add_argument("--json")
    args = ap.parse_args()
    if args.cmd == "gen-conv":
        gen_conv(Path(args.queue))
    elif args.cmd == "analyze-conv":
        rep = analyze_conv(Path(args.ckpt))
        if args.json:
            Path(args.json).write_text(json.dumps(rep, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
