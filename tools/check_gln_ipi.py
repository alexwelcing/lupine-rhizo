#!/usr/bin/env python3
"""Check the built-in Morse/ZBL i-PI driver over private local Unix sockets.

    python3 tools/check_gln_ipi.py --binary distill/target/debug/lupinectl

No external engine, trajectory, sidecar, network or third-party Python package.
The wire uses little-endian Bohr and Hartree. Reports use Å, eV, eV/Å and
eV virials, with small energy differences given in meV. Only synthetic pairs
are tested. Exit 0 for all checks passing, 1 for regressions, 2 for bad I/O.
"""

import argparse
import hashlib
import json
import math
import socket
import struct
import subprocess
import tempfile
import time
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path

BOHR_A = 0.529177210903
HARTREE_EV = 27.211386245988
FLOOR_A = 1.45
GAMMA_LIMIT = 2.5
ORIGIN = (0.0, 0.0, 0.0)
CUBE = ((16, 0, 0), (0, 16, 0), (0, 0, 16))
ROTATION = ((0.8, -0.6, 0), (0.6, 0.8, 0), (0, 0, 1))
DISTANCE_TOL_A = 1e-11
COVARIANCE_TOL = 1e-9  # absolute component error, in the reported units


def dot(a, b):
    return sum(x * y for x, y in zip(a, b, strict=True))


def cross(a, b):
    x, y, z = a
    u, v, w = b
    return y * w - z * v, z * u - x * w, x * v - y * u


def rotate(v):
    return tuple(dot(row, v) for row in ROTATION)


def wire_cell(cell):
    """Row vectors in Å -> i-PI H (columns, in Bohr) and its inverse."""
    a, b, c = vectors = [tuple(x / BOHR_A for x in row) for row in cell]
    volume = dot(a, cross(b, c))
    inverse = [tuple(x / volume for x in v) for v in (cross(b, c), cross(c, a), cross(a, b))]
    for i, row in enumerate(inverse):
        for j, col in enumerate(vectors):
            if not math.isclose(dot(row, col), float(i == j), rel_tol=0, abs_tol=1e-12):
                raise ValueError("inconsistent synthetic cell inverse")
    return [x for row in (*zip(*vectors, strict=True), *inverse) for x in row]


@dataclass(frozen=True)
class Frame:
    energy: float
    forces: tuple
    virial: tuple  # row-major W_ab = (r2-r1)_a * F2_b, in eV
    audit: dict

    @property
    def route(self):
        return self.audit.get("routed_backend")


@contextmanager
def session(binary, species, frames=1):
    """Use a fresh driver for each independent first-frame control."""
    with tempfile.TemporaryDirectory() as tmp, socket.socket(socket.AF_UNIX) as listener:
        path = str(Path(tmp, "ipi.sock"))
        listener.bind(path)
        listener.listen(1)
        listener.settimeout(10)
        command = [
            str(binary),
            "serve-ipi",
            "--integrator-unix",
            path,
            "--species",
            species,
            "--max-steps",
            str(frames),
            "--builtin-potential",
            "morse-zbl",
            "--min-distance-a",
            str(FLOOR_A),
            "--calm-gamma-limit",
            str(GAMMA_LIMIT),
        ]
        with subprocess.Popen(
            command, env={}, cwd=tmp, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL
        ) as proc:
            try:
                conn, _ = listener.accept()
                with conn:
                    conn.settimeout(10)
                    yield conn
                if proc.wait(timeout=10):
                    raise RuntimeError("driver exited unsuccessfully")
            finally:
                if proc.poll() is None:
                    proc.kill()


