"""Transfer the same decision rules to a dilated sheet. No threshold scan."""

import numpy as np
from exact import bareiss, count
from lattice import bases, masses, matrices, require, save, split
from moments import integer_model
from raman import folded, gamma
from response import analyze
from sensitivity import audit


def run():
    k, meta = matrices("strain")
    s = analyze("strain")
    before, after = [gamma(folded(model), 0.801) for model in ("pbe", "strain")]
    w = np.array([split(k, masses(c)) for c in (17767, 19909)])

    def decision(q):
        counts = (w < q).sum(axis=2).tolist()
        margin = float(abs(w - q).min())
        return {
            "threshold": q,
            "counts": counts,
            "margin": margin,
            "pass": counts == [[22, 24], [23, 23]] and margin > 0.05,
        }

    offsets = (w[:, 0, 22] - w[:, 1, 23]).tolist()
    z, _ = integer_model("strain")
    q = round(1325 * after / before * 1000)
    exact = []
    for j in [q - 50, q + 50]:
        endpoint = []
        for code in (17767, 19909):
            mat = z.astype(object) * 1000000 - j * j * np.diag(masses(code)).astype(object)
            endpoint.append([count(bareiss(v.T @ mat @ v)[1]) for v in bases()])
        require(endpoint == decision(j / 1000)["counts"], "scaled count")
        exact.append([j, endpoint])
    return {
        "scaled_brackets_milli": exact,
        "meta": meta,
        "gamma_pair": [before, after],
        "nominal": decision(1325),
        "scaled": decision(1325 * after / before),
        "rank_offsets": offsets,
        "rank_reversal": offsets[0] * offsets[1] < 0,
        "response": s,
        "sum_rule": audit("strain"),
    }


if __name__ == "__main__":
    save("strain.json", run())
