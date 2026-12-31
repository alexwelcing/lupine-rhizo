"""Regression checks on missing data, alternate endpoint identity, ties and integer precision."""

from copy import deepcopy
from pathlib import Path
import json

from verify import check, check_receipts, compare_images, join, ordering, reconcile
from grid import uniform

HERE = Path(__file__).resolve().parent


def rejection(fn, message):
    try:
        fn()
    except ValueError:
        return
    raise ValueError("Invalid record accepted: " + message)


def controls():
    tables = json.loads((HERE / "profiles.json").read_text())
    outputs = json.loads((HERE / "outputs.json").read_text())
    damaged = deepcopy(tables)
    del damaged["Li5+x/hop7"]
    rejection(lambda: check_receipts(damaged, outputs), "missing unused hop")
    damaged = deepcopy(tables)
    damaged["Li5+x/hop7"]["energy_uev"][1] += 2
    rejection(lambda: check_receipts(damaged, outputs), "excess rounding error")
    damaged = deepcopy(outputs)
    damaged["Li4+x/hop2"][0]["xyz_sha256"] = "0" * 64
    rejection(lambda: join("Li4+x", damaged), "different hop boundary")
    damaged = deepcopy(outputs)
    damaged["Li4+x/stitched"][18]["nsw"] = 0
    rejection(lambda: reconcile("Li4+x", damaged), "unexpected alternate peak")
    check(compare_images([0, -4, 3, -2, 0])["missed_minimum_mev"] == 0.004, "Interior well")
    check(compare_images([0, 3, -2, 0])["indices"] == [0, 1, 2, 3], "Even midpoint control")
    check(uniform(5, 3) == [0, 3, 5], "Tie direction")
    tied = {f"A/hop{i}": dict(energy_uev=[0, 1, 0]) for i in (1, 2)}
    check(ordering(tied, {"A": 2})["A"]["ties"] == [[1, 2]], "Exact tie")
    return dict(invalid_rejected=4, edge_cases=4)


if __name__ == "__main__":
    print(json.dumps(controls()))
