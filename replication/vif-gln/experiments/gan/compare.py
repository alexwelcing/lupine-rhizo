"""Decision metric shared by the offline audit and additional comparator."""

import numpy as np
from geometry import check


def errors(ans, ref):
    for record in (ans, ref):
        check(isinstance(record["valid"], bool), "Missing physical sign")
        if record["valid"]:
            C = np.asarray(record["compliance"])
            check(
                C.shape == (3, 3) and np.isfinite(C).all() and np.isfinite(record["logdet"]),
                "Invalid calculation",
            )
        else:
            check(
                record["compliance"] is None and record["logdet"] is None,
                "Reported an indefinite answer",
            )
    if not ans["valid"] or not ref["valid"]:
        return dict(ok=ans["valid"] == ref["valid"], log=None, compliance=None)
    a, b = (np.asarray(v["compliance"]) for v in (ans, ref))
    check(np.linalg.norm(b) > 0, "Empty reference")
    d = abs(ans["logdet"] - ref["logdet"])
    c = float(np.linalg.norm(a - b) / np.linalg.norm(b))
    return dict(ok=d <= 1e-6 and c <= 1e-6, log=d, compliance=c)
