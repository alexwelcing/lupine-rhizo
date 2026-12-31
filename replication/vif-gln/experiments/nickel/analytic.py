"""Single species cubic EAM energy and analytical second derivative, in eV and angstrom."""

import hashlib
from pathlib import Path

import numpy as np
from scipy import linalg
from scipy.interpolate import CubicHermiteSpline, CubicSpline
from scipy.spatial import cKDTree


def table(y, h, smooth):
    x = np.arange(len(y)) * h
    if smooth:
        return CubicSpline(x, y, extrapolate=False)
    slope = np.gradient(y, h)
    slope[2:-2] = (y[:-4] - y[4:] + 8 * (y[3:-1] - y[1:-3])) / (12 * h)
    return CubicHermiteSpline(x, y, slope, extrapolate=False)


class Model:
    def __init__(self, source, sha, smooth=False):
        raw = Path(source).read_bytes()
        if hashlib.sha256(raw).hexdigest() != sha:
            raise ValueError("Unexpected model file")
        lines = raw.decode().splitlines()
        if int(lines[3].split()[0]) != 1:
            raise ValueError("One element only")
        nrho, dh, n, dr, rc = lines[4].split()[:5]
        nrho, n, dh, dr, self.rc = int(nrho), int(n), float(dh), float(dr), float(rc)
        data = np.fromstring(" ".join(lines[6:]), sep=" ")
        if len(data) != nrho + 2 * n:
            raise ValueError("setfl length")
        self.F = table(data[:nrho], dh, smooth)
        self.f = table(data[nrho : nrho + n], dr, smooth)
        self.z = table(data[nrho + n :], dr, smooth)
        self.dh = dh
        self.dr = dr

    def evaluate(self, x, L, curvature=True):
        N = len(x)
        if L <= 2 * self.rc:
            raise ValueError("Use a larger cell")
        sites = np.remainder(x + L / 8, L)
        tree = cKDTree(sites, boxsize=L)
        i, j = tree.query_pairs(self.rc, output_type="ndarray").T
        d = x[i] - x[j]
        d -= L * np.rint(d / L)
        r = linalg.norm(d, axis=1)
        u = d / r[:, None]
        if r.max() >= self.z.x[-1] or r.max() >= self.rc:
            raise ValueError("Radial cutoff or last spline bin")
        f = self.f(r)
        f1 = self.f(r, 1)
        rho = np.bincount(i, f, minlength=N) + np.bincount(j, f, minlength=N)
        F = self.F(rho)
        F1 = self.F(rho, 1)
        F2 = self.F(rho, 2)
        phi = self.z(r) / r
        phi1 = (self.z(r, 1) - phi) / r
        pair_slope = phi1 + (F1[i] + F1[j]) * f1
        grad = pair_slope[:, None] * u
        force = np.zeros_like(x)
        np.add.at(force, i, -grad)
        np.add.at(force, j, grad)
        if not np.isfinite(force).all():
            raise ValueError("Density domain")
        result = {"energy": float(F.sum() + phi.sum()), "force": force, "rho": rho}
        if not curvature:
            return result
        # Cartesian Hessian blocks from the derivative of each radial gradient.
        phi2 = (self.z(r, 2) - 2 * phi1) / r
        f2 = self.f(r, 2)
        radial = phi2 + (F1[i] + F1[j]) * f2
        tangent = pair_slope / r
        ax = u[:, :, None] * u[:, None, :]
        h = ax * (radial - tangent)[:, None, None] + np.eye(3) * tangent[:, None, None]
        # One row per site density. Both sites of each pair see the same density term.
        D = np.zeros((N, N, 3))
        p = f1[:, None] * u
        D[i, j] = -p
        D[j, i] = p
        ids = np.arange(N)
        D[ids, ids] = -D.sum(axis=1)
        D = D.reshape(N, 3 * N)
        result.update(
            i=i,
            j=j,
            r=r,
            u=u,
            F1=F1,
            F2=F2,
            f2=f2,
            phi2=phi2,
            radial=radial,
            tangent=tangent,
            h=h,
            D=D,
        )
        return result


def hessian(a, h=None, F2=None):
    n = len(a["rho"])
    H = np.zeros((n, n, 3, 3))
    i, j = a["i"], a["j"]
    if h is None:
        h = a["h"]
    H[i, j] = H[j, i] = -h
    H[np.arange(n), np.arange(n)] = -H.sum(axis=1)
    D = a["D"]
    if F2 is None:
        F2 = a["F2"]
    return H.transpose(0, 2, 1, 3).reshape(3 * n, 3 * n) + D.T @ (F2[:, None] * D)


def spectrum(H, saddle, detail=False):
    trans = np.tile(np.eye(3), (len(H) // 3, 1))
    if abs(H @ trans).max() > 1e-8 or abs(H - H.T).max() > 1e-8:
        raise ValueError("Translation or symmetry")
    # Exact orthogonal complement to translations. No frequency pinning or sign reduction.
    basis = linalg.qr(trans, mode="full")[0][:, 3:]
    w, v = linalg.eigh(basis.T @ H @ basis)
    if (w < 0).sum() != int(saddle) or abs(w).min() < 1e-6:
        raise ValueError(f"Curvature mismatch {w[:3]}")
    vals = np.log(w[w > 0]) / 2
    result = {"log_root": float(vals.sum()), "lo": float(w[0]), "hi": float(w[-1])}
    if detail:
        coef = basis @ v[:, int(saddle) :]
        result["site"] = ((coef * coef) @ vals).reshape(-1, 3).sum(axis=1)
        result["w"] = w
    return result


def rate(minimum, saddle, mass):
    hz = np.sqrt(1.602176634e-19 / (1e-20 * mass * 1.66053906660e-27)) / (2 * np.pi)
    return float(hz * 1e-12 * np.exp(minimum["log_root"] - saddle["log_root"]))
