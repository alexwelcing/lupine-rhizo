"""Dense Decimal arithmetic for one grounded rank-one update and a separate remedy."""

from decimal import Decimal, localcontext


def exact(x):
    return Decimal.from_float(float(x))


def eliminate(A, stop=0):
    """Overwrite lower triangle by L and D, leaving stop trailing variables."""
    n = len(A)
    log = Decimal(0)
    for k in range(n - stop):
        pivot = A[k][k]
        if pivot <= 0:
            return None
        log += pivot.ln()
        # Original column values are retained temporarily to avoid multiplying
        # a rounded multiplier by the pivot again.
        col = [row[k] for row in A]
        for i in range(k + 1, n):
            if not col[i]:
                continue
            row = A[i]
            factor = col[i] / pivot
            row[k] = factor
            for j in range(k + 1, i + 1):
                if col[j]:
                    row[j] -= factor * col[j]
    return log


def response(A, offset=Decimal(0)):
    """Direct LDLᵀ and compliance from L⁻¹ B, B = first three unit vectors."""
    log = eliminate(A)
    if log is None:
        return None
    n = len(A)
    Y = []
    for i in range(n):
        y = [Decimal(int(i == j)) for j in range(3)]
        for j in range(i):
            if A[i][j]:
                for c in range(3):
                    y[c] -= A[i][j] * Y[j][c]
        Y.append(y)
    C = [[sum(Y[k][i] * Y[k][j] / A[k][k] for k in range(n)) for j in range(3)] for i in range(3)]
    return log + offset, C


def change(base, delta):
    """Rank-one determinant lemma and Sherman–Morrison for the recorded Δ."""
    log, C = base
    margin = 1 + delta * C[0][0]
    if margin <= 0:
        return margin, None
    new = [[C[i][j] - delta * C[i][0] * C[0][j] / margin for j in range(3)] for i in range(3)]
    return margin, (log + margin.ln(), new)


def compare(first, second):
    if (first is None) != (second is None):
        raise ValueError("Independent decimal factorizations disagree on stability")
    if first is None:
        return None
    log, C = first
    h, D = second
    diff = sum((C[i][j] - D[i][j]) ** 2 for i in range(3) for j in range(3))
    norm = sum(x * x for row in C for x in row)
    return [str(abs(log - h)), str((diff / norm).sqrt())]


def pack(answer):
    if answer is None:
        return {"valid": False, "logdet": None, "compliance": None}
    log, C = answer
    return {"valid": True, "logdet": str(log), "compliance": [[str(v) for v in row] for row in C]}


def remedy(K, diagonal):
    """Keep the loaded coordinates last and eliminate all others at 45 digits."""
    order = [*range(3, len(K)), 0, 1, 2]
    A = [[exact(K[i, j]) for j in order] for i in order]
    offset = eliminate(A, stop=3)
    if offset is None:
        raise ValueError("Cannot form the loaded Schur complement")
    out = []
    for diag in diagonal:
        S = [row[-3:] for row in A[-3:]]
        S[0][0] += exact(diag) - exact(K[0, 0])
        out.append(response(S, offset))
    return out


def calculate(K, values):
    with localcontext() as context:
        context.prec = 45
        alternatives = remedy(K, [v["diagonal"] for v in values])
    with localcontext() as context:
        context.prec = 60
        A = [[exact(x) for x in row] for row in K]
        base = response([row[:] for row in A])
        if base is None:
            raise ValueError("Reference must start positive definite")
        rows = []
        for item, other in zip(values, alternatives, strict=True):
            actual = exact(item["diagonal"])
            delta = actual - A[0][0]
            margin, truth = change(base, delta)
            row = {
                "delta": str(delta),
                "margin": str(margin),
                "truth": pack(truth),
                "remedy": pack(other),
            }
            if item["exponent"] in (5, 14):
                direct = [a[:] for a in A]
                direct[0][0] = actual
                test = response(direct)
                errors = compare(truth, test)
                if errors and max(map(Decimal, errors)) >= Decimal("1e-30"):
                    raise ValueError("Independent decimal comparison exceeds tolerance")
                row["direct"] = {"valid": test is not None, "errors": errors}
            rows.append(row)
        return {"ideal": pack(base), "records": rows}
