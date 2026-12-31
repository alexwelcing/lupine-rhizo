"""Generate the exploratory conditioning sweep. Run with one BLAS thread."""

import argparse
import hashlib
import json
import sys
from pathlib import Path

import numpy as np
import scipy
from scipy import sparse

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))

from geometry import ideal, operator
from material import evaluate
from oracle import oracle
from router import Stream, full, matrix

from decimal_ldl import calculate


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def ideal_input():
    _, _, H = evaluate(*ideal("Z64"))
    if H.shape != (192, 192):
        raise ValueError("Z64 geometry")
    return H


def inputs(H, critical):
    K0 = matrix(H)
    vec = sparse.csr_matrix(([-1.0, 1.0], ([0, 3], [0, 0])), shape=(192, 1))
    pair = vec @ vec.T
    for p in range(5, 15):
        for side in (-1, 1):
            strength = critical * (1 + side * 10.0 ** (-p))
            test = H - pair * strength
            K = matrix(test)
            change = (K - K0).tocoo()
            if change.nnz != 1 or change.row[0] != 0 or change.col[0] != 0:
                raise ValueError("Expected a single grounded diagonal change")
            yield (
                {"exponent": p, "side": side, "strength": strength, "diagonal": float(K[0, 0])},
                test,
                K,
            )


def attempts(fn, *args):
    try:
        row = fn(*args)
    except (ValueError, RuntimeError, ArithmeticError, np.linalg.LinAlgError) as exc:
        reason = str(exc)
        status = (
            "refusal" if reason in ("Unresolved dense load", "Unresolved sparse load") else "error"
        )
        return {"status": status, "reason": reason, "exception": type(exc).__name__}
    return {"status": "returned", "answer": row}


def routes(H, critical):
    stream = Stream(operator("Z64"))
    setup = stream.decide(H)
    rows = []
    for row, test, K in inputs(H, critical):
        row["stream"] = attempts(stream.decide, test)
        row["fallback"] = attempts(full, K)
        row["dense"] = attempts(oracle, test, 1)
        rows.append(row)
    return setup, rows


def generate(folder):
    folder.mkdir(parents=True, exist_ok=False)
    H = ideal_input()
    np.savez_compressed(folder / "ideal.npz", H=H.toarray())
    K = matrix(H)
    critical = 1.0 / float(full(K)["compliance"][0][0])
    setup, rows = routes(H, critical)
    record = {
        "python": sys.version.split()[0],
        "numpy": np.__version__,
        "scipy": scipy.__version__,
        "critical": critical,
        "setup": setup,
        "rows": rows,
        "decimal": calculate(K.toarray(), rows),
    }
    (folder / "results.json").write_text(json.dumps(record, indent=2, allow_nan=False) + "\n")
    locks = {k: sha(folder / k) for k in ("results.json", "ideal.npz")}
    (folder / "manifest.json").write_text(json.dumps(locks, indent=2) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    generate(p.parse_args().folder)
