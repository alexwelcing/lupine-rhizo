"""Small algebra and failure controls, independent of the benchmark outcomes."""

from itertools import product
from types import SimpleNamespace as NS

import numpy as np

from extract import features, fields, mic, require
from predict import ledger, schedule, score


def reject(fn, *args):
    try:
        fn(*args)
    except ValueError:
        return
    raise ValueError("Expected negative control to be rejected")


def invariants():
    C = np.array([[5.0, 0.0, 0.0], [3.5, 3.0, 0.1], [0.8, 0.5, 5.4]])
    host = np.array([[0.1, 2.0, 0.2], [0.7, 1.5, 1.3], [1.0, 0.8, 0.5]])
    mask = np.array([True, False, True])
    path = np.array([[1.0, 1.0, 1.0], [0.1, 1.0, 0.4], [0.7, 0.2, 0.1]])
    delta = np.array([0.35, 0.2, -0.5])
    d, f, r = fields(C, host, mask, path)
    h = (host + delta)[::-1]
    h[1] += 3 * C[0] - C[1]
    p = path + delta
    p[0] += C[2]
    for expected, actual in zip((d, f, r), fields(C, h, mask[::-1], p), strict=True):
        np.testing.assert_allclose(expected, actual, rtol=0, atol=1e-12)
    require(np.max(abs(f - r)) < 1e-4, "Reciprocal normalization")
    # In a skew cell, rounding alone can select the wrong image.
    x = np.array([[0.49, 0.49, 0.12]]) @ C
    shifts = np.array(list(product(range(-3, 4), repeat=3)))
    best = np.linalg.norm(x + shifts @ C, axis=1).min()
    require(abs(mic(x, C)[0] - best) < 1e-12 and best < np.linalg.norm(x), "Skew-cell MIC")

    def frame(dx):
        return NS(
            cell=NS(array=C),
            pbc=np.ones(3),
            numbers=np.array([3, 3, 9, 3]),
            positions=np.vstack((path[0], host + dx)),
        )

    reject(features, [frame(0.0), frame(delta)])


def challenges(catalog, data, dev, split):
    e = split["test"][0]
    reject(ledger, catalog, data, dict(dev, **{e: {}}))
    changed = {**data, e: {**data[e], "split": "train"}}
    reject(schedule, catalog, changed)
    reserved = next(iter(catalog["excluded"].values()))[0]
    reject(schedule, catalog, {**data, e: {**data[e], "parent": reserved}})
    # A failed inference row must survive with the training median.
    train = split["train"][:5]
    failed = {**data, e: dict(bvse=1.0, failed="deliberate")}
    out = score(failed, train, np.array([1.0, 1.0, 2.0, 4.0, 5.0]), [e])
    require(out[e]["augmented"] == 2.0, "Median fallback")


def independent_augmented(train, test, data, development, pred):
    """Check the normal-equation fit against a penalized rectangular least-squares solve."""
    if any("failed" in data[e] for e in train + test):
        return

    def matrix(edges):
        return np.array(
            [[data[e]["bvse"], *data[e]["geometry"], *data[e]["fourier"]] for e in edges]
        )

    y = np.array([np.ptp(development[e]["relative_ev"]) for e in train])
    x = matrix(train)
    mean, sd = x.mean(axis=0), x.std(axis=0)
    sd[sd == 0] = 1
    design = np.column_stack((np.ones(len(train)), (x - mean) / sd))
    penalty = np.sqrt(10) * np.eye(design.shape[1])[1:]
    aug = np.vstack((design, penalty))
    targets = np.r_[y, np.zeros(len(penalty))]
    coeff, _, _, _ = np.linalg.lstsq(aug, targets, rcond=None)
    expected = np.maximum(0, coeff[0] + ((matrix(test) - mean) / sd) @ coeff[1:])
    np.testing.assert_allclose(expected, [pred[e]["augmented"] for e in test], rtol=0, atol=1e-8)
