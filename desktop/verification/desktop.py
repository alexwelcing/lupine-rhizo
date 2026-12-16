#!/usr/bin/env python3
"""Exercise the compiled app, including its negative controls, without a display."""
from __future__ import annotations

import argparse
import csv
import hashlib
import io
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from replay import check, compile_proof, require
from browser import document as browser_document


def float32(x):
    return struct.unpack("<f", struct.pack("<f", x))[0]


def check_local(data):
    """Use Python struct for a separate replay, including nonpositive gaps."""
    doc = json.loads(data)
    require(doc["format"] == "dev.lupine.local-energies/v1" and "source" not in doc,
            "Wrong provenance")
    raw = doc["input_csv"].encode("utf-8")
    require(raw == (HERE.parent / "research" / "try.csv").read_bytes(), "CSV changed")
    require(hashlib.sha256(raw).hexdigest() == doc["csv_sha256"], "CSV hash")
    output = hashlib.sha256()
    pairs = csv.DictReader(io.StringIO(doc["input_csv"]))
    for i, (row, m) in enumerate(zip(pairs, doc["measurements"], strict=True), 1):
        a, b = float(row["frame_ev"]), float(row["base_ev"])
        ref = a - b
        early = float32(float32(a) - float32(b))
        late = float32(ref)
        output.update(struct.pack("<dff", ref, early, late))
        require(m["reference_gap_mev"] == 1000 * ref and m["row"] == i, "CSV row identity")
        for name, gap in [("round_first", early), ("subtract_first", late)]:
            require(m[name] == {"gap_mev": 1000 * gap, "error_mev": 1000 * (gap - ref)},
                    f"CSV {name} at row {i}")
    require(doc["pairs"] == 5 and doc["round_first"]["outside_tolerance"] == 3
            and doc["subtract_first"]["outside_tolerance"] == 1, "CSV inclusion rule")
    require(doc["erased_nonzero_gaps"] == {"round_first": 2, "subtract_first": 0},
            "A true zero must not count as erased")
    require(doc["measurements"][4]["subtract_first"]["error_mev"] == 3.90625,
            "The large-gap counterexample disappeared")
    require(output.hexdigest() == doc["output_sha256"], "CSV gap digest")


