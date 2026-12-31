"""Show endpoint information first. Reveal interior calculations only on request."""

import argparse
import json

import numpy as np
from choose import select
from pencil import ROOT, endpoint, full, require, split
from reduction import placements, queries


def demonstrate(reveal=False):
    choice = select()["choice"]
    q = choice["q_cm"]
    blocks = split("primary")[0]
    rows = []
    print(f"Endpoint-only screen · {q} cm⁻¹ · rigid directions removed")
    for key in ("start", "end"):
        site = choice[key]["site"]
        counts = endpoint(blocks, site, q)["counts"]
        row = (counts[0] - 2, counts[1] - 4)
        rows.append(row)
        print(
            f"D at {site:2d}, {site + 13:2d}     total {sum(row)}     even {row[0]}     odd {row[1]}"
        )
    require(rows == [(12, 11), (13, 10)], "endpoints differ")
    print("Gökmen · same_room_species and path_touches")
    print("Each sector must hit the threshold. The even and odd branches also exchange order.")
    print("Can a single heavy nitrogen remove their degeneracy?")
    if not reveal:
        return

    from transfer import transfer

    x = transfer("primary")["exchange"]
    print(f"Full problem · t = {x['t']:.6f}   ν = {x['frequency']:.4f} cm⁻¹")
    k = full(blocks)
    true = queries(k, *placements("tag"))[0]
    forced = queries(k, *placements("force"))[0]
    wrong = np.flatnonzero(true != forced)
    require(wrong.tolist() == [210], "unexpected discrepancy")
    print(
        f"One ¹⁵N · averaging the nitrogen masses matches {len(true) - len(wrong)}/{len(true)} grid counts."
    )
    print(
        f"At t = 0.210, coupled count {true[210]}, forced symmetry {forced[210]} (rigid included)."
    )
    print("Archived ¹⁵N bound · 0.190 < min gap < 0.200 cm⁻¹. Run verify.py to check the proof.")
    print("Archived ¹³C comparison · mean gap error against the full model in cm⁻¹")
    for label, s in json.loads((ROOT / "challenge.json").read_text()).items():
        z = s["scores"]
        print(
            f"{label:8s}  two modes {z['two']['mae']:.5f}   six vectors {z['six']['mae']:.5f}   largest site {s['largest']}"
        )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--reveal", action="store_true")
    demonstrate(p.parse_args().reveal)