def exchange(conn, cell, xyz):
    deadline = time.monotonic() + 10

    def read(size):
        data = bytearray()
        while len(data) < size:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError("i-PI frame deadline exceeded")
            conn.settimeout(remaining)
            chunk = conn.recv(size - len(data))
            if not chunk:
                raise EOFError("truncated i-PI reply")
            data.extend(chunk)
        return data

    def header(name):
        conn.sendall(name.encode("ascii").ljust(12))

    def response(name):
        header(name)
        return read(12).decode("ascii").strip()

    status = response("STATUS")
    if status == "NEEDINIT":
        header("INIT")
        conn.sendall(struct.pack("<ii", 0, 2) + b"{}")
        status = response("STATUS")
    if status != "READY":
        raise ValueError("expected READY")
    positions = [x / BOHR_A for row in xyz for x in row]
    header("POSDATA")
    conn.sendall(struct.pack("<18di6d", *wire_cell(cell), 2, *positions))
    if response("STATUS") != "HAVEDATA" or response("GETFORCE") != "FORCEREADY":
        raise ValueError("expected HAVEDATA then FORCEREADY")
    energy, count = struct.unpack("<di", read(12))
    if count != 2:
        raise ValueError("expected forces on two atoms")
    forces = tuple(x * HARTREE_EV / BOHR_A for x in struct.unpack("<6d", read(48)))
    virial = tuple(x * HARTREE_EV for x in struct.unpack("<9d", read(72)))
    energy *= HARTREE_EV
    if not all(map(math.isfinite, (energy, *forces, *virial))):
        raise ValueError("non-finite energy, force or virial")
    (size,) = struct.unpack("<i", read(4))
    if not 0 < size < 65536:
        raise ValueError("missing or oversized i-PI audit")
    audit = json.loads(read(size))
    if not isinstance(audit, dict):
        raise ValueError("expected i-PI audit object")
    json.dumps(audit, allow_nan=False)  # also reject infinities from e.g. 1e999
    return Frame(energy, (forces[:3], forces[3:]), virial, audit)


def single(binary, species, cell, delta):
    with session(binary, species) as conn:
        return exchange(conn, cell, (ORIGIN, delta))


def audit_ok(frame, distance, step=0):
    """An omitted or rounded field must fail, even when the route is right."""
    audit = frame.audit
    values = {
        "r_min_a": distance,
        "min_distance_a": FLOOR_A,
        "distance_margin_a": distance - FLOOR_A,
        "tau_refuse": GAMMA_LIMIT,
    }
    return (
        audit.get("schema") == "dev.lupine.ipi-step-audit/v1"
        and audit.get("distance_precision") == "fp64"
        and audit.get("evaluator") == "builtin_fp64"
        and audit.get("step") == step
        and all(
            type(audit.get(key)) in (float, int)
            and math.isclose(audit[key], expected, rel_tol=0, abs_tol=DISTANCE_TOL_A)
            for key, expected in values.items()
        )
    )


def fixtures():
    # Integer shears preserve the boxes. The 4x3x4 boxes are geometry-only
    # probes, since the 6 Å pair cutoff exceeds half their shortest period.
    for shear in (0, 1, 6, 7):
        cell = ((16, 0, 0), (16 * shear, 16, 0), (0, 16 * shear, 16))
        yield f"box16_s{shear}", "Cu", cell, (0, 0, 1.25), 1.25
    for shear in (0, 8, 9):
        cell = ((4, 0, 0), (4 * shear, 3, 0), (0, 0, 4))
        yield f"box4x3x4_s{shear}", "Cu", cell, (16, 1.25, 0), 1.25
    for radius in (1.44, 1.44999999, 1.46):
        delta = (radius, 0.0, 0.0)
        yield f"rotation_{radius}_axis", "C", CUBE, delta, radius
        yield f"rotation_{radius}_rot", "C", tuple(map(rotate, CUBE)), rotate(delta), radius


def max_error(actual, expected):
    return max(abs(a - b) for a, b in zip(actual, expected, strict=True))


def covariance(reference, frame, rotated):
    # Frame x' = Q x, so F' = Q F and W' = Q W Q^T.
    forces = reference.forces
    virial = reference.virial
    if rotated:
        forces = tuple(map(rotate, forces))
        virial = tuple(
            sum(a[i] * virial[3 * i + j] * b[j] for i in range(3) for j in range(3))
            for a in ROTATION
            for b in ROTATION
        )
    return {
        "energy_error_eV": abs(frame.energy - reference.energy),
        "force_max_error_eV_per_A": max(
            max_error(f, g) for f, g in zip(frame.forces, forces, strict=True)
        ),
        "virial_max_error_eV": max_error(frame.virial, virial),
    }


