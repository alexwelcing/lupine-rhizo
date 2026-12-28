"""Offline arithmetic replay for the dated public record. Python 3.10+.

No model, solver, network or credential access. This checks stored
numbers, without claiming the underlying calculations were independently run.
"""
from __future__ import annotations

import argparse
import csv
import hashlib
import io
import json
import math
from pathlib import Path
import struct
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
RECORD = ROOT / "docs/releases/replay-2026-12-28.v1.json"
RECORD_SHA256 = "f74317afa9151d2a231dc68c972336b0a6bc57c9376768ff8f3156ba70c5bde5"
SOURCE = "fea2af7c89a5ea77d8c067414ae96be1f3949e47"
HALIDES = "desktop/research/halides.csv"
CANDIDATES = "data/candidates/"
Z1_PANEL = CANDIDATES + "z1_nebdft2k_barriers.lock.json"
Z1_COUNTS = CANDIDATES + "z1-union-anchor-economics.json"
Z1_RUN = CANDIDATES + "z1-union-campaign.json"
Z3_PANEL = CANDIDATES + "z3_catbench_bm_adsorption.lock.json"
Z3_SPLITS = CANDIDATES + "z3_catbench_bm_delta_splits.lock.json"
Z3_ERRORS = CANDIDATES + "z3/delta-correction-report.json"
INPUTS = (HALIDES, Z1_PANEL, Z1_COUNTS, Z1_RUN, Z3_PANEL, Z3_SPLITS, Z3_ERRORS)
MODELS = ("chgnet", "mace-mp-medium", "mace-mp-small", "mace-mpa-0-medium")
CHECKSUMS = "53364901bdfa1528a6c43130ceb5bd493b6dc618d6d6ea7227e73e91b0a5b234"


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def f32(value):
    return struct.unpack(">f", struct.pack(">f", value))[0]


def halides(raw):
    above = [0, 0]
    erased = [[], []]
    seen = set()
    retained = 0
    for row in csv.DictReader(io.StringIO(raw.decode("utf-8"))):
        frame = int(row["frame_id"])
        require(frame not in seen, "repeated frame")
        seen.add(frame)
        retained += row["retained"] == "true"
        base, end = float(row["base_ev"]), float(row["frame_ev"])
        gap = end - base
        require(math.isfinite(gap), "nonfinite reference")
        for i, value in enumerate((f32(f32(end) - f32(base)), f32(gap))):
            above[i] += abs(value - gap) * 1000 > 1.5
            if value == 0 and gap != 0:
                erased[i].append([frame, int(row["reference_id"]), round(gap * 1000, 9)])
    return {"pairs": len(seen), "retained_subset_unused": retained, "threshold_meV": 1.5,
            "round_first": {"above": above[0], "erased_frame_reference_meV": erased[0]},
            "subtract_first": {"above": above[1], "erased_frame_reference_meV": erased[1]}}


def projections(paths):
    # Count complete model-path profiles only. Never union image numbers across paths.
    groups = {"available": [], "all_four": []}
    for row in paths:
        union = set()
        naive = 0
        n = row["image_count"]
        width = 2 if n <= 6 else 1
        models = row["per_model"]
        require(set(models) <= set(MODELS), "unknown guidance model")
        for profile in models.values():
            lo, hi = profile["model_min_index"], profile["model_max_index"]
            require(0 <= lo < n and 0 <= hi < n, "extremum outside path")
            anchors = {0, n - 1, lo} | set(range(max(0, hi - width), min(n, hi + width + 1)))
            require(sorted(anchors) == profile["anchor_indices"], "model anchors")
            naive += len(anchors)
            union.update(anchors)
        require(sorted(union) == row["union_anchor_indices"] and naive == row["naive_anchor_count"],
                "projected anchors")
        if models:
            counts = (len(models), naive, len(union), n)
            groups["available"].append(counts)
            if len(models) == len(MODELS):
                groups["all_four"].append(counts)
    out = {}
    for name, rows in groups.items():
        pairs, naive, shared, images = map(sum, zip(*rows))
        out[name] = {"paths": len(rows), "model_path_pairs": pairs, "separate": naive, "shared": shared,
                     "available_images": images,
                     "projected_reduction_percent": round(100 * (1 - shared / naive), 4)}
    return out


def barriers(panel, counts, run):
    paths = counts["per_path"]
    indices = set(range(len(panel["paths"])))
    require([r["path_index"] for r in paths] == sorted(indices), "path coverage")
    for row, ref in zip(paths, panel["paths"], strict=True):
        require(row["path_id"] == ref["path_id"] and row["image_count"] == len(ref["input_images"]), "path identity")
    deferred = set(counts["deferred_from_dft_execution"]["path_indices"])
    active = run["per_path"]
    require([r["path_index"] for r in active] == sorted(indices - deferred), "execution cohort")
    errors = {model: [] for model in MODELS}
    evaluated = 0
    for row in active:
        i = row["path_index"]
        ref = panel["paths"][i]
        require(row["path_id"] == ref["path_id"] and row["reference_barrier_ev"] == ref["reference_barrier_ev"]
                and row["dense_complete"] and set(row["per_model"]) == set(paths[i]["per_model"]), "pilot linkage")
        require(row["anchors_evaluated"] == list(range(len(ref["input_images"]))), "dense image coverage")
        evaluated += len(row["anchors_evaluated"])
        for model, result in row["per_model"].items():
            sparse = result["sparse_barrier_ev"]
            require(result["complete"] and result["anchor_indices"] == paths[i]["per_model"][model]["anchor_indices"],
                    "pilot anchors")
            errors[model].append((abs(sparse - row["dense_barrier_ev"]) * 1000,
                                  abs(sparse - ref["reference_barrier_ev"]) * 1000))
    scores = {}
    for model, rows in errors.items():
        same, external = (math.fsum(v) / len(rows) for v in zip(*rows))
        scores[model] = {"guided": len(rows), "vs_dense_GPAW_meV": round(same, 4), "vs_VASP_meV": round(external, 4)}
    return {"panel_paths": len(paths), "projected_evaluation_counts": projections(paths),
            "amended_pilot": {"active": len(active), "deferred": len(deferred),
                              "recorded_anchor_evaluations": evaluated, "mae": scores}}