def exercise(binary, tmp):
    def app(*args, accept=True):
        env = {**os.environ, "HOME": str(tmp), "USERPROFILE": str(tmp),
               "XDG_CONFIG_HOME": str(tmp), "XDG_DATA_HOME": str(tmp), "XDG_CACHE_HOME": str(tmp)}
        result = subprocess.run([binary, *args], cwd=tmp, env=env, capture_output=True,
                                timeout=60, encoding="utf-8", errors="replace")
        require(result.returncode == (0 if accept else 1),
                f"Unexpected exit {result.returncode} for {args[0]}: {result.stderr}")
        return result.stdout if accept else result.stderr

    print(app("--self-test").strip())
    document = tmp / "reference study.json"
    app("--save-study", document)
    data = document.read_bytes()
    rows = check(data)
    app("--verify", document)
    app("--save-study", document, accept=False)
    require(document.read_bytes() == data, "A study was overwritten")
    altered = tmp / "changed.json"
    # Edit the label without disturbing the formatting or the measured numbers.
    changed = data.replace(b'"frame_id": 24,', b'"frame_id": 25,', 1)
    require(changed != data, "Missing mutation target")
    altered.write_bytes(changed)
    require("Replay mismatch" in app("--verify", altered, accept=False), "Edited identity accepted")
    local = tmp / "local study.json"
    sample = tmp / "example pairs.csv"
    app("--save-example", sample)
    app("--check-csv", sample)
    app("--import-csv", sample, local)
    check_local(local.read_bytes())
    html = browser_document(data, local.read_bytes())
    require(b"%%PAIRS%%" not in html and b"%%ICON%%" not in html
            and b'id="pairs"' in html, "Unfilled browser demo")
    app("--verify", local)
    changed = local.read_bytes().replace(b"3.90625", b"3.90624", 1)
    require(changed != local.read_bytes(), "Missing CSV mutation target")
    altered.write_bytes(changed)
    app("--verify", altered, accept=False)
    try:
        browser_document(data, changed)
    except ValueError:
        pass
    else:
        raise ValueError("Browser demo included a changed example")
    # Both precisions lose the unit in 2**64 - 1. Check the exported exactness
    # flag against integer subtraction even when the reported errors are zero.
    wide = tmp / "wide.csv"
    huge = 2**64
    pairs = [(1, huge), (huge, 1), (-1, huge), (0, huge), (1, 2**24), (1, 2**25)]
    wide.write_text("base_ev,frame_ev\n" + "".join(f"{a},{b}\n" for a, b in pairs),
                    encoding="ascii")
    wide_result = tmp / "wide.json"
    app("--import-csv", wide, wide_result)
    app("--verify", wide_result)
    study = json.loads(wide_result.read_bytes())
    for pair, row in zip(pairs, study["measurements"], strict=True):
        a, b = pair
        expected = b - a
        require(row["subtraction_of_rounded_values_exact"] == (float32(expected) == expected),
                "Exactness compared only against a rounded binary64 reference")
    require(study["exact_subtractions_of_rounded_totals"] == 2, "Wide total count")
    require(study["measurements"][0]["round_first"]["error_mev"] == 0,
            "Missing false-agreement control")
    broken = tmp / "malformed.csv"
    broken.write_text("base_ev,frame_ev\n1,NaN\n", encoding="utf-8")
    rejected = tmp / "refused.json"
    app("--import-csv", broken, rejected, accept=False)
    require(not rejected.exists(), "Failed import left a misleading study")

    # Exercise offline durable run verification, local A.bin/B.bin replay extraction, and tamper refusal.
    import base64
    durable_doc = tmp / "recovered-run.lupine.json"
    app("--save-durable-run", durable_doc)
    app("--save-durable-run", durable_doc, accept=False)
    part_a_bin = tmp / "A.bin"
    part_b_bin = tmp / "B.bin"
    durable_summary = app("--verify-durable-run", durable_doc, part_a_bin, part_b_bin)
    require("pipeline_check" in durable_summary and "outside_mlip_release_gate=true" in durable_summary,
            "Durable run summary missing pipeline_check gate boundary")
    require(part_a_bin.stat().st_size == 9904 and part_b_bin.stat().st_size == 9904,
            "Unexpected local replay part byte size")
    require(hashlib.sha256(part_a_bin.read_bytes()).hexdigest()
            == "730b5bee4715394a98ac244e8a50e66abd06ff0dbeee7f4b76fe2087763bf2cf",
            "Part A local replay digest mismatch")
    require(hashlib.sha256(part_b_bin.read_bytes()).hexdigest()
            == "eaad52b1253a65a5fceae73e9e926175f19cc0d37f5d055400ede2a9ec392e47",
            "Part B local replay digest mismatch")
    require(hashlib.sha256(part_a_bin.read_bytes() + part_b_bin.read_bytes()).hexdigest()
            == "61c30f7908af1404997063bf8bb7ef9e9b9c1f64bb76723da335d3f2a91e4fd7",
            "Combined local replay digest mismatch")

    bundle = json.loads(durable_doc.read_bytes())
    spoof_gate = json.loads(durable_doc.read_bytes())
    spoof_gate["outside_mlip_release_gate"] = False
    tampered_run = tmp / "tampered-run.lupine.json"
    tampered_run.write_text(json.dumps(spoof_gate), encoding="utf-8")
    app("--verify-durable-run", tampered_run, accept=False)

    flipped_bundle = json.loads(json.dumps(bundle))
    raw_b = bytearray(base64.b64decode(flipped_bundle["parts"][1]["verified_bytes_base64"]))
    raw_b[8] ^= 0x01
    flipped_bundle["parts"][1]["output_sha256"] = hashlib.sha256(bytes(raw_b)).hexdigest()
    flipped_bundle["parts"][1]["verified_bytes_base64"] = base64.b64encode(bytes(raw_b)).decode("ascii")
    tampered_run.write_text(json.dumps(flipped_bundle), encoding="utf-8")
    app("--verify-durable-run", tampered_run, accept=False)

    print("Reference, CSV and durable run replays matched. Edited studies, tampered runs, nonfinite input and overwrite refused.")
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, help="Trusted desktop binary, defaults to a release build")
    parser.add_argument("--lean", action="store_true", help="Check encoded reference arithmetic in Lean")
    args = parser.parse_args()
    if args.binary:
        binary = args.binary.resolve(strict=True)
    else:
        root = HERE.parent
        meta = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--no-deps", "--locked", "--format-version", "1"], cwd=root))
        binary = Path(meta["target_directory"]) / "release" / ("lupine.exe" if os.name == "nt" else "lupine")
    with tempfile.TemporaryDirectory(prefix="lupine-check-") as home:
        rows = exercise(binary, Path(home))
    if args.lean:
        compile_proof(rows)


if __name__ == "__main__":
    main()