def check_geometry(binary):
    rows = []
    references = {}
    for name, species, cell, delta, distance in fixtures():
        frame = single(binary, species, cell, delta)
        expected = "zbl_shield" if distance < FLOOR_A else "fast"
        row = {
            "id": name,
            "reference_A": distance,
            "measured_A": frame.audit.get("r_min_a"),
            "margin_A": frame.audit.get("distance_margin_a"),
            "distance_precision": frame.audit.get("distance_precision"),
            "evaluator": frame.audit.get("evaluator"),
            "route": frame.route,
            "expected_route": expected,
            "route_ok": frame.route == expected,
            "audit_ok": audit_ok(frame, distance),
        }
        if not name.startswith("box4x3x4"):
            group, variant = name.rsplit("_", 1)
            ref = references.setdefault(group, frame)
            errors = covariance(ref, frame, variant == "rot")
            f1, f2 = frame.forces
            errors["net_force_eV_per_A"] = math.dist(f1, tuple(-x for x in f2))
            errors["pair_virial_error_eV"] = max_error(
                frame.virial, (x * f for x in delta for f in f2)
            )
            row.update(errors)
            row["covariance_ok"] = max(errors.values()) <= COVARIANCE_TOL and math.hypot(*f2) > 0
        row["passed"] = row["route_ok"] and row["audit_ok"] and row.get("covariance_ok", True)
        rows.append(row)
    if len(rows) != 13 or len({row["id"] for row in rows}) != 13:
        raise ValueError("expected 13 distinct geometry fixtures")
    return rows


# First-frame Cu contact proxy, with the same tabulated binary32 Cordero radius.
# gamma = 0.2 + 2.31 * ((0.78 - r / (2 * r_cov)) / 0.06)^2 near 2.5.
CU_RADIUS_A = struct.unpack("<f", struct.pack("<f", 1.32))[0]
EDGE_A = 2 * CU_RADIUS_A * (0.78 - 0.06 * math.sqrt((GAMMA_LIMIT - 0.2) / 2.31))


def check_work(binary):
    rows = []
    for label, shift, expected in (
        ("below", -0.01, ("certified_fp64", "certified_fp64")),
        ("crossing", 0.0, ("certified_fp64", "fast")),
        ("above", 0.01, ("fast", "fast")),
    ):
        for h in (1e-3, 1e-4, 1e-5, 1e-6):
            radii = (EDGE_A + shift - h, EDGE_A + shift + h)
            a, b = [single(binary, "Cu", CUBE, (r, 0, 0)) for r in radii]
            # Hold atom 1 fixed and integrate F2x from r-h to r+h.
            de = 1000 * (b.energy - a.energy)
            work = 1000 * h * (a.forces[1][0] + b.forces[1][0])
            # Local trapezoid error is cubic in h, plus an FP64 floor.
            limit = 0.002 * (h / 1e-3) ** 3 + 1e-9
            routes = (a.route, b.route)
            audits = audit_ok(a, radii[0]) and audit_ok(b, radii[1])
            rows.append(
                {
                    "id": f"{label}_{h:g}",
                    "halfwidth_A": h,
                    "routes": routes,
                    "audit_ok": audits,
                    "routes_ok": routes == expected,
                    "delta_E_meV": de,
                    "work_meV": work,
                    "residual_meV": de + work,
                    "limit_meV": limit,
                    "work_ok": abs(de + work) <= limit,
                    "passed": audits and routes == expected and abs(de + work) <= limit,
                }
            )
    return rows


def check_blend(binary):
    """Compare one-sided energy and force slopes at both Cu Morse/ZBL endpoints."""
    high = 0.68 * 2.866  # Cu equilibrium distance in Å and driver default switch
    h = 1.0e-5
    rows = []
    for name, center, expected in (
        ("inner", 0.62 * high, "zbl_shield"),
        ("outer", high, "fast"),
    ):
        radii = [center + n * h for n in range(-2, 3)]
        replies = [single(binary, "Cu", CUBE, (r, 0, 0)) for r in radii]
        energy = [reply.energy for reply in replies]
        force = [reply.forces[1][0] for reply in replies]

        # Second-order stencils approach the same endpoint from opposite sides.
        def slopes(v):
            left = (3 * v[2] - 4 * v[1] + v[0]) / (2 * h)
            right = (-3 * v[2] + 4 * v[3] - v[4]) / (2 * h)
            return left, right

        ferr = max(abs(s + force[2]) for s in slopes(energy))
        left, right = slopes(force)
        stiffness_error = abs(left - right)
        audits = all(
            audit_ok(reply, r) and reply.route == expected
            for reply, r in zip(replies, radii, strict=True)
        )
        rows.append({
            "id": f"blend_{name}",
            "radius_A": center,
            "h_A": h,
            "audit_ok": audits,
            "energy_slope_error_eV_per_A": ferr,
            "force_slope_mismatch_eV_per_A2": stiffness_error,
            "force_limit_eV_per_A": 1e-5,
            "stiffness_limit_eV_per_A2": 1e-4,
            "passed": audits and ferr <= 1e-5 and stiffness_error <= 1e-4,
        })
    return rows


