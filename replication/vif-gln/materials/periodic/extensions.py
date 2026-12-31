"""Verify coordinate assignments and reconstruct the fixed-geometry interventions."""

import json
from pathlib import Path
import numpy as np
from itertools import product
from complete import jobs
from shortlist import frames
from swap import hybrids
from verify import read, require, validate

HERE = Path(__file__).resolve().parent


def point(row, digest, accuracy=0.1):
    require(
        row["method"] == "GFN1-xTB"
        and row["accuracy"] == accuracy
        and row["geometry_sha256"] == digest,
        "Wrong method or structure",
    )
    if row["status"] == "failed":
        require(
            row["cycles"] == 250
            and row["reason"] == "SCF not converged in 250 cycles"
            and not set(row).intersection(["energy_ev", "forces_ev_per_A"]),
            "Bad failure",
        )
        return None
    require(
        row["status"] == "converged"
        and 0 < row["cycles"] <= 250
        and np.isfinite(
            [row["energy_ev"], row["last_density_error"], row["last_energy_error_hartree"]]
        ).all(),
        "Invalid result",
    )
    return row["energy_ev"]


def transfers(dataset):
    path = dataset["path0"]
    rows = validate(read(HERE / "results.json"), path)
    data = read(HERE / "transfers.json")
    require(set(data) == {"001", "010", "011", "100", "101", "110", "Li", "F"}, "Transfer groups")
    data.update(
        {"000": rows["GFN1-xTB", 0.1, 3, "input"], "111": rows["GFN1-xTB", 0.1, 3, "relaxed"]}
    )
    energies = {k: point(data[k], digest) for k, digest, img in hybrids(path)}
    delta = {k: (v - energies["000"] if v is not None else None) for k, v in energies.items()}
    out = dict(delta_ev=delta)
    if None not in delta.values():
        out["near_rest_interaction_ev"] = delta["011"] - delta["010"] - delta["001"]
        out["li_f_interaction_ev"] = delta["010"] - delta["Li"] - delta["F"]
        out["near_with_rest_moved_ev"] = delta["011"] - delta["001"]
        out["mobile_with_hosts_moved_ev"] = delta["111"] - delta["011"]
    return out


def grid(index, data):
    row = next(r for r in data["rows"] if r["index"] == index)
    records = {}
    levels = [0.1] if index == 0 else [0.1, 0.01]
    if index == 0:
        base = validate(read(HERE / "results.json"), data["path0"])
        for k, i in product(("input", "relaxed"), row["indices"]):
            records[0.1, k, i] = base["GFN1-xTB", 0.1, i, k]
    else:
        for accuracy, prefix in zip(levels, ["candidate", "tight"], strict=True):
            raw = read(HERE / f"{prefix}{index}.json")
            for obs, (k, i, tag, _) in zip(raw, frames(row), strict=True):
                require((obs["path"], obs["geometry"], obs["image"]) == (index, k, i), "Frame ID")
                point(obs, tag, accuracy)
                records[accuracy, k, i] = obs
    added = read(HERE / f"extra{index}.json")
    missing = jobs(index, read(HERE.parent / "extra.json"), row)
    for obs, (recipe, _) in zip(added, missing, strict=True):
        require(all(obs[k] == v for k, v in recipe.items()), "Supplement mismatch")
        point(obs, recipe["geometry_sha256"], recipe["accuracy"])
        records[obs["accuracy"], obs["geometry"], obs["image"]] = obs
    for key, obs in records.items():
        require(obs["status"] == "converged", f"Unresolved point {key}")
        f = np.array(obs["forces_ev_per_A"])
        norm = np.linalg.norm(f, axis=1)
        require(
            f.shape == (len(row["initial_path"][0]["symbols"]), 3)
            and np.linalg.norm(f.sum(axis=0)) < 1e-5
            and abs(norm.max() - obs["max_force_ev_per_A"]) < 1e-8
            and abs(np.sqrt((norm**2).mean()) - obs["rms_force_ev_per_A"]) < 1e-8
            and int(norm.argmax()) == obs["max_force_index"],
            "Force audit",
        )
    out = {}
    for k in ("input", "relaxed"):
        e = np.array(
            [[records[level, k, i]["energy_ev"] for i in range(row["images"])] for level in levels]
        )
        out[k] = dict(
            relative_ev=(e[0] - e[0].min()).tolist(),
            full_ev=np.ptp(e[0]),
            three_ev=np.ptp(e[0, row["indices"]]),
            minimum=int(e[0].argmin()),
            maximum=int(e[0].argmax()),
        )
        if len(e) > 1:
            out[k]["max_shift_ev"] = abs(e[0] - e[1]).max()
            require(out[k]["max_shift_ev"] < 1e-5, "Repeat outside tolerance")
    if index in (16, 26):
        # Post hoc control. Use all input coordinates but energies and forces only at 0,2,4.
        x = np.array([a["positions_angstrom"] for a in row["initial_path"]])
        cell = np.array(row["initial_path"][0]["cell_angstrom"])
        require(
            np.max(np.linalg.norm(np.diff(x, axis=0), axis=2))
            < np.linalg.svd(cell, compute_uv=False)[-1] / 2,
            "Unwrap before projecting forces",
        )
        known = {i: records[0.1, "input", i] for i in (0, 2, 4)}
        approx = {i: obs["energy_ev"] for i, obs in known.items()}
        for i in (1, 3):
            step = x[i + 1] - x[i - 1]
            q = x[i] - (x[i - 1] + x[i + 1]) / 2
            left = -np.sum(known[i - 1]["forces_ev_per_A"] * (step + 4 * q))
            right = -np.sum(known[i + 1]["forces_ev_per_A"] * (step - 4 * q))
            approx[i] = (approx[i - 1] + approx[i + 1]) / 2 + (left - right) / 8
        out["input"]["hermite_ev"] = max(approx.values()) - min(approx.values())
    return out


def asynchronous(profiles):
    subsets = [[0, 2, 4], [0, 1, 2, 4], [0, 2, 3, 4], list(range(5))]
    result = {}
    for kind in ("input", "relaxed"):
        a, b = [
            np.array([np.ptp(np.array(profiles[i][kind]["relative_ev"])[s]) for s in subsets])
            for i in (16, 26)
        ]
        result[kind] = (b[None, :] - a[:, None]).tolist()
    return result


def subsets(profiles):
    out = {}
    for kind in ("input", "relaxed"):
        values = np.array([profiles[i][kind]["relative_ev"] for i in (16, 26)])
        out[kind] = {}
        for middle in product((0, 1), repeat=3):
            idx = [0] + [j for j, b in enumerate(middle, 1) if b] + [4]
            ranges = np.ptp(values[:, idx], axis=1)
            out[kind]["".join(map(str, idx))] = float(ranges[1] - ranges[0])
    return out


if __name__ == "__main__":
    d = read(HERE.parent / "inputs.json")
    profiles = {i: grid(i, d) for i in (0, 16, 26)}
    result = dict(
        transfers=transfers(d),
        profiles=profiles,
        gaps_ev=subsets(profiles),
        independent_grids_ev=asynchronous(profiles),
    )
    print(json.dumps(result, indent=2, allow_nan=False))
