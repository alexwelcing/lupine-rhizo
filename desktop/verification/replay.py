#!/usr/bin/env python3
"""Independent check of the fixed v1 reference study with optional Lean replay.

Only the published CSV and a study saved at default settings are inputs. The
Lean text contains integer literals and booleans obtained from the pinned CSV.
No text in a study file becomes executable input or a command line.
"""
from __future__ import annotations

import argparse
import csv
import hashlib
import io
import json
from pathlib import Path
import struct
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
CSV = HERE.parent / "research" / "halides.csv"
SOURCE = "89f8483b44ee3d34fb1d0eecf53efc71ad9bceff766646ff8fa8ba68dfce953e"
DOCUMENT = "d47ea7b627f93fefef32059c5d400afde2c387f11f2b64de99b14ba4b94af135"
GAPS = "61c30f7908af1404997063bf8bb7ef9e9b9c1f64bb76723da335d3f2a91e4fd7"
SCALE = 1 << 40
EXPECTED = (1238, 0, 174, 0, 963, 103, 7102164336, 1959760, 1, 0, 1)


def require(ok, what):
    if not ok:
        raise ValueError(what)


def ticks(x):
    numerator, denominator = x.as_integer_ratio()
    require(numerator >= 0 and SCALE % denominator == 0, "Outside the dyadic grid")
    return numerator * (SCALE // denominator)


def round32(n):
    """Nearest-even in units of 2^-40 eV for these positive normal magnitudes."""
    k = n.bit_length() - 24
    require(0 <= k <= 40, "Outside the proven exponent range")
    unit = 1 << k
    lower, rem = divmod(n, unit)
    carry = 2 * rem > unit or (2 * rem == unit and lower % 2)
    return (lower + int(carry)) * unit, k


def check(data):
    raw = CSV.read_bytes()
    require(hashlib.sha256(raw).hexdigest() == SOURCE, "Source CSV changed")
    doc = json.loads(data)
    require(doc["format"] == "dev.lupine.precision-study/v1", "Expected the halide study")
    require(doc["settings"] == {"order": "round_first", "offset_ev": 0, "tolerance_mev": 1.5}
            and doc["selected_frame"] == 1402, "Select Reset before saving the reference")
    require(doc["source"]["halides_csv_sha256"] == SOURCE, "Source identity")
    rows = []
    output = hashlib.sha256()
    records = csv.DictReader(io.StringIO(raw.decode("utf-8")))
    for s, m in zip(records, doc["measurements"], strict=True):
        ref, frame = int(s["reference_id"]), int(s["frame_id"])
        base_ev, frame_ev = float(s["base_ev"]), float(s["frame_ev"])
        keep = s["retained"] == "true"
        require(m["frame_id"] == frame and m["reference_id"] == ref
                and m["formula"] == s["formula"] and m["retained"] is keep
                and m["base_ev"] == base_ev and m["frame_ev"] == frame_ev, f"Pair {frame}")
        a, b = ticks(-base_ev), ticks(-frame_ev)
        first, ka = round32(a)
        second, kb = round32(b)
        reference = a - b
        early = first - second
        late, kd = round32(reference)
        ke = 0
        if early:
            value, ke = round32(early)
            require(value == early, f"Inexact subtraction at frame {frame}")
        rows.append((ref, frame, a, b, first, second, reference, early, late, ka, kb, kd, ke, keep))
        output.update(struct.pack("<dff", reference / SCALE, early / SCALE, late / SCALE))
        require(m["reference_gap_mev"] == 1000 * reference / SCALE
                and m["subtraction_of_rounded_values_exact"] is True, f"Reference at {frame}")
        for name, gap in [("round_first", early), ("subtract_first", late)]:
            require(m[name] == {"gap_mev": 1000 * gap / SCALE,
                                "error_mev": 1000 * (gap - reference) / SCALE},
                    f"{name} at frame {frame}")
    result = summary(rows)
    require(result == EXPECTED, f"Unexpected results {result}")
    require([r[1] for r in rows if not r[7]] == [24], "Unexpected lost gap")
    require(output.hexdigest() == doc["output_sha256"] == GAPS, "Packed results changed")
    require(hashlib.sha256(data).hexdigest() == DOCUMENT, "Reference document changed")
    return rows


def summary(rows):
    before = [abs(r[6] - r[7]) for r in rows]
    after = [abs(r[6] - r[8]) for r in rows]

    def over(n):
        return 2000 * n > 3 * SCALE

    return (len(rows), 0, sum(map(over, before)), sum(map(over, after)),
            sum(r[-1] for r in rows),
            sum(r[-1] and over(e) for r, e in zip(rows, before)),
            max(before), max(after), sum(r[7] == 0 for r in rows),
            sum(r[8] == 0 for r in rows),
            sum(r[7] == 0 and not over(e) for r, e in zip(rows, before)))


def literal(items):
    return "⟨" + ",".join(str(x).lower() for x in items) + "⟩"


def combine(parts):
    if len(parts) == 1:
        return parts[0]
    mid = len(parts) // 2
    return f"(plus {combine(parts[:mid])} {combine(parts[mid:])})"


def proof(rows):
    # Limit proof depth and keep each partial result independently checkable.
    text = [(HERE / "Precision.lean").read_text(encoding="utf-8"),
            "namespace OpenDistillationFactory.Precision",
            "set_option maxRecDepth 8192", "set_option maxHeartbeats 3000000"]
    parts = []
    for start in range(0, len(rows), 16):
        group = rows[start:start + 16]
        name = f"part{start}"
        parts.append(name)
        text += [f"def {name} : Count := total [" + ",\n".join(map(literal, group)) + "]",
                 f"theorem {name}_ok : {name} = {literal(summary(group))} := by decide"]
    text += [f"def replay : Count := {combine(parts)}",
             f"theorem checked : replay = {literal(EXPECTED)} := by", "  unfold replay"]
    for i in range(0, len(parts), 5):
        text.append("  rw [" + ", ".join(x + "_ok" for x in parts[i:i + 5]) + "]")
    text += ["  decide", "#print axioms checked", "end OpenDistillationFactory.Precision"]
    return "\n".join(text) + "\n"


def compile_proof(rows):
    with tempfile.TemporaryDirectory() as tmp:
        source = Path(tmp) / "Panel.lean"
        source.write_text(proof(rows), encoding="utf-8")
        run = subprocess.run(["lean", "-j", "1", str(source)], cwd=HERE,
                             text=True, encoding="utf-8", capture_output=True, timeout=480)
        output = run.stdout + run.stderr
        require(run.returncode == 0 and "sorry" not in output.lower()
                and "'OpenDistillationFactory.Precision.checked' does not depend on any axioms" in output,
                f"Lean check failed\n{output[-1500:]}")
        print("Lean checked the finite table and rounding decisions on encoded inputs.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("study", type=Path, help="Default reference saved by Lupine")
    parser.add_argument("--lean", action="store_true", help="Check the full table with Lean")
    args = parser.parse_args()
    with args.study.open("rb") as stream:
        data = stream.read(2**21 + 1)
    require(len(data) <= 2**21, "Unexpected study size")
    rows = check(data)
    print("1,238 pairs matched. Above 1.5 meV: 174 → 0. Nonzero gaps erased: 1 → 0.")
    print("Frame 24 was within tolerance even when its gap disappeared.")
    if args.lean:
        compile_proof(rows)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, TypeError, KeyError, OSError, subprocess.SubprocessError) as exc:
        raise SystemExit(f"Check failed: {exc}") from exc
