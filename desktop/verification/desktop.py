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

    # Exercise generalized scientific simulation batch (<dddd) and partner on-site summary bundles + negative controls.
    sim_csv = (
        "config_id,mass_ev_fs2_per_ang2,r0_angstrom,v0_angstrom_per_fs,dt_fs,steps,epsilon_ev,sigma_angstrom\n"
        "ar-1,103.64269,3.82,0.0005,0.5,80,0.0103,3.405\n"
        "kr-1,217.12,4.05,-0.0003,0.5,80,0.0140,3.633\n"
    ).encode("utf-8")

    def sim_row_bytes(mass, r, v, dt, steps, eps, sig):
        four_eps = eps * 4.0
        tf_eps = eps * 24.0
        hdt = dt * 0.5
        hm = mass * 0.5
        u0 = sig / r
        u6 = (u0 * u0) * (u0 * u0) * (u0 * u0)
        u12 = u6 * u6
        e0 = four_eps * (u12 - u6) + (hm * (v * v))
        acc = ((tf_eps * ((u12 * 2.0) - u6)) / r) / mass
        for _ in range(steps):
            vh = v + (hdt * acc)
            r = r + (dt * vh)
            u = sig / r
            u6 = (u * u) * (u * u) * (u * u)
            u12 = u6 * u6
            acc = ((tf_eps * ((u12 * 2.0) - u6)) / r) / mass
            v = vh + (hdt * acc)
        uf = sig / r
        u6f = (uf * uf) * (uf * uf) * (uf * uf)
        u12f = u6f * u6f
        ef = four_eps * (u12f - u6f) + (hm * (v * v))
        return struct.pack("<dddd", r, v, e0, ef - e0)

    s0 = sim_row_bytes(103.64269, 3.82, 0.0005, 0.5, 80, 0.0103, 3.405)
    s1 = sim_row_bytes(217.12, 4.05, -0.0003, 0.5, 80, 0.0140, 3.633)
    sim_bundle = json.loads(json.dumps(bundle))
    sim_bundle["category"] = "scientific_batch"
    sim_bundle["outside_mlip_release_gate"] = False
    sim_bundle["run"]["task_id"] = "bounded-simulation-batch@v1"
    sim_bundle["run"]["entrypoint"] = "lupine.batches.radial_pair_dynamics_v1"
    sim_bundle["run"]["input_sha256"] = hashlib.sha256(sim_csv).hexdigest()
    sim_bundle["run"]["verified_input_base64"] = base64.b64encode(sim_csv).decode("ascii")
    sim_bundle["run"]["combined_byte_length"] = 64
    sim_bundle["run"]["combined_sha256"] = hashlib.sha256(s0 + s1).hexdigest()
    for idx, sb in enumerate([s0, s1]):
        sim_bundle["parts"][idx]["start_row"] = idx
        sim_bundle["parts"][idx]["end_row"] = idx + 1
        sim_bundle["parts"][idx]["expected_bytes"] = 32
        sim_bundle["parts"][idx]["input_sha256"] = sim_bundle["run"]["input_sha256"]
        sim_bundle["parts"][idx]["byte_length"] = 32
        sim_bundle["parts"][idx]["output_sha256"] = hashlib.sha256(sb).hexdigest()
        sim_bundle["parts"][idx]["verified_bytes_base64"] = base64.b64encode(sb).decode("ascii")
    sim_doc = tmp / "sim-batch.lupine.json"
    sim_doc.write_text(json.dumps(sim_bundle), encoding="utf-8")
    sim_out = app("--verify-durable-run", sim_doc)
    require("scientific_batch" in sim_out and "outside_mlip_release_gate=false" in sim_out,
            "Simulation batch durable summary mismatch")

    h1 = hashlib.sha256(b"Fe 0 0 0\nO 1.98 0 0\n").hexdigest()
    h2 = hashlib.sha256(b"Ni 0 0 0\nO 2.08 0 0\n").hexdigest()
    p_manifest = json.dumps({
        "schema": "dev.lupine.partner-eval-manifest/v1",
        "study_id": "partner-check",
        "policy_id": "sel-v1",
        "act_threshold": 0.4,
        "abstain_threshold": 0.7,
        "records": [
            {"record_id": "c1", "domain": "e", "parent_family_id": "f1", "raw_coordinates_sha256": h1},
            {"record_id": "c2", "domain": "m", "parent_family_id": "f2", "raw_coordinates_sha256": h2},
        ],
    }).encode("utf-8")
    pa = (json.dumps({
        "schema": "dev.lupine.partner-part-summary/v1",
        "part_id": "A", "start_row": 0, "end_row": 1, "evaluated_records": 1,
        "raw_coordinates_retained_on_site": True,
        "verified_coordinates_commitment_sha256": hashlib.sha256(h1.encode()).hexdigest(),
        "counts": {"keep_baseline": 0, "intervene": 1, "abstain": 0, "harmful_interventions": 0, "ambiguous_resolved_or_abstained": 1},
        "metrics": {"baseline_total_loss": 0.8, "policy_total_loss": 0.1, "mean_baseline_loss": 0.8, "mean_policy_loss": 0.1},
    }) + "\n").encode("utf-8")
    pb = (json.dumps({
        "schema": "dev.lupine.partner-part-summary/v1",
        "part_id": "B", "start_row": 1, "end_row": 2, "evaluated_records": 1,
        "raw_coordinates_retained_on_site": True,
        "verified_coordinates_commitment_sha256": hashlib.sha256(h2.encode()).hexdigest(),
        "counts": {"keep_baseline": 0, "intervene": 0, "abstain": 1, "harmful_interventions": 0, "ambiguous_resolved_or_abstained": 1},
        "metrics": {"baseline_total_loss": 1.0, "policy_total_loss": 0.0, "mean_baseline_loss": 1.0, "mean_policy_loss": 0.0},
    }) + "\n").encode("utf-8")
    p_bundle = json.loads(json.dumps(sim_bundle))
    p_bundle["category"] = "partner_on_site_summary"
    p_bundle["run"]["task_id"] = "partner-summary-evaluation@v1"
    p_bundle["run"]["entrypoint"] = "lupine.partner.on_site_summary_v1"
    p_bundle["run"]["input_sha256"] = hashlib.sha256(p_manifest).hexdigest()
    p_bundle["run"]["verified_input_base64"] = base64.b64encode(p_manifest).decode("ascii")
    p_bundle["run"]["combined_byte_length"] = len(pa) + len(pb)
    p_bundle["run"]["combined_sha256"] = hashlib.sha256(pa + pb).hexdigest()
    for idx, pbytes in enumerate([pa, pb]):
        p_bundle["parts"][idx]["expected_bytes"] = 0
        p_bundle["parts"][idx]["input_sha256"] = p_bundle["run"]["input_sha256"]
        p_bundle["parts"][idx]["byte_length"] = len(pbytes)
        p_bundle["parts"][idx]["output_sha256"] = hashlib.sha256(pbytes).hexdigest()
        p_bundle["parts"][idx]["verified_bytes_base64"] = base64.b64encode(pbytes).decode("ascii")
    p_doc = tmp / "partner-summary.lupine.json"
    p_doc.write_text(json.dumps(p_bundle), encoding="utf-8")
    p_out = app("--verify-durable-run", p_doc)
    require("partner_on_site_summary" in p_out, "Partner summary durable check failed")

    # Exercise standalone lupine-lab experiment receipt verification + forged promotion refusal.
    exp_receipt = {
        "schema": "dev.lupine.experiment-receipt/v1",
        "generated_utc": "2026-12-16T00:00:00Z",
        "domains": {
            "electronic_state": {
                "lean_ledger": {
                    "domain": "electronic_state",
                    "total_cases": 40,
                    "abstained_cases": 4,
                    "admissible_cases": 36,
                    "budget_cap": 12,
                    "purchased_cases": 10,
                    "unpurchased_cases": 26,
                    "total_disagreements": 9,
                    "caught_disagreements": 8,
                    "missed_disagreements": 1,
                    "harmful_interventions": 0,
                    "helpful_gain_ppm": 850000,
                    "harmful_loss_ppm": 0,
                    "net_saving_ppm": 850000,
                    "ci_low_vs_scale_ppm": 120000,
                    "ci_low_vs_nearest_ppm": 95000,
                    "ci_low_vs_uniform_ppm": 140000,
                    "min_control_harm": 2,
                    "leave_one_out_min_gain_ppm": 45000,
                    "promoted": True,
                }
            }
        },
    }
    rcpt_doc = tmp / "experiment-receipt.json"
    rcpt_doc.write_text(json.dumps(exp_receipt), encoding="utf-8")
    rcpt_out = app("--verify-receipt", rcpt_doc)
    require("1/1 promoted" in rcpt_out, "Experiment receipt check failed")
    bad_rcpt = json.loads(json.dumps(exp_receipt))
    bad_rcpt["domains"]["electronic_state"]["lean_ledger"]["ci_low_vs_nearest_ppm"] = -500
    bad_rcpt_doc = tmp / "bad-receipt.json"
    bad_rcpt_doc.write_text(json.dumps(bad_rcpt), encoding="utf-8")
    app("--verify-receipt", bad_rcpt_doc, accept=False)

    # Exercise bundled 3-domain ambiguity campaign master receipt + forged promotion negative control.
    bundled_3domain_rcpt = HERE.parent / "research" / "ambiguity_campaign_3domain_receipt.json"
    amb_out = app("--verify-receipt", bundled_3domain_rcpt)
    require("3 domains, 0/3 promoted, 547 held-out cases" in amb_out,
            "Bundled 3-domain ambiguity campaign receipt verification mismatch")
    forged_amb = json.loads(bundled_3domain_rcpt.read_bytes())
    forged_amb["domains"]["domain2_elastic"]["promoted"] = True
    forged_amb_doc = tmp / "forged-ambiguity-receipt.json"
    forged_amb_doc.write_text(json.dumps(forged_amb), encoding="utf-8")
    app("--verify-receipt", forged_amb_doc, accept=False)

    # Exercise Partner Lab elastic error-geometry CSV template, import, offline study replay, and tamper refusal.
    geom_tpl = tmp / "lab-elastic.csv"
    geom_study = tmp / "lab-geometry.lupine.json"
    app("--save-geometry-template", geom_tpl)
    app("--save-geometry-template", geom_tpl, accept=False)
    geom_check = app("--check-csv", geom_tpl)
    require("12 cubic elastic predictions across 3 phases (11/12 Born-stable, 1 Born-refused" in geom_check,
            "Partner lab elastic geometry CSV check mismatch")
    app("--import-csv", geom_tpl, geom_study)
    geom_verified = app("--verify", geom_study)
    require("Recomputed 12 cubic elastic cells across 3 phases" in geom_verified,
            "Saved error-geometry study verification mismatch")
    tampered_geom = tmp / "tampered-geometry.lupine.json"
    tampered_geom.write_bytes(geom_study.read_bytes().replace(b'"born_stable_cells": 11', b'"born_stable_cells": 12', 1))
    app("--verify", tampered_geom, accept=False)

    # Exercise 6x6 Kelvin anisotropic non-cubic crystal (Ti HCP, ZrO2 tetragonal, LiFePO4 orthorhombic) CSV & tamper refusal.
    kelvin_tpl = tmp / "lab-kelvin-6x6.csv"
    kelvin_study = tmp / "lab-kelvin-geometry.lupine.json"
    app("--save-kelvin-template", kelvin_tpl)
    app("--save-kelvin-template", kelvin_tpl, accept=False)
    kelvin_check = app("--check-csv", kelvin_tpl)
    require("12 6x6 Kelvin anisotropic elastic predictions across 3 phases (11/12 Born-stable, 1 Born-refused" in kelvin_check,
            "Partner lab 6x6 Kelvin geometry CSV check mismatch")
    app("--import-csv", kelvin_tpl, kelvin_study)
    kelvin_verified = app("--verify", kelvin_study)
    require("Recomputed 12 6x6 Kelvin anisotropic elastic cells across 3 phases" in kelvin_verified,
            "Saved 6x6 Kelvin error-geometry study verification mismatch")
    tampered_kelvin = tmp / "tampered-kelvin.lupine.json"
    tampered_kelvin.write_bytes(kelvin_study.read_bytes().replace(b'"born_stable_cells": 11', b'"born_stable_cells": 12', 1))
    app("--verify", tampered_kelvin, accept=False)

    # Exercise Simulator Plugin side-by-side comparisons (TorchSim A100 + LAMMPS) and tamper/coordinate-leak refusal.
    ts_comp = tmp / "torchsim-cantor.lupine.json"
    lmp_comp = tmp / "lammps-cascade.lupine.json"
    app("--save-simulator-comparison", "torchsim", ts_comp)
    app("--save-simulator-comparison", "torchsim", ts_comp, accept=False)
    app("--save-simulator-comparison", "lammps", lmp_comp)
    ts_ver = app("--verify", ts_comp)
    lmp_ver = app("--verify", lmp_comp)
    require("torchsim, 143 atoms" in ts_ver and "0 raw coordinates" in ts_ver,
            "TorchSim A100 comparison verification mismatch")
    require("lammps, 256 atoms" in lmp_ver and "0 raw coordinates" in lmp_ver,
            "LAMMPS comparison verification mismatch")

    leaked_sim = json.loads(ts_comp.read_bytes())
    leaked_sim["positions"] = [[0.0, 0.0, 0.0]]
    tampered_sim = tmp / "tampered-sim.lupine.json"
    tampered_sim.write_text(json.dumps(leaked_sim), encoding="utf-8")
    app("--verify", tampered_sim, accept=False)

    mismatch_init = json.loads(lmp_comp.read_bytes())
    mismatch_init["active_run"]["frames"][0]["structure_commitment_sha256"] = "f" * 64
    tampered_sim.write_text(json.dumps(mismatch_init), encoding="utf-8")
    app("--verify", tampered_sim, accept=False)

    # Exercise fail-closed runtime ptx_sha256 attestation refusal (forged verified_tensorlean_ptx + refuted counterexample PTX).
    forged_ptx_doc = json.loads(ts_comp.read_bytes())
    forged_ptx_doc["ptx_attestation_kind"] = "verified_tensorlean_ptx"
    forged_ptx_doc["executed_ptx_sha256"] = "deadbeef" * 8
    forged_ptx_sim = tmp / "forged-ptx-sim.lupine.json"
    forged_ptx_sim.write_text(json.dumps(forged_ptx_doc), encoding="utf-8")
    app("--verify", forged_ptx_sim, accept=False)

    refuted_ptx_bundle = json.loads(json.dumps(sim_bundle))
    refuted_ptx_bundle["attempts"][0]["device"]["ptx_sha256"] = (
        "1e29247ffb58d1fd9e474db3df3e2882ebd691af9f8f43b9b977bc071203600f"
    )
    refuted_ptx_run = tmp / "refuted-ptx-run.lupine.json"
    refuted_ptx_run.write_text(json.dumps(refuted_ptx_bundle), encoding="utf-8")
    app("--verify-durable-run", refuted_ptx_run, accept=False)

    # Exercise pure-Rust Bring-Your-Own-Experiment (.extxyz -> coordinate-free .lupine.json + LPT2 .lptraj + LPT2 re-qualification).
    byo_extxyz = tmp / "fe_cr_ni_vacancy_hop_lab.extxyz"
    byo_receipt = tmp / "fe_cr_ni_vacancy_hop_lab.lupine.json"
    byo_lptraj = tmp / "fe_cr_ni_vacancy_hop_lab.lptraj"
    app("--save-sample-trajectory", byo_extxyz)
    app("--save-sample-trajectory", byo_extxyz, accept=False)
    byo_out = app("--qualify", byo_extxyz, byo_receipt, byo_lptraj)
    require("Extended XYZ (.extxyz), 24 atoms, Fe14Cr5Ni5" in byo_out and "0 raw coordinates" in byo_out,
            "BYOE .extxyz qualification summary mismatch")
    byo_ver = app("--verify", byo_receipt)
    require("24 atoms" in byo_ver and "0 raw coordinates" in byo_ver,
            "BYOE .lupine.json receipt verification failed")
    lpt_raw = byo_lptraj.read_bytes()
    require(len(lpt_raw) >= 64 and lpt_raw[:4] == b"LPT2" and len(lpt_raw) % 4 == 0,
            "BYOE LPT2 .lptraj binary header or 4-byte alignment invalid")
    requal_receipt = tmp / "requalified_from_lpt2.lupine.json"
    requal_lptraj = tmp / "requalified_from_lpt2.lptraj"
    requal_out = app("--qualify", byo_lptraj, requal_receipt, requal_lptraj)
    require("24 atoms" in requal_out and "0 raw coordinates" in requal_out,
            "BYOE LPT2 .lptraj re-qualification summary mismatch")
    app("--verify", requal_receipt)

    print("Reference, CSV, partner-lab cubic & 6x6 Kelvin error geometry, simulator plugin (TorchSim + LAMMPS + pure-Rust LPT2 BYOE + runtime PTX attestation), durable run (halide, simulation batch, partner summary) and 3-domain ambiguity receipt replays matched. Edited studies, tampered runs, forged/refuted PTX digests, coordinate leaks, nonfinite input and overwrite refused.")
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