def adsorption(panel, split, report):
    groups = split["splits"]
    ids = [r["candidate_id"] for r in panel["candidates"]]
    test = groups["confirmatory_test"]
    require(sorted(ids) == sorted(sum(groups.values(), [])) and len(set(ids)) == len(ids)
            and [len(groups[k]) for k in ("delta_train", "delta_validation", "confirmatory_test")] == [6, 6, 20],
            "incomplete or overlapping split")
    require(set(report["models"]) == set(MODELS), "model coverage")
    scores = {}
    for model, data in report["models"].items():
        rows = data["test_rows"]
        require(sorted(r["candidate_id"] for r in rows) == sorted(test), "holdout identity")
        raw = [r["baseline_signed_error_ev"] for r in rows]
        corrected = [v - r["delta_correction_ev"] for v, r in zip(raw, rows, strict=True)]
        require(all(math.isclose(v, r["corrected_signed_error_ev"], abs_tol=1e-12)
                    for v, r in zip(corrected, rows, strict=True)), "correction sign")
        base, final = (math.fsum(map(abs, values)) / len(test) for values in (raw, corrected))
        require(data["gate_threshold_ev"] == 0.1 and math.isclose(base, data["baseline_test_mae"])
                and math.isclose(final, data["corrected_test_mae"]), "recorded metric")
        scores[model] = {"raw_eV": round(base, 6), "corrected_eV": round(final, 6), "passed": final <= 0.1}
    return {"train": 6, "validation": 6, "holdout": len(test), "gate_eV": 0.1, "mae_vs_DFT": scores}


def replay(raw):
    sha = {p: digest(raw[p]) for p in INPUTS}
    d = {p: json.loads(raw[p]) for p in INPUTS if p != HALIDES}
    require(d[Z1_COUNTS]["sources"]["input_sha256"]["panel"] == "sha256:" + sha[Z1_PANEL]
            and d[Z3_ERRORS]["panel_sha256"] == sha[Z3_PANEL]
            and d[Z3_ERRORS]["splits_sha256"] == sha[Z3_SPLITS], "panel or split fingerprint")
    return {"schema": "lupine.public-replay.v1", "source_commit": SOURCE,
            "scope": "Archived arithmetic only. No new inference, DFT, timing or cost measurements.",
            "attribution": "Lupine Science. See replay-2026-12-28.md for original sources, licenses and limitations.",
            "input_sha256": sha, "desktop_v1_0_0_SHA256SUMS_sha256": CHECKSUMS,
            "halides": halides(raw[HALIDES]), "z1": barriers(d[Z1_PANEL], d[Z1_COUNTS], d[Z1_RUN]),
            "z3": adsorption(d[Z3_PANEL], d[Z3_SPLITS], d[Z3_ERRORS])}


def verify_assets(directory):
    # No fetching or executing release files. Only the pinned list supplies filenames.
    checksum_file = directory / "SHA256SUMS"
    require(checksum_file.is_file() and not checksum_file.is_symlink(), "missing release checksum list")
    raw = checksum_file.read_bytes()
    require(digest(raw) == CHECKSUMS, "unexpected release checksum list")
    entries = [line.split() for line in raw.decode("ascii").splitlines()]
    require(len({name for _, name in entries}) == len(entries) == 18, "release coverage")
    for expected, name in entries:
        asset = directory / name
        require(asset.is_file() and not asset.is_symlink() and digest(asset.read_bytes()) == expected, name)
    with ZipFile(directory / "Lupine-1.0.0-desktop-source.zip") as archive:
        require(archive.comment.decode("ascii") == SOURCE, "source archive revision")


def verify(raw, record):
    # These byte pins also work in source archives and depth-one checkouts.
    require(digest(record) == RECORD_SHA256, "unexpected record, check version and LF file endings")
    expected = json.loads(record)
    for p in INPUTS:
        require(digest(raw[p]) == expected["input_sha256"][p], f"input mismatch: {p}")
    actual = json.dumps(replay(raw), indent=2, sort_keys=True, allow_nan=False) + "\n"
    require(actual.encode("utf-8") == record, "recorded arithmetic mismatch")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", type=Path, help="optional directory with the 19 public desktop release files")
    args = parser.parse_args()
    verify({p: (ROOT / p).read_bytes() for p in INPUTS}, RECORD.read_bytes())
    print("Matched all seven input hashes and the archived arithmetic.")
    if args.assets:
        verify_assets(args.assets)
        print("Matched the release checksum list, 18 assets and source ZIP revision.")


if __name__ == "__main__":
    main()
