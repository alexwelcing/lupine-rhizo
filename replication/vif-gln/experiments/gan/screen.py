"""Exploratory numerical screen. It does not change the historical stream or its timings."""

from decimal import localcontext
import numpy as np
from scipy import sparse

import router
from limit.decimal_ldl import exact, response


def decimal_answer(K, digits=45, reverse=False):
    """Use the exact binary64 matrix entries. Reverse the elimination order of sites
    for the independent check, keeping the three loaded coordinates last.
    """
    with localcontext() as ctx:
        ctx.prec = digits
        A = K.toarray()
        if reverse:
            from limit.decimal_ldl import eliminate

            order = list(reversed(range(len(A))))
            work = [[exact(A[i, j]) for j in order] for i in order]
            offset = eliminate(work, stop=3)
            if offset is None:
                return router.no_answer("decimal_nonpositive")
            # Inverse of the Schur complement on the last three coordinates.
            tail = [
                [work[i][j] if j <= i else work[j][i] for j in (-1, -2, -3)] for i in (-1, -2, -3)
            ]
            sol = response(tail, offset)
        else:
            sol = response([[exact(z) for z in row] for row in A])
        if sol is None:
            return router.no_answer("decimal_nonpositive")
        log, c = sol
        return router.result(float(log), np.array(c, dtype=float), "decimal")


def screen(K, ans):
    """Check a candidate without consulting a reference. None means unresolved."""
    n = K.shape[0]
    scale = np.max(np.asarray(abs(K).sum(axis=1)))
    shift = n * np.finfo(float).eps * scale / router.BUDGET
    if ans is not None and ans.get("gap", 0) - ans.get("dropped", 0) > shift:
        return ans
    try:
        router.factor(K - shift * sparse.eye(n, format="csr"))
        if ans is not None and ans["route"] in ("sparse", "dense"):
            return ans
        retry = router.full(K)
        if retry["valid"]:
            return retry
    except router.FAILED:
        pass
    except ValueError as exc:
        if str(exc) != "Unresolved dense load":
            raise
    if n <= 192:
        return decimal_answer(K)
    return None


class Screened:
    def __init__(self, R):
        self.stream = router.Stream(R)

    def decide(self, H):
        K = router.matrix(H)
        try:
            candidate = self.stream.decide(H)
        except ValueError as exc:
            if str(exc) != "Unresolved dense load":
                raise
            candidate = None
        return screen(K, candidate)
