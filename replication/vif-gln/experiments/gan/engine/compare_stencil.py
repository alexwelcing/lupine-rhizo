"""Post hoc sensitivity of both observables to the derivative source."""

import argparse
import json
from pathlib import Path

import numpy as np
from scipy.sparse import csr_matrix

from generate import HERE, check, subset


def compare(folder):
    from material import evaluate
    from oracle import oracle

    from verify import replay

    check(replay(folder)["criteria_met"], "Complete the primary validation before interpretation")
    result = {}
    for name, (x, side, types) in subset():
        with np.load(folder / name, allow_pickle=False) as z:
            numeric = csr_matrix(z["hessian"])
        source = oracle(evaluate(x, side, types)[2], 1)
        finite = oracle(numeric, 1)
        row = {
            "analytical_positive": source["valid"],
            "stencil_positive": finite["valid"],
            "translation_residual": finite["diagnostics"]["translation_max_abs"],
            "logdet_abs": None,
            "compliance_relative": None,
        }
        if source["valid"] and finite["valid"]:
            ref = np.asarray(source["compliance"])
            delta = np.asarray(finite["compliance"]) - ref
            row["logdet_abs"] = abs(finite["logdet"] - source["logdet"])
            row["compliance_relative"] = float(np.linalg.norm(delta) / np.linalg.norm(ref))
        result[name[:-4]] = row
    errors = [r for r in result.values() if r["logdet_abs"] is not None]
    return {
        "classification_disagreements": sum(
            r["analytical_positive"] != r["stencil_positive"] for r in result.values()
        ),
        "comparable": len(errors),
        "maxima": {
            k: max((r[k] for r in errors), default=None)
            for k in ("logdet_abs", "compliance_relative", "translation_residual")
        },
        "outside_logdet_scale": sum(r["logdet_abs"] > 1e-6 for r in errors),
        "outside_compliance_scale": sum(r["compliance_relative"] > 1e-6 for r in errors),
        "records": result,
    }


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("directory", type=Path, nargs="?", default=HERE / "data")
    print(json.dumps(compare(p.parse_args().directory), indent=2, allow_nan=False))
