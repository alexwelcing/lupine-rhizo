"""Untimed secondary validation. The schedule sizes were known before this run."""

import argparse
from hashlib import sha256
import lzma
from pathlib import Path
import numpy as np

from trial import HERE, positions, save, need, compute, ARMS
from evidence import authenticate, inputs, read, direct_matrix, geometry, original

DIGEST = "a9f70e29be1902a050c92d4c328ebf245e7511f92001151bb986a0fda2d8b2e0"


def mask(rows, seq):
    return np.bitwise_xor(rows.view("<u8"), seq.view("<u8"))


def witness(tables, tape, direct, out):
    from simulate import Cell

    authenticate(tape)
    cert = HERE / "certificate/alternate.json"
    need(sha256(cert.read_bytes()).hexdigest() == DIGEST, "Unexpected pairing")
    schedule = read(cert)
    report = []
    calls = 0
    out.mkdir(parents=True)
    for i, x in enumerate(positions("Cu7")):
        t = "xy"[i]
        groups = schedule[t]
        ops, route, _ = geometry("Cu7", i, x)
        need(
            sorted(k for group in groups for k, g in group) == list(range(len(route[0]))),
            "Coverage",
        )
        cell = Cell(tables, "Cu7", x)
        prior = compute.packing
        try:
            compute.packing = lambda *args: groups
            rows, _, _, _ = compute.collect("Cu7", cell, x, bool(i), True)
            calls += cell.calls
        finally:
            compute.packing = prior
            cell.close()
        with np.load(inputs(tape, "Cu7", ARMS[0]), allow_pickle=False) as archive:
            seq = archive[t]
        # Save the changed bits, column by byte plane, without rounding.
        delta = mask(rows, seq)
        raw = delta.reshape(-1).view("u1").reshape(-1, 8).T.copy().tobytes()
        with lzma.open(out / (t + ".xor.xz"), "xb", preset=3) as f:
            f.write(raw)
        H = direct_matrix(direct, "Cu7", t)
        obs = compute.analyze("Cu7", x, bool(i), rows, ops, route, "orbit")
        report.append(
            dict(
                digest=compute.digest(rows),
                force=float(abs(seq - rows).max()),
                raw_error=float(abs(original(rows, ops, route) - H).max()),
                calls=cell.calls,
                **obs,
            )
        )
    save(
        out / "scores.json",
        dict(schedule=DIGEST, calls=calls, states=report, frequency_thz=compute.frequency(report)),
    )


def verify(folder, tape, reference, direct=None):
    data = read(folder / "scores.json")
    groups = read(HERE / "certificate/alternate.json")
    need(
        data["schedule"] == DIGEST
        and data["calls"] == sum(r["calls"] for r in data["states"]) == 716,
        "Invalid schedule count",
    )
    need(
        len(data["states"]) == 2 and data["frequency_thz"] == compute.frequency(data["states"]),
        "Different product",
    )
    for i, x in enumerate(positions("Cu7")):
        t = "xy"[i]
        rec = data["states"][i]
        with np.load(inputs(tape, "Cu7", ARMS[0]), allow_pickle=False) as f:
            seq = f[t]
        buf = np.frombuffer(lzma.decompress((folder / (t + ".xor.xz")).read_bytes()), dtype="u1")
        changed = buf.reshape(8, -1).T.copy().view("<u8").reshape(seq.shape)
        rows = mask(changed, seq).view("<f8")
        need(
            compute.digest(rows) == rec["digest"]
            and float(abs(seq - rows).max()) == rec["force"]
            and len(groups[t]) + 1 == rec["calls"],
            "Changed optimal tape",
        )
        ops, route, _ = geometry("Cu7", i, x)
        obs = compute.analyze("Cu7", x, bool(i), rows, ops, route, "orbit")
        need(abs(obs["log_positive"] - rec["log_positive"]) <= 1e-9, "Changed log")
        if direct:
            raw_err = float(abs(original(rows, ops, route) - direct_matrix(direct, "Cu7", t)).max())
            need(abs(raw_err - rec["raw_error"]) < 1e-13, "Changed optimal verification")
    rel = abs(data["frequency_thz"] / reference["thz"] - 1)
    log = max(
        abs(a["log_positive"] - b) for a, b in zip(data["states"], reference["logs"], strict=True)
    )
    ok = (
        rel <= 1e-7
        and log <= 1e-6
        and all(0 <= r["force"] <= 1e-8 and 0 <= r["raw_error"] <= 1e-5 for r in data["states"])
    )
    return dict(**data, relative=rel, log_abs=log, met=ok)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("tables", "trials", "direct", "output"):
        p.add_argument(name, type=Path)
    args = p.parse_args()
    witness(args.tables, args.trials, args.direct, args.output)
