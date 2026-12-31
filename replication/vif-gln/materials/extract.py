"""Extract the active Z1 geometries and comparison data from a pinned Rhizo tree."""

import argparse
import hashlib
import json
from pathlib import Path

HASHES = {
    "z1-union-campaign.json": "c9520814b44bbd13b9c09742c4afb6d95203af38bcd2c3888a2a4e7b9943f074",
    "z1_nebdft2k_barriers.lock.json": "192fe54a5579cc421f6644d5d76fb442c6dfb985f014dc4741549e29052efb68",
}


def read(root, name):
    raw = (root / "data/candidates" / name).read_bytes()
    if hashlib.sha256(raw).hexdigest() != HASHES[name]:
        raise ValueError(f"Wrong revision of {name}")
    return json.loads(raw)


def extract(root):
    campaign, panel = (read(root, f) for f in HASHES)
    rows = []
    for result in campaign["per_path"]:
        i = result["path_index"]
        p = panel["paths"][i]
        ref = p["reference"]
        if (
            p["path_id"] != result["path_id"]
            or not result["dense_complete"]
            or result["reference_barrier_ev"] != p["reference_barrier_ev"]
        ):
            raise ValueError(f"Incompatible record {i}")
        indices = [0, ref["saddle_image_index"], len(p["input_images"]) - 1]
        rows.append(
            {
                "index": i,
                "id": p["path_id"],
                "system": p["chemical_system"],
                "gpaw": result["dense_barrier_ev"],
                "vasp": result["reference_barrier_ev"],
                "signed_mev": result["dense_vs_vasp_signed_error_mev"],
                "images": result["image_count"],
                "reference_profile": ref["energies_ev"],
                "models": {
                    name: [m["model_min_index"], m["model_max_index"], m["sparse_barrier_ev"]]
                    for name, m in result["per_model"].items()
                    if m["complete"]
                },
                "initial_path": p["input_images"],
                "indices": indices,
                "input": [p["input_images"][j] for j in indices],
                "relaxed": [ref[k] for k in ("endpoint_initial", "saddle", "endpoint_final")],
            }
        )
    return {
        "path0": panel["paths"][0],
        "rows": rows,
        "deferred": campaign["deferred_path_indices"],
        "source_sha256": HASHES,
        "gate_mev": campaign["thresholds"]["win_mev"],
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rhizo_root", type=Path)
    print(
        json.dumps(extract(parser.parse_args().rhizo_root), separators=(",", ":"), sort_keys=True)
    )
