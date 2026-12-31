"""Test a second-order mirror rule without changing the original routes."""

import argparse
from pathlib import Path
import sys

import numpy as np
from scipy import sparse
from scipy.sparse.linalg import splu

import challenge
from geometry import BOXES, EXTRA, check, ideal, reflection, operator
from material import evaluate
from router import BUDGET, FAILED, Mirror, accepted, bases, full, matrix, project, result
import transfer

KEYS = ("W96", "Z64", "W256", "Z384")


def new(key):
    x, box, types = ideal(key)
    r, p = reflection(key)
    rng = np.random.default_rng(8841 + KEYS.index(key))
    for i in range(16):
        y = rng.normal(size=x.shape)
        y = (y + y[p] @ r) / 2
        y *= 0.01 / np.linalg.norm(y, axis=1).max()
        change = np.zeros_like(x)
        if i % 2:
            change[:] = rng.normal(size=x.shape)
        else:
            change[rng.integers(2, len(x))] = rng.normal(size=3)
        amp = 10 ** rng.uniform(-10, -3)
        change *= amp / np.linalg.norm(change, axis=1).max()
        _, _, H = evaluate(x + y + change, box, types)
        yield f"near-{i:02d}", H, amp


def floor(M, U):
    # Inertia via congruence of the -I border. A numerical sign check,
    # not a verified floating-point enclosure of all eigenvalues.
    d = M.shape[0]
    n = 1 + d // 3
    g = 0.25
    for _ in range(12):
        V = np.sqrt(g / n) * U
        border = sparse.bmat([[M - g * sparse.eye(d), V], [V.T, -sparse.eye(3)]], format="csc")
        try:
            lu = splu(
                border,
                permc_spec="MMD_AT_PLUS_A",
                diag_pivot_thresh=0.0,
                options={"SymmetricMode": True, "Equil": False},
            )
            piv = lu.U.diagonal()
            if (
                np.isfinite(piv).all()
                and np.min(abs(piv)) > 1e-10
                and np.array_equal(lu.perm_r, lu.perm_c)
                and np.count_nonzero(piv < 0) == 3
            ):
                return g
        except FAILED:
            pass
        g /= 4
    return None


def selection(k, R):
    M, s = project(k, R)
    check((R @ M @ R - M).nnz == 0, "Projection lost mirror invariance")
    try:
        m = Mirror(M, bases(R))
    except FAILED:
        return dict(old=False, extra=False, reason="uncertain", answer=full(M))
    old = accepted(s, m.gap)
    ans = result(m.log, m.C, "mirror")
    out = dict(old=old, extra=False, answer=ans)
    if old:
        return out
    d = k.shape[0]
    U = sparse.csr_matrix(np.tile(np.eye(3), (d // 3, 1)))
    T = sparse.vstack((-U.T, sparse.eye(d)), format="csr")
    E = k - M
    norm = float(np.linalg.norm((T @ E @ T.T).data))
    if norm >= 0.25:
        return dict(**out, reason="size")
    g = floor(M, U)
    if g is None or norm >= g:
        return dict(**out, reason="gap")
    q = norm / g
    even = (E + R @ E @ R) * 0.5
    trace = float(abs((T @ even @ T.T).data).sum() / g)
    log = trace + 0.5 * q * q / (1 - q)
    z = E @ m.y
    abs_error = float(np.linalg.norm(m.y.T @ z) + np.linalg.norm(T @ z) ** 2 / (g - norm))
    denom = float(np.linalg.norm(m.C) - abs_error)
    bound = abs_error / denom if denom > 0 else None
    out.update(
        extra=bound is not None and max(log, bound) <= BUDGET,
        log_bound=log,
        compliance_bound=bound,
        gap=g,
        trace=trace,
        q=q,
    )
    return out


def panel(key):
    R = operator(key)
    gen = challenge.sequence if key in BOXES else transfer.samples
    out = {}
    for label, H, _ in gen(key):
        if label == "ideal":
            origin = H
            if key in EXTRA:
                continue
        out[label] = selection(matrix(H), R)
    if key in BOXES:
        for label, H, _ in challenge.springs(key, origin):
            out[label] = selection(matrix(H), R)
    return out


def predict():
    return {
        key: {
            label: dict(**selection(matrix(H), operator(key)), amplitude=amp)
            for label, H, amp in new(key)
        }
        for key in KEYS
    }


def reference():
    from oracle import oracle

    return {key: {label: oracle(H, 1) for label, H, _ in new(key)} for key in KEYS}


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("stage", choices=["predict", "reference", "explore"])
    p.add_argument("folder", type=Path)
    a = p.parse_args()
    if a.stage == "predict":
        a.folder.mkdir(parents=True)
        challenge.store(a.folder / "near.json", predict())
    elif a.stage == "reference":
        challenge.store(a.folder / "dense.json", reference())
    else:
        saved = {}
        for k in (*BOXES, *EXTRA):
            print(k, file=sys.stderr, flush=True)
            saved[k] = panel(k)
        challenge.store(a.folder / "earlier.json", saved)