def trajectory(binary, dt_fs, steps):
    """Unthermostatted equal-mass Cu pair released from rest, in one session."""
    # 1 eV/Å per atomic mass unit = 0.009648533... Å/fs².
    inverse_mass = 0.009648533215665327 / 63.546
    x = [0.0, EDGE_A - 0.01]
    v = [0.0, 0.0]
    drift = 0.0
    audits = True
    routes = []
    with session(binary, "Cu", steps + 1) as conn:
        for i in range(steps + 1):
            frame = exchange(conn, CUBE, [(p, 0, 0) for p in x])
            distance = x[1] - x[0]
            audits &= audit_ok(frame, distance, i)
            if not routes or frame.route != routes[-1]:
                routes.append(frame.route)
            if i == 0:
                initial = frame.energy
            else:
                # Complete the previous kick before measuring kinetic energy.
                for j in range(2):
                    v[j] += 0.5 * dt_fs * inverse_mass * frame.forces[j][0]
            total = frame.energy + dot(v, v) / (2 * inverse_mass)
            if not math.isfinite(total):
                raise ValueError("non-finite NVE energy")
            drift = max(drift, 1000 * abs(total - initial))
            if i < steps:
                for j in range(2):
                    v[j] += 0.5 * dt_fs * inverse_mass * frame.forces[j][0]
                    x[j] += dt_fs * v[j]
    return {
        "dt_fs": dt_fs,
        "steps": steps,
        "route_sequence": routes,
        "audit_ok": audits,
        "max_abs_energy_change_meV": drift,
        "initial_energy_eV": initial,
        "final_energy_eV": total,
    }


def check_nve(binary):
    # Same 6.4 fs at both timesteps. Expect second-order convergence in dt.
    runs = [trajectory(binary, 0.1, 64), trajectory(binary, 0.05, 128)]
    coarse, fine = (r["max_abs_energy_change_meV"] for r in runs)
    return {
        "runs": runs,
        "fine_limit_meV": 0.02,
        "min_refinement_factor": 3.0,
        "passed": all(
            r["audit_ok"] and r["route_sequence"] == ["certified_fp64", "fast"] for r in runs
        )
        and fine <= 0.02
        and fine * 3 <= coarse,
    }


def run(binary):
    digest = hashlib.sha256()
    with binary.open("rb") as src:
        for chunk in iter(lambda: src.read(1048576), b""):
            digest.update(chunk)
    geometry = check_geometry(binary)
    work = check_work(binary)
    blend = check_blend(binary)
    nve = check_nve(binary)
    failures = [r["id"] for r in geometry + work + blend if not r["passed"]]
    if not nve["passed"]:
        failures.append("nve")
    return {
        "binary_sha256": digest.hexdigest(),
        "floor_A": FLOOR_A,
        "switch_A": EDGE_A,
        "distance_tol_A": DISTANCE_TOL_A,
        "covariance_tol": COVARIANCE_TOL,
        "geometry": geometry,
        "work": work,
        "blend": blend,
        "nve": nve,
        "route_mismatches": [r["id"] for r in geometry if not r["route_ok"]],
        "work_mismatches": [r["id"] for r in work if not r["work_ok"]],
        "failed_checks": failures,
        "passed": not failures,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    args = parser.parse_args()
    try:
        report = run(args.binary.resolve(strict=True))
        print(json.dumps(report, indent=2, sort_keys=True, allow_nan=False))
        return 0 if report["passed"] else 1
    except (
        OSError,
        EOFError,
        ValueError,
        ArithmeticError,
        RuntimeError,
        subprocess.TimeoutExpired,
    ) as exc:
        print(json.dumps({"passed": False, "error": type(exc).__name__, "detail": str(exc)}))
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
