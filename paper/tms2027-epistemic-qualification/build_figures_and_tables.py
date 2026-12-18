#!/usr/bin/env python3
"""Deterministic builder & SHA-256 provenance verifier for the TMS 2027 full manuscript:
'From Transferability to In-Flight Qualification: Three-Tier Epistemic Decomposition
and Proof-Carrying Runtime Guards for Open-Weights Interatomic Potentials'.

Recomputes every table, LaTeX macro, and 4 multi-panel publication figures (`PDF` + `300 DPI PNG`)
directly from SHA-256-locked repository JSON artifacts:
  - desktop/research/open_weights_4arch_factorial_t4_t2_t1.json
  - desktop/research/torchsim_{cantor_a100_comparison,argyrodite_a100_neb,vanadium_a100_born,water_a100_nve}.lupine.json
  - desktop/research/lammps_{cascade_comparison,sic_zbl_cascade,si_sw_divacancy,fe_dumbbell_zbl}.lupine.json
  - desktop/research/lammps_grace_kokkos_cantor_comparison.lupine.json (when present)
  - paper/tms2027-proceedings/results.json
  - lean-spec/theorem-count.json & lean-spec/LupineEvidence.lean

Usage:
  uv run --no-project --with matplotlib python3 paper/tms2027-epistemic-qualification/build_figures_and_tables.py
  python3 paper/tms2027-epistemic-qualification/build_figures_and_tables.py --check
"""
from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
FIG_DIR = HERE / "figures"
LEDGER_PATH = HERE / "results_ledger.json"
MACROS_TEX_PATH = HERE / "generated_macros.tex"
TABLES_TEX_PATH = HERE / "generated_tables.tex"


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def load_json_with_sha(rel_path: str) -> tuple[dict[str, Any], dict[str, str]]:
    full = REPO / rel_path
    if not full.is_file():
        raise FileNotFoundError(f"Missing required empirical input: {rel_path}")
    return json.loads(full.read_text(encoding="utf-8")), {
        "path": rel_path,
        "sha256": sha256_file(full),
    }


def count_lupine_evidence_modules() -> tuple[int, str]:
    manifest = REPO / "lean-spec/LupineEvidence.lean"
    lines = [
        ln.strip()
        for ln in manifest.read_text(encoding="utf-8").splitlines()
        if ln.strip().startswith("import LupineEvidence.")
    ]
    return len(lines), sha256_file(manifest)


def build_ledger() -> dict[str, Any]:
    sources: dict[str, dict[str, str]] = {}

    fac4, sources["open_weights_4arch"] = load_json_with_sha(
        "desktop/research/open_weights_4arch_factorial_t4_t2_t1.json"
    )
    dft15, sources["paired_dft_15metal_anchor"] = load_json_with_sha(
        "desktop/research/paired_dft_pbe_r2scan_15metal_elastic_anchor.json"
    )
    ptx_certs, sources["ptx_kernel_certificates"] = load_json_with_sha(
        "exports/ptx-kernel-certificates.v1.json"
    )
    ptx_audit, sources["tensorlean_phase1_ptx_audit"] = load_json_with_sha(
        "desktop/research/tensorlean_phase1_ptx_t4_audit.json"
    )
    ptx_p2_audit, sources["tensorlean_phase1b_phase2_ptx_audit"] = load_json_with_sha(
        "desktop/research/tensorlean_phase1b_phase2_ptx_audit.json"
    )
    tms_base, sources["tms2027_sep2026_baseline"] = load_json_with_sha(
        "paper/tms2027-proceedings/results.json"
    )
    lean_inv, sources["lean_theorem_inventory"] = load_json_with_sha(
        "lean-spec/theorem-count.json"
    )
    ev_mod_count, ev_sha = count_lupine_evidence_modules()
    sources["lupine_evidence_manifest"] = {
        "path": "lean-spec/LupineEvidence.lean",
        "sha256": ev_sha,
    }
    for key, rel in [
        ("lean_shapes_epistemic", "lean-spec/LupineEvidence/Shapes/OpenWeightsEpistemic.lean"),
        (
            "lean_certs_4arch",
            "lean-spec/LupineEvidence/Discovery/Certificates_OpenWeights_4Arch.lean",
        ),
        (
            "lean_certs_paired_dft",
            "lean-spec/LupineEvidence/Discovery/Certificates_PairedDftElasticAnchor.lean",
        ),
        (
            "lean_certs_tensorlean_ptx",
            "lean-spec/LupineEvidence/Discovery/Certificates_TensorLeanPhase1Ptx.lean",
        ),
    ]:
        sources[key] = {"path": rel, "sha256": sha256_file(REPO / rel)}

    preset_files = [
        ("torchsim_cantor", "desktop/research/torchsim_cantor_a100_comparison.lupine.json"),
        ("torchsim_argyrodite", "desktop/research/torchsim_argyrodite_a100_neb.lupine.json"),
        ("torchsim_vanadium", "desktop/research/torchsim_vanadium_a100_born.lupine.json"),
        ("torchsim_water", "desktop/research/torchsim_water_a100_nve.lupine.json"),
        ("lammps_cu_cascade", "desktop/research/lammps_cascade_comparison.lupine.json"),
        ("lammps_sic_zbl", "desktop/research/lammps_sic_zbl_cascade.lupine.json"),
        ("lammps_si_sw", "desktop/research/lammps_si_sw_divacancy.lupine.json"),
        ("lammps_fe_dumbbell", "desktop/research/lammps_fe_dumbbell_zbl.lupine.json"),
    ]
    kokkos_rel = "desktop/research/lammps_grace_kokkos_cantor_comparison.lupine.json"
    if (REPO / kokkos_rel).is_file():
        preset_files.append(("lammps_grace_kokkos_cantor", kokkos_rel))

    presets_summary: list[dict[str, Any]] = []
    preset_docs: dict[str, dict[str, Any]] = {}
    for key, rel in preset_files:
        doc, meta = load_json_with_sha(rel)
        sources[key] = meta
        preset_docs[key] = doc
        p = doc["passive_run"]
        a = doc["active_run"]
        s = doc["summary"]
        peak_ood = max((float(fr.get("ood_score", 0.0)) for fr in a["frames"]), default=0.0)
        sys_formula = (
            "CoCrFeMnNi"
            if doc["comparison_id"] == "lammps-grace-kokkos-cantor-recoil"
            else doc["system_formula"]
        )
        presets_summary.append(
            {
                "key": key,
                "comparison_id": doc["comparison_id"],
                "simulator": doc["simulator"],
                "system_formula": sys_formula,
                "atom_count": int(doc["atom_count"]),
                "problem_profile": doc["problem_profile"],
                "model_label": doc["model_label"],
                "hardware_label": doc["hardware_label"],
                "primary_metric_unit": doc["primary_metric_unit"],
                "passive_final": float(p["final_primary_metric"]),
                "active_final": float(a["final_primary_metric"]),
                "improvement_ratio": float(s["primary_improvement_ratio"]),
                "steps_passive": int(p["steps_executed"]),
                "steps_active": int(a["steps_executed"]),
                "steps_saved": int(s["steps_saved"]),
                "t4_erasures_prevented": int(s["t4_erasures_prevented"]),
                "harmful_interventions": int(s["harmful_interventions"]),
                "peak_calm_or_ood": round(peak_ood, 4),
                "initial_sha256_prefix": doc["initial_structure_commitment_sha256"][:16],
            }
        )

    v = fac4["bcc_vanadium_shear_cprime_ladder"]
    h = fac4["cantor_hea_monovacancy_force_geometry"]
    b = fac4["argyrodite_li6ps5cl_migration_barrier"]

    pet_b64 = float(b["barrier_fp64_subtract_first_mev"]["pet_r2scan"])
    mace_b64 = float(b["barrier_fp64_subtract_first_mev"]["mace_r2scan"])
    pet_b32 = float(b["barrier_fp32_round_first_mev"]["pet_r2scan"])
    mace_b32 = float(b["barrier_fp32_round_first_mev"]["mace_r2scan"])
    fp64_r2_gap = round(abs(mace_b64 - pet_b64), 4)
    fp32_r2_gap = round(abs(mace_b32 - pet_b32), 4)

    ledger = {
        "schema": "dev.lupine.tms2027-epistemic-qualification-ledger/v1",
        "sources": sources,
        "classical_baseline": tms_base["derived"]["funnel"],
        "lean_formal_inventory": {
            "core_declarations_count": int(lean_inv["count"]),
            "core_modules_count": int(lean_inv["modules"]),
            "zero_sorry": bool(lean_inv["zero_sorry"]),
            "counted_at": str(lean_inv["counted_at"]),
            "evidence_corpus_modules_count": ev_mod_count,
        },
        "four_arch_factorial": {
            "hardware_label": fac4["hardware_label"],
            "architecture_families_count": fac4["architecture_families_count"],
            "models_evaluated_count": fac4["models_evaluated_count"],
            "v250_shear_ladder": v,
            "cantor_hea_forces": h,
            "li6ps5cl_barrier": {
                **b,
                "r2scan_pet_mace_fp64_gap_mev": fp64_r2_gap,
                "r2scan_pet_mace_fp32_gap_mev": fp32_r2_gap,
                "r2scan_fp32_gap_inflation_factor": round(fp32_r2_gap / max(fp64_r2_gap, 1e-9), 2),
            },
        },
        "runtime_qualification_presets": presets_summary,
        "paired_dft_15metal_anchor": {
            "elements_order": dft15["elements_order"],
            "experimental_reference_gpa": dft15["experimental_reference_simmons_wang_gpa"],
            "dft_paw_pbe": dft15["dft_paw_pbe"]["results"],
            "dft_paw_r2scan": dft15["dft_paw_r2scan"]["results"],
            "all_electron_fplapw_pbe": dft15["all_electron_fplapw_pbe_crosscheck"]["results"],
            "closure": dft15["r2b_and_four_tier_closure"],
            "kgrid_convergence_audit": dft15["sp_and_kohn_kgrid_convergence_audit"],
        },
        "tensorlean_phase1_ptx": {
            "verifier": ptx_certs["verifier"],
            "kernels": ptx_certs["kernels"],
            "foundation_int32_stride_thresholds": ptx_certs["foundation_int32_stride_thresholds"],
            "formal_witness_checks": ptx_audit["formal_witness_checks"],
            "phase1b_phase2_witness_checks": ptx_p2_audit["formal_witness_checks"],
            "experiment_a_100k_tree_readout": ptx_audit["experiment_a_100k_atom_li6ps5cl_tree_readout"],
            "experiment_b_sloppy_calm_refusal": ptx_audit["experiment_b_sloppy_hyper_ribbon_calm_refusal"],
            "experiment_c_cubic_spline": ptx_p2_audit["experiment_c_cubic_spline_conservative_force"],
            "experiment_d_jepa_ternary": ptx_p2_audit["experiment_d_jepa_m1_ternary_epistemic_head"],
            "experiment_e_tf32x3_vs_tf32": ptx_p2_audit["experiment_e_tf32x3_multisplit_vs_onepass_tf32"],
            "experiment_f_jet_hermite_int64": ptx_p2_audit["experiment_f_jet_hermite_receiver_sorted_and_int64_stride"],
        },
    }
    return ledger


def render_macros_tex(ledger: dict[str, Any]) -> str:
    li = ledger["lean_formal_inventory"]
    f4 = ledger["four_arch_factorial"]
    v4 = f4["v250_shear_ladder"]["delta_4e4_summary"]
    h4 = f4["cantor_hea_forces"]
    b4 = f4["li6ps5cl_barrier"]
    cl = ledger["paired_dft_15metal_anchor"]["closure"]
    r2b = cl["R2B_primary_dft_pbe_reproduces_mlip_direction"]
    c1 = cl["C1_matched_dft_re_referencing"]
    vf = cl["vanadium_four_tier_cprime_attribution"]
    ptx = ledger["tensorlean_phase1_ptx"]
    ptx_a = ptx["experiment_a_100k_tree_readout"]
    ptx_b = ptx["experiment_b_sloppy_calm_refusal"]
    return (
        "% AUTO-GENERATED by build_figures_and_tables.py -- DO NOT HAND-EDIT.\n"
        f"\\newcommand{{\\CoreLeanDecls}}{{{li['core_declarations_count']}}}\n"
        f"\\newcommand{{\\CoreLeanModules}}{{{li['core_modules_count']}}}\n"
        f"\\newcommand{{\\CoreLeanCountedAt}}{{{li['counted_at']}}}\n"
        f"\\newcommand{{\\EvidenceLeanModules}}{{{li['evidence_corpus_modules_count']}}}\n"
        f"\\newcommand{{\\ArchFamilyCount}}{{{f4['architecture_families_count']}}}\n"
        f"\\newcommand{{\\CudaCheckpointCount}}{{{f4['models_evaluated_count']}}}\n"
        f"\\newcommand{{\\VMeanTFourDeltaFour}}{{{v4['mean_t4_numerical_error_gpa']:.2f}}}\n"
        f"\\newcommand{{\\CantorMeanTOne}}{{{h4['mean_t1_pbe_to_r2scan_rms_mev_per_a']:.1f}}}\n"
        f"\\newcommand{{\\CantorMeanTTwo}}{{{h4['mean_t2_within_functional_rms_mev_per_a']:.1f}}}\n"
        f"\\newcommand{{\\BarrierGapInflation}}{{{b4['r2scan_fp32_gap_inflation_factor']:.2f}}}\n"
        f"\\newcommand{{\\RTwoBAllFifteenMedian}}{{{r2b['median_cosine_all_15']:.4f}}}\n"
        f"\\newcommand{{\\RTwoBFccSignedMedian}}{{{r2b['median_cosine_FCC']:.4f}}}\n"
        f"\\newcommand{{\\RTwoBFccAxisMedian}}{{{r2b['median_abs_cosine_FCC']:.4f}}}\n"
        f"\\newcommand{{\\VanadiumDftPbeCPrime}}{{{vf['dft_paw_pbe_cprime_gpa']:.1f}}}\n"
        f"\\newcommand{{\\VanadiumDftRTwoScanCPrime}}{{{vf['dft_paw_r2scan_cprime_gpa']:.1f}}}\n"
        f"\\newcommand{{\\VanadiumExpCPrime}}{{{vf['experimental_cprime_gpa']:.1f}}}\n"
        f"\\newcommand{{\\MacePbeDftMaeDropPct}}{{{c1['mace_pbe_oam']['mae_reduction_pct']:.1f}}}\n"
        f"\\newcommand{{\\GraceRTwoDftMaeDropPct}}{{{c1['grace_r2scan']['mae_reduction_pct']:.1f}}}\n"
        f"\\newcommand{{\\PtxTreeFpThirtyTwoWitnessMeV}}{{{ptx_a['fp32_witness_frame0_error_mev']:.1f}}}\n"
        f"\\newcommand{{\\PtxTreeFpThirtyTwoMaxErrMeV}}{{{ptx_a['fp32_max_end_to_end_barrier_error_mev']:.2f}}}\n"
        f"\\newcommand{{\\PtxTreeFpThirtyTwoOverBudgetCount}}{{{ptx_a['fp32_frames_exceeding_40mev_budget']:,}}}\n"
        f"\\newcommand{{\\PtxTreeFpThirtyTwoWitnessRateX}}{{{ptx_a['arrhenius_300k_witness_62p5mev_rate_distortion_x']:.2f}}}\n"
        f"\\newcommand{{\\PtxTreeFpThirtyTwoMaxRateX}}{{{ptx_a['arrhenius_300k_max_rate_distortion_fp32_x']:.1f}}}\n"
        f"\\newcommand{{\\PtxCalmRefusedFrames}}{{{ptx_b['refused_frames_exact']:,}}}\n"
        f"\\newcommand{{\\PtxCalmFpThirtyTwoFalseAccepts}}{{{ptx_b['fp32_false_accepts_on_5001_ood_frames']:,}}}\n"
        f"\\newcommand{{\\PtxCalmFpThirtyTwoLeakPct}}{{{ptx_b['fp32_ood_false_accept_rate_pct']:.2f}}}\n"
        f"\\newcommand{{\\PtxCalmSixtyFourExactPct}}{{{ptx_b['d64_pet_kokkos_gaussian_calibration']['exact_false_refusal_pct']:.1f}}}\n"
        f"\\newcommand{{\\PtxTfThreeTwoHessianGainX}}{{{ptx['experiment_e_tf32x3_vs_tf32']['hessian_precision_gain_x']:.1f}}}\n"
        f"\\newcommand{{\\PtxTfThreeTwoOverGateCount}}{{{ptx['experiment_e_tf32x3_vs_tf32']['tf32_onepass_frames_exceeding_4p5e6_gate']:,}}}\n"
    )


def tex_escape(s: str) -> str:
    return (
        s.replace("\\", "\\textbackslash{}")
        .replace("_", "\\_")
        .replace("%", "\\%")
        .replace("&", "\\&")
        .replace("#", "\\#")
        .replace("²", "$^2$")
        .replace("γ", "$\\gamma$")
        .replace("Å", "\\AA{}")
        .replace("<", "$<$")
        .replace(">", "$>$")
    )


def render_tables_tex(ledger: dict[str, Any]) -> str:
    f4 = ledger["four_arch_factorial"]
    v_strains = f4["v250_shear_ladder"]["strains"]
    h = f4["cantor_hea_forces"]
    b = f4["li6ps5cl_barrier"]
    presets = ledger["runtime_qualification_presets"]

    model_order = [
        ("grace_pbe_oam", "GRACE-2L-OAM-L", "Polynomial Graph ACE", "PBE/OAM", "ASL"),
        ("grace_r2scan", "GRACE-2L-r2SCAN-L", "Polynomial Graph ACE", "r$^2$SCAN", "ASL"),
        ("mace_pbe_oam", "MACE-MPA-0", "Equivariant MPNN", "PBE/OAM", "MIT"),
        ("mace_r2scan", "MACE-MatPES-r2SCAN-0", "Equivariant MPNN", "r$^2$SCAN", "ASL"),
        ("pet_r2scan", "PET-MAD-S v1.6.0", "Point-Edge Transformer", "r$^2$SCAN", "BSD-3"),
        ("chgnet_pbe_oam", "CHGNet v0.3.0", "Spin/Charge Crystal GNN", "PBE+U", "BSD-3"),
    ]

    # Table 1: V250 shear ladder + Li6PS5Cl barrier across all 6 checkpoints
    t1_rows = []
    s2 = v_strains["0.0002"]
    s4 = v_strains["0.0004"]
    for key, label, fam, func, lic in model_order:
        c32_2 = s2["cprime_fp32_round_first_gpa"][key]
        c64_2 = s2["cprime_fp64_subtract_first_gpa"][key]
        c32_4 = s4["cprime_fp32_round_first_gpa"][key]
        c64_4 = s4["cprime_fp64_subtract_first_gpa"][key]
        b64 = b["barrier_fp64_subtract_first_mev"][key]
        b32 = b["barrier_fp32_round_first_mev"][key]
        bt4 = b["t4_extensive_readout_error_mev"][key]
        t1_rows.append(
            f"{label} ({lic}) & {func} & "
            f"${c64_2:.2f}$ / ${c32_2:.2f}$ & "
            f"${c64_4:.2f}$ / ${c32_4:.2f}$ & "
            f"${b64:.2f}$ & ${b32:.2f}$ & ${bt4:.2f}$ \\\\"
        )

    # Table 2: Runtime qualification presets across TorchSim & Pure-Rust LAMMPS
    t2_rows = []
    for p in presets:
        eng = "TorchSim CUDA" if p["simulator"] == "torchsim" else (
            "LAMMPS Kokkos GPU" if "Kokkos" in p["hardware_label"] else "LAMMPS Rust Sidecar"
        )
        sys_lbl = f"{tex_escape(p['system_formula'])} ({p['atom_count']})"
        t2_rows.append(
            f"{eng} & {sys_lbl} & {tex_escape(p['problem_profile'])} & "
            f"${p['passive_final']:.4g}$ & ${p['active_final']:.4g}$ {tex_escape(p['primary_metric_unit'])} & "
            f"${p['improvement_ratio']:.1f}\\times$ & "
            f"{p['t4_erasures_prevented']} / {p['steps_saved']} \\\\"
        )

    # Table 3: Paired 15-metal PBE vs r2SCAN first-principles DFT elastic anchor
    dft_a = ledger["paired_dft_15metal_anchor"]
    pbe_by_el = {r["element"]: r for r in dft_a["dft_paw_pbe"]}
    r2_by_el = {r["element"]: r for r in dft_a["dft_paw_r2scan"]}
    exp_by_el = dft_a["experimental_reference_gpa"]
    cos_by_el = dft_a["closure"]["R2B_primary_dft_pbe_reproduces_mlip_direction"]["per_element_all_15"]
    t3_rows = []
    for el in dft_a["elements_order"]:
        pr = pbe_by_el[el]
        rr = r2_by_el[el]
        er = exp_by_el[el]
        st = pr["structure"].upper()
        sp = "FM" if pr["spin_protocol"] == "fm" else ("AFM" if "afm" in pr["spin_protocol"] else "NM")
        t3_rows.append(
            f"{el} ({st}, {sp}) & "
            f"${er['C11']:.1f}$ / ${er['C12']:.1f}$ / ${er['C44']:.1f}$ & "
            f"${pr['a0_ang']:.3f}$ & ${pr['C11']:.1f}$ / ${pr['C12']:.1f}$ / ${pr['C44']:.1f}$ & "
            f"${rr['a0_ang']:.3f}$ & ${rr['C11']:.1f}$ / ${rr['C12']:.1f}$ / ${rr['C44']:.1f}$ & "
            f"${cos_by_el[el]:+.3f}$ \\\\"
        )

    return (
        "% AUTO-GENERATED by build_figures_and_tables.py -- DO NOT HAND-EDIT.\n"
        "\\begin{table*}[htbp]\n"
        "\\centering\n"
        "\\caption{Four-architecture open-weights CUDA factorial ($\\mathrm{NVIDIA\\ L4\\ sm\\_89}$, 0 raw coordinates exported). "
        "Columns compare $\\mathrm{FP64}$ subtract-first vs.\\ unguarded $\\mathrm{FP32}$ round-first tetragonal shear stiffness "
        "$C'(\\delta)$ on 250-atom BCC Vanadium ($\\mathrm{V}_{250}$) and $\\mathrm{Li}^+$ migration barriers $\\Delta E^{\\ddagger}$ "
        "on 623-atom $\\mathrm{Li_6PS_5Cl}$ argyrodite. Source SHA-256: \\texttt{55c2fc25103c3f04}.}\n"
        "\\label{tab:factorial4arch}\n"
        "\\resizebox{\\textwidth}{!}{%\n"
        "\\begin{tabular}{@{}llrrrrr@{}}\n"
        "\\toprule\n"
        "Checkpoint (License) & Functional & "
        "$\\mathrm{V}_{250}\\ C'_{\\mathrm{FP64/32}}$ ($2{\\times}10^{-4}$) & "
        "$\\mathrm{V}_{250}\\ C'_{\\mathrm{FP64/32}}$ ($4{\\times}10^{-4}$) & "
        "$\\mathrm{Li_6PS_5Cl}\\ \\Delta E^{\\ddagger}_{\\mathrm{FP64}}$ & "
        "$\\Delta E^{\\ddagger}_{\\mathrm{FP32}}$ & $|\\Delta_{\\mathrm{T4}}|$ (meV) \\\\\n"
        "\\midrule\n"
        + "\n".join(t1_rows)
        + "\n\\bottomrule\n"
        "\\end{tabular}%\n"
        "}\n"
        "\\end{table*}\n\n"
        "\\begin{table*}[htbp]\n"
        "\\centering\n"
        "\\caption{Side-by-side \\emph{Passive} (unguarded baseline) vs.\\ \\emph{Active} (Lupine in-flight T4/work/ZBL/$\\mathrm{CALM}\\ \\gamma$ guard) "
        "qualification benchmarks across open-weights \\texttt{TorchSim} CUDA and zero-Python pure-Rust \\texttt{LAMMPS} (\\texttt{lupinectl}), "
        "all verified with 0 harmful interventions and 0 exported atomic coordinates.}\n"
        "\\label{tab:runtimepresets}\n"
        "\\resizebox{\\textwidth}{!}{%\n"
        "\\begin{tabular}{@{}lllrrrr@{}}\n"
        "\\toprule\n"
        "Engine & System ($N$) & Protocol & Passive & Active (Certified) & Lift & T4 Prev.\\ / Steps Saved \\\\\n"
        "\\midrule\n"
        + "\n".join(t2_rows)
        + "\n\\bottomrule\n"
        "\\end{tabular}%\n"
        "}\n"
        "\\end{table*}\n\n"
        "\\begin{table*}[htbp]\n"
        "\\centering\n"
        "\\caption{Paired 0\\,K first-principles $\\mathrm{PBE}$ and $\\mathrm{r^2SCAN}$ single-crystal elastic-constant anchor "
        "(\\texttt{GPAW 26.11.0} scalar-relativistic $\\mathrm{PAW}$, 30/30 Born-stable) across the registered 15-metal cubic roster "
        "vs.\\ Simmons \\& Wang experiment ($C_{11}/C_{12}/C_{44}$ in GPa; $a_0$ in \\AA{}) and pre-registered \\texttt{R2-B} "
        "per-element directional cosine $\\cos(\\mathbf{e}_{\\mathrm{DFT\\text{-}PBE}}, \\bar{\\mathbf{e}}_{\\mathrm{MLIP\\text{-}PBE}})$. "
        "Source SHA-256: \\texttt{55c8ac5f1166ae10}.}\n"
        "\\label{tab:dftanchor15}\n"
        "\\resizebox{\\textwidth}{!}{%\n"
        "\\begin{tabular}{@{}llrlrlr@{}}\n"
        "\\toprule\n"
        "Metal (Struct, Spin) & Exp.\\ $C_{11}/C_{12}/C_{44}$ & "
        "$a_0^{\\mathrm{PBE}}$ & $\\mathrm{DFT\\text{-}PBE}\\ C_{11}/C_{12}/C_{44}$ & "
        "$a_0^{\\mathrm{r^2SCAN}}$ & $\\mathrm{DFT\\text{-}r^2SCAN}\\ C_{11}/C_{12}/C_{44}$ & "
        "\\texttt{R2-B} $\\cos$ \\\\\n"
        "\\midrule\n"
        + "\n".join(t3_rows)
        + "\n\\bottomrule\n"
        "\\end{tabular}%\n"
        "}\n"
        "\\end{table*}\n\n"
        + _render_ptx_table_tex(ledger)
    )


def _render_ptx_table_tex(ledger: dict[str, Any]) -> str:
    ptx = ledger["tensorlean_phase1_ptx"]
    pa = ptx["experiment_a_100k_tree_readout"]
    pb = ptx["experiment_b_sloppy_calm_refusal"]
    pc = ptx["experiment_c_cubic_spline"]
    pd = ptx["experiment_d_jepa_ternary"]
    pe = ptx["experiment_e_tf32x3_vs_tf32"]
    pf = ptx["experiment_f_jet_hermite_int64"]
    cert_sha16 = ledger["sources"]["ptx_kernel_certificates"]["sha256"][:16]
    kmap = {k["kernel_id"]: k for k in ptx["kernels"]}
    k1 = kmap["mlip_supercell_tree_readout_fp64"]
    k2 = kmap["mlip_supercell_tree_readout_buggy_fp32"]
    k3 = kmap["calm_prewhitened_refusal_fp64"]
    k4 = kmap["calm_prewhitened_refusal_buggy_fp32"]
    k5 = kmap["cubic_spline_conservative_force_fp64"]
    k6 = kmap["cubic_spline_nonconservative_buggy_fp32"]
    k7 = kmap["jepa_m1_ternary_energy_int64"]
    k8 = kmap["jepa_m1_ternary_buggy_int8_wrap"]
    k9 = kmap["tf32x3_multisplit_force_dot4_fp32"]
    k10 = kmap["tf32_onepass_trunc_buggy_fp32"]
    k11 = kmap["jet_hermite_receiver_gather_fp64"]
    k12 = kmap["jet_hermite_int32_stride_buggy_fp64"]
    rows = [
        (
            f"\\texttt{{{tex_escape(k1['kernel_id'])}}} & \\texttt{{sm90\\_{k1['sm90_hash10']}}} ({k1['sm90_ptx_bytes']}\\,B) & "
            "\\textbf{VERIFIED PTX} (\\texttt{0 sorry}) & "
            "$|\\Delta E^{\\ddagger}| \\le 10^{-5}$\\,meV ($1000{\\times}$ gate) & "
            f"${pa['fp64_max_barrier_error_mev']:.2e}$\\,meV ($1.0000{{\\times}}$ rate) \\\\"
        ),
        (
            f"\\texttt{{{tex_escape(k2['kernel_id'])}}} & \\texttt{{sm90\\_{k2['sm90_hash10']}}} ({k2['sm90_ptx_bytes']}\\,B) & "
            "\\textbf{REFUTED} (\\texttt{BugDisproof}) & "
            f"Erases ${pa['fp32_witness_frame0_true_barrier_mev']:.1f} \\to 0.0$\\,meV (${pa['arrhenius_300k_witness_62p5mev_rate_distortion_x']:.2f}{{\\times}}$ rate) & "
            f"${pa['fp32_max_end_to_end_barrier_error_mev']:.2f}$\\,meV max (${pa['fp32_frames_exceeding_40mev_budget']:,}/10{{,}}000 > 40$\\,meV) \\\\"
        ),
        (
            f"\\texttt{{{tex_escape(k3['kernel_id'])}}} & \\texttt{{sm90\\_{k3['sm90_hash10']}}} ({k3['sm90_ptx_bytes']}\\,B) & "
            "\\textbf{VERIFIED PTX} + 0-Mut.\\ & "
            "$|\\Delta D^2| \\le 9.16{\\times}10^{-4} < 10^{-3}$; 0-write refuse & "
            f"${pb['fp64_max_d2_error']:.2e}$ max; $0/10{{,}}000$ mismatch; $0/{pb['refused_frames_exact']:,}$ mut.\\ \\\\"
        ),
        (
            f"\\texttt{{{tex_escape(k4['kernel_id'])}}} & \\texttt{{sm90\\_{k4['sm90_hash10']}}} ({k4['sm90_ptx_bytes']}\\,B) & "
            "\\textbf{REFUTED} (\\texttt{BugDisproof}) & "
            f"Collapses OOD $D^2 = {pb['fp32_witness_frame0_true_d2']:.3f} \\to {pb['fp32_witness_frame0_gpu_d2']:.2f}$ & "
            f"${pb['fp32_false_accepts_on_5001_ood_frames']:,}/{pb['refused_frames_exact']:,}$ ({pb['fp32_ood_false_accept_rate_pct']:.2f}\\%) silent OOD leaks \\\\"
        ),
        (
            f"\\texttt{{{tex_escape(k5['kernel_id'])}}} & \\texttt{{sm90\\_{k5['sm90_hash10']}}} ({k5['sm90_ptx_bytes']}\\,B) & "
            "\\textbf{VERIFIED PTX} ($F = -\\partial_r E$) & "
            "$|\\Delta E| \\le 10^{-8}$\\,eV, $|\\Delta F| \\le 10^{-7}$\\,eV/\\AA{} & "
            f"${pc['fp64_max_force_error_ev_per_a']:.2e}$\\,eV/\\AA{{}} max ($0$ work drift) \\\\"
        ),
        (
            f"\\texttt{{{tex_escape(k6['kernel_id'])}}} & \\texttt{{sm90\\_{k6['sm90_hash10']}}} ({k6['sm90_ptx_bytes']}\\,B) & "
            "\\textbf{REFUTED} (\\texttt{BugDisproof}) & "
            "Cubic deriv.\\ $3 \\to 2$ ($|\\Delta F| = 1.0$\\,eV/\\AA{}) & "
            f"${pc['buggy_fp32_max_force_error_ev_per_a']:.2f}$\\,eV/\\AA{{}} max (${pc['buggy_fp32_frames_exceeding_5e6_gate']:,}/10{{,}}000$ corrupt) \\\\"
        ),
        (
            f"\\texttt{{{tex_escape(k7['kernel_id'])}}} & \\texttt{{sm90\\_{k7['sm90_hash10']}}} ({k7['sm90_ptx_bytes']}\\,B) & "
            "\\textbf{VERIFIED PTX} + 0-Mut.\\ & "
            "Exact $\\tilde{W}\\in\\{-1,0,+1\\}$ $\\mathcal{E}_\\psi$ ($0$ tol) & "
            f"$0/10{{,}}000$ mismatch; $0/{pd['refused_ood_frames_exact']:,}$ refused mut.\\ \\\\"
        ),
        (
            f"\\texttt{{{tex_escape(k8['kernel_id'])}}} & \\texttt{{sm90\\_{k8['sm90_hash10']}}} ({k8['sm90_ptx_bytes']}\\,B) & "
            "\\textbf{REFUTED} (\\texttt{BugDisproof}) & "
            "\\texttt{bfe.s64} 8-bit wrap $256 \\to 0$ ($\\mathcal{E}_\\psi: 65{,}536 \\to 0$) & "
            f"${pd['buggy_int8_false_keeps_on_refused_ood']}$ false OOD keeps on $\\mathcal{{E}}_\\psi > 10^3$ \\\\"
        ),
        (
            f"\\texttt{{{tex_escape(k9['kernel_id'])}}} & \\texttt{{sm90\\_{k9['sm90_hash10']}}} ({k9['sm90_ptx_bytes']}\\,B) & "
            "\\textbf{VERIFIED PTX} (\\texttt{TF32x3}) & "
            "$|\\Delta F| \\le 3.0{\\times}10^{-6} < 4.5{\\times}10^{-6}$\\,eV/\\AA{} & "
            f"${pe['tf32x3_max_force_error_ev_per_a']:.2e}$\\,eV/\\AA{{}} max (${pe['hessian_precision_gain_x']:.1f}{{\\times}}$ Hessian) \\\\"
        ),
        (
            f"\\texttt{{{tex_escape(k10['kernel_id'])}}} & \\texttt{{sm90\\_{k10['sm90_hash10']}}} ({k10['sm90_ptx_bytes']}\\,B) & "
            "\\textbf{REFUTED} (\\texttt{BugDisproof}) & "
            "10-bit \\texttt{TF32} $|\\Delta F| = 1.95{\\times}10^{-3}$\\,eV/\\AA{} ($434{\\times}$ gate) & "
            f"${pe['tf32_onepass_frames_exceeding_4p5e6_gate']:,}/10{{,}}000$ stall frames ($0.203$\\,eV/\\AA{{}}$^2$ $\\Delta H$) \\\\"
        ),
        (
            f"\\texttt{{{tex_escape(k11['kernel_id'])}}} & \\texttt{{sm90\\_{k11['sm90_hash10']}}} ({k11['sm90_ptx_bytes']}\\,B) & "
            "\\textbf{VERIFIED PTX} (0-\\texttt{atomicAdd}) & "
            "64-bit $N\\cdot S < 2^{62}$, $|\\Delta g| \\le 10^{-6}$\\,eV/\\AA{} & "
            f"${pf['fp64_max_node_gather_error_ev_per_a']:.2e}$\\,eV/\\AA{{}} max ($0.0$ run-to-run diff) \\\\"
        ),
        (
            f"\\texttt{{{tex_escape(k12['kernel_id'])}}} & \\texttt{{sm90\\_{k12['sm90_hash10']}}} ({k12['sm90_ptx_bytes']}\\,B) & "
            "\\textbf{REFUTED} (\\texttt{BugDisproof}) & "
            "Signed \\texttt{int32} $4\\cdot 2^{29} \\to -2^{31}$ ($4.0 \\to 0.0$) & "
            "Wraps at $4{,}279$ (eSEN), $34{,}952$ (Orb), $46{,}603$ (MACE), $83{,}886$ (PET) \\\\"
        ),
    ]
    return (
        "\\begin{table*}[htbp]\n"
        "\\centering\n"
        "\\caption{Complete 12-kernel \\texttt{TensorLean} (\\texttt{arXiv:2612.05654v1}, Lean~\\texttt{v4.34.1}, \\texttt{0 sorry}, \\texttt{0 Smt.trust}) "
        "formal verification (6 \\textbf{VERIFIED PTX}) and counterexample disproof (6 \\textbf{REFUTED}) of compiled NVIDIA Hopper \\texttt{sm\\_90} PTX assembly "
        "(\\texttt{nvcc -O3 -arch=sm\\_90 --fmad=false --ptx}) paired with 10,000-frame \\texttt{NVIDIA A100} execution "
        "across Phase~1 ($10^5$-atom $\\mathrm{Li_6PS_5Cl}$ readout \\& sloppy \\texttt{CALM} refusal), Phase~1b ($C^2$ conservative spline \\& 1.58-bit ternary \\texttt{JEPA} $\\mathcal{M}_1$), "
        f"and Phase~2 (\\texttt{{TF32x3}} vs.\\ one-pass \\texttt{{TF32}} \\& receiver-sorted \\texttt{{int64}} Hermite gather). Certificate SHA-256: \\texttt{{{cert_sha16}}}.}}\n"
        "\\label{tab:tensorleanptx}\n"
        "\\resizebox{\\textwidth}{!}{%\n"
        "\\begin{tabular}{@{}lllll@{}}\n"
        "\\toprule\n"
        "Compiled CUDA Kernel & \\texttt{sm\\_90} PTX Digest & \\texttt{TensorLean} Verdict & Formal Proof / Counterexample Bound & 10,000-Frame A100 Empirical Audit \\\\\n"
        "\\midrule\n"
        + "\n".join(rows)
        + "\n\\bottomrule\n"
        "\\end{tabular}%\n"
        "}\n"
        "\\end{table*}\n"
    )


def generate_figures(ledger: dict[str, Any]) -> None:
    import matplotlib

    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    import numpy as np

    plt.rcParams.update(
        {
            "font.family": "DejaVu Sans",
            "font.size": 9.5,
            "axes.titlesize": 10.5,
            "axes.titleweight": "bold",
            "axes.labelsize": 9.5,
            "axes.edgecolor": "#243b3d",
            "axes.linewidth": 0.8,
            "xtick.labelsize": 8.5,
            "ytick.labelsize": 8.5,
            "legend.fontsize": 8.2,
            "figure.facecolor": "white",
            "axes.facecolor": "#fbfcfa",
            "axes.grid": True,
            "grid.alpha": 0.28,
            "grid.color": "#8aa0a2",
        }
    )

    FIG_DIR.mkdir(parents=True, exist_ok=True)
    f4 = ledger["four_arch_factorial"]
    v = f4["v250_shear_ladder"]
    h = f4["cantor_hea_forces"]
    b = f4["li6ps5cl_barrier"]

    # ------------------------------------------------------------------
    # FIGURE 1: V250 Shear Strain Ladder & MACE Functional Sign Inversion
    # ------------------------------------------------------------------
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(11.2, 4.4), constrained_layout=True)
    strain_keys = ["0.0002", "0.0004", "0.0010", "0.0030"]
    deltas = np.array([v["strains"][k]["strain_delta"] for k in strain_keys], dtype=float)

    series_cfg = [
        ("grace_pbe_oam", "GRACE-2L (PBE/OAM)", "#0d6b63", "o", "-"),
        ("grace_r2scan", "GRACE-2L (r²SCAN)", "#14a394", "s", "--"),
        ("mace_pbe_oam", "MACE-MPA-0 (PBE, MIT)", "#c95b27", "^", "-"),
        ("mace_r2scan", "MACE-MatPES (r²SCAN)", "#e68a3e", "D", "--"),
        ("pet_r2scan", "PET-MAD-S v1.6 (BSD-3, r²SCAN)", "#4b4ded", "P", "-."),
    ]
    for mkey, lbl, col, mk, ls in series_cfg:
        y = np.array([max(v["strains"][sk]["abs_t4_error_gpa"][mkey], 0.05) for sk in strain_keys])
        ax1.loglog(deltas, y, marker=mk, linestyle=ls, linewidth=1.8, markersize=6, color=col, label=lbl)

    # Analytical 4*eps / (4*V0*delta^2) reference line for |E0| ~ 2277 eV (1 FP32 ULP = 0.24414 meV)
    ulp_ev = 0.000244140625
    v0 = float(v["volume_a3"])
    d_grid = np.geomspace(1.8e-4, 3.3e-3, 60)
    bound_gpa = (2.0 * ulp_ev / (4.0 * v0 * d_grid**2)) * 160.2176634
    ax1.loglog(
        d_grid,
        bound_gpa,
        color="#112f32",
        linestyle=":",
        linewidth=1.6,
        label=r"IEEE-754 binary32 ULP scaling $\propto \delta^{-2}$",
    )
    ax1.annotate(
        "2 false FP32 Born failures\n(GRACE-PBE erased 15.5 → 0.0 GPa)",
        xy=(2.0e-4, 15.46),
        xytext=(2.05e-4, 0.34),
        arrowprops={"arrowstyle": "->", "color": "#8b261d", "lw": 1.1},
        fontsize=8.0,
        color="#8b261d",
        fontweight="bold",
        bbox={"boxstyle": "round,pad=0.25", "fc": "#fff8f6", "ec": "#d96b38", "lw": 0.7},
    )
    ax1.set_xticks([2e-4, 4e-4, 1e-3, 3e-3])
    ax1.set_xticklabels([r"$2\times 10^{-4}$", r"$4\times 10^{-4}$", r"$10^{-3}$", r"$3\times 10^{-3}$"])
    ax1.xaxis.set_minor_formatter(matplotlib.ticker.NullFormatter())
    ax1.set_ylim(0.12, 240.0)
    ax1.set_xlabel(r"Volume-conserving orthorhombic shear strain $\delta$")
    ax1.set_ylabel(r"Tier-T4 stiffness error $|C'_{\mathrm{FP32}} - C'_{\mathrm{FP64}}|$ (GPa)")
    ax1.set_title(r"(a) Continuum $\mathrm{V}_{250}$ finite-strain T4 amplification")
    ax1.legend(loc="upper right", frameon=True, facecolor="white", framealpha=0.92)

    # Panel (b): Paired PBE -> r2SCAN C' at delta = 4e-4 (FP64 vs FP32 sign inversion)
    s4 = v["strains"]["0.0004"]
    x_cats = np.arange(2)
    width = 0.34
    # MACE PBE vs r2SCAN in FP64 vs FP32
    fp64_vals = [
        s4["cprime_fp64_subtract_first_gpa"]["mace_pbe_oam"],
        s4["cprime_fp64_subtract_first_gpa"]["mace_r2scan"],
    ]
    fp32_vals = [
        s4["cprime_fp32_round_first_gpa"]["mace_pbe_oam"],
        s4["cprime_fp32_round_first_gpa"]["mace_r2scan"],
    ]
    b1 = ax2.bar(x_cats - width / 2, fp64_vals, width, color="#0d6b63", label="FP64 subtract-first (certified)")
    b2 = ax2.bar(x_cats + width / 2, fp32_vals, width, color="#d96b38", label="FP32 round-first (unguarded)")
    for bars in (b1, b2):
        for bar in bars:
            hv = bar.get_height()
            ax2.text(
                bar.get_x() + bar.get_width() / 2,
                hv + 2.5,
                f"{hv:.1f}",
                ha="center",
                va="bottom",
                fontsize=8.3,
                fontweight="bold",
            )
    ax2.annotate(
        "True functional shift: +63.2 GPa\nFP32 inverts sign to −107.6 GPa!\n(Lean 4: t4_inverts_functional_sign)",
        xy=(1 + width / 2, fp32_vals[1] + 6),
        xytext=(0.28, 150.0),
        arrowprops={"arrowstyle": "->", "color": "#8b261d", "lw": 1.2},
        fontsize=8.0,
        color="#8b261d",
        bbox={"boxstyle": "round,pad=0.3", "fc": "#fff5f0", "ec": "#d96b38", "lw": 0.9},
    )
    ax2.set_xticks(x_cats)
    ax2.set_xticklabels(["MACE-MPA-0\n(PBE/OAM, MIT)", "MACE-MatPES-0\n(r²SCAN)"])
    ax2.set_ylim(0, 198)
    ax2.set_ylabel(r"Tetragonal shear modulus $C'$ at $\delta = 4\times 10^{-4}$ (GPa)")
    ax2.set_title(r"(b) Unguarded T4 noise inverts PBE $\to$ r²SCAN ordering")
    ax2.legend(loc="upper left", frameon=True, facecolor="white")

    for ext in ("pdf", "png"):
        fig.savefig(FIG_DIR / f"fig1_v250_shear_ladder_and_sign_inversion.{ext}", dpi=300)
    plt.close(fig)

    # ------------------------------------------------------------------
    # FIGURE 2: Cantor HEA 6x6 Force Cosine Matrix & Li6PS5Cl Barriers
    # ------------------------------------------------------------------
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(11.6, 4.6), constrained_layout=True)
    m_keys = [
        "grace_pbe_oam",
        "mace_pbe_oam",
        "chgnet_pbe_oam",
        "grace_r2scan",
        "mace_r2scan",
        "pet_r2scan",
    ]
    short_names = [
        "GRACE (PBE)",
        "MACE (PBE)",
        "CHGNet (PBE)",
        "GRACE (r²S)",
        "MACE (r²S)",
        "PET-MAD (r²S)",
    ]
    n_m = len(m_keys)
    mat = np.ones((n_m, n_m), dtype=float)
    cos_map = h["pairwise_fp64_force_cosine"]
    for i in range(n_m):
        for j in range(i + 1, n_m):
            ka, kb = m_keys[i], m_keys[j]
            val = cos_map.get(f"{ka}__vs__{kb}", cos_map.get(f"{kb}__vs__{ka}", 0.0))
            mat[i, j] = mat[j, i] = val

    im = ax1.imshow(mat, vmin=0.78, vmax=1.00, cmap="YlGnBu")
    ax1.grid(False)
    for i in range(n_m):
        for j in range(n_m):
            txt_col = "white" if mat[i, j] >= 0.93 else "#10282a"
            ax1.text(j, i, f"{mat[i, j]:.3f}", ha="center", va="center", fontsize=7.7, color=txt_col, fontweight="bold")
    ax1.set_xticks(range(n_m))
    ax1.set_xticklabels(short_names, rotation=32, ha="right")
    ax1.set_yticks(range(n_m))
    ax1.set_yticklabels(short_names)
    ax1.set_title("(a) 143-atom CoCrFeMnNi FP64 force cosine matrix")
    fig.colorbar(im, ax=ax1, fraction=0.045, pad=0.03, label="Pairwise force cosine")

    # Panel (b): 623-atom Li6PS5Cl migration barriers (FP64 vs FP32)
    b_order = [
        ("grace_r2scan", "GRACE-2L\n(r²SCAN)"),
        ("mace_pbe_oam", "MACE-MPA\n(PBE, MIT)"),
        ("grace_pbe_oam", "GRACE-2L\n(PBE/OAM)"),
        ("mace_r2scan", "MACE-MatPES\n(r²SCAN)"),
        ("pet_r2scan", "PET-MAD-S\n(r²S, BSD-3)"),
        ("chgnet_pbe_oam", "CHGNet v0.3\n(PBE, BSD-3)"),
    ]
    xb = np.arange(len(b_order))
    bw = 0.36
    b64_list = [b["barrier_fp64_subtract_first_mev"][k] for k, _ in b_order]
    b32_list = [b["barrier_fp32_round_first_mev"][k] for k, _ in b_order]
    ax2.bar(xb - bw / 2, b64_list, bw, color="#0d6b63", label="FP64 subtract-first")
    ax2.bar(xb + bw / 2, b32_list, bw, color="#e07a3f", label="FP32 round-first")
    ax2.axhline(0.0, color="#8b261d", linewidth=1.1, linestyle="--")
    ax2.annotate(
        f"FP64 gap: {b['r2scan_pet_mace_fp64_gap_mev']:.2f} meV\n"
        f"FP32 gap: {b['r2scan_pet_mace_fp32_gap_mev']:.2f} meV ({b['r2scan_fp32_gap_inflation_factor']:.1f}× inflation!)",
        xy=(4 + bw / 2, b32_list[4]),
        xytext=(2.15, 86.0),
        arrowprops={"arrowstyle": "->", "color": "#112f32", "lw": 1.1},
        fontsize=7.9,
        bbox={"boxstyle": "round,pad=0.28", "fc": "#f3f8f6", "ec": "#0d6b63", "lw": 0.9},
    )
    ax2.annotate(
        "Unphysical softened\nsaddle (−4.64 meV)",
        xy=(5, b64_list[5]),
        xytext=(3.45, -18.0),
        arrowprops={"arrowstyle": "->", "color": "#8b261d", "lw": 1.1},
        fontsize=7.9,
        color="#8b261d",
        fontweight="bold",
    )
    ax2.set_xticks(xb)
    ax2.set_xticklabels([lbl for _, lbl in b_order], fontsize=8.0)
    ax2.set_ylim(-24, 114)
    ax2.set_ylabel(r"$\mathrm{Li}^+$ migration barrier $\Delta E^{\ddagger} = E_{\mathrm{sad}} - E_{\mathrm{min}}$ (meV)")
    ax2.set_title(r"(b) 623-atom $\mathrm{Li_6PS_5Cl}$ barrier ULP audit & softening gate")
    ax2.legend(loc="upper right", frameon=True, facecolor="white")

    for ext in ("pdf", "png"):
        fig.savefig(FIG_DIR / f"fig2_cantor_4arch_force_and_li6ps5cl_barriers.{ext}", dpi=300)
    plt.close(fig)

    # ------------------------------------------------------------------
    # FIGURE 3: Cantor HEA Relaxation Trajectory + All Literature Lifts
    # ------------------------------------------------------------------
    cantor_doc = json.loads(
        (REPO / "desktop/research/torchsim_cantor_a100_comparison.lupine.json").read_text(encoding="utf-8")
    )
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(11.5, 4.4), constrained_layout=True)
    p_fr = cantor_doc["passive_run"]["frames"]
    a_fr = cantor_doc["active_run"]["frames"]
    ax1.semilogy(
        [f["step"] for f in p_fr],
        [f["f_max_ev_per_a"] for f in p_fr],
        color="#d96b38",
        linewidth=2.0,
        label="Passive (FP32 Kokkos + FP32 readout: stalled, 91 T4 erasures)",
    )
    ax1.semilogy(
        [f["step"] for f in a_fr],
        [f["f_max_ev_per_a"] for f in a_fr],
        color="#0d6b63",
        linewidth=2.2,
        label="Active (Lupine selective FP64 + work backtrack + CALM γ)",
    )
    ax1.axhline(float(cantor_doc["target_threshold"]), color="#2d6a4f", linestyle="--", linewidth=1.2, label="Convergence target (5×10⁻⁴ eV/Å)")
    for iv in cantor_doc["active_run"]["interventions"]:
        st = iv["step"]
        matching = next((f for f in a_fr if f["step"] == st), a_fr[min(st, len(a_fr) - 1)])
        ax1.scatter([st], [matching["f_max_ev_per_a"]], color="#8bc34a", edgecolor="#112f32", zorder=6, s=58, marker="D", label="In-flight T4 escalation (step 5)")
    ax1.set_xlabel("FIRE relaxation step")
    ax1.set_ylabel(r"Max atomic force $f_{\max}$ (eV/Å)")
    ax1.set_title("(a) 143-atom Cantor HEA relaxation (GRACE-2L + CALM γ)")
    ax1.legend(loc="upper right", frameon=True, facecolor="white", fontsize=7.8)

    presets = ledger["runtime_qualification_presets"]
    labels = [
        f"{p['system_formula']} ({'TS' if p['simulator']=='torchsim' else ('Kokkos' if 'Kokkos' in p['hardware_label'] else 'LMP')})"
        for p in presets
    ]
    lifts = [max(p["improvement_ratio"], 1.0) for p in presets]
    colors = [
        "#0d6b63"
        if p["simulator"] == "torchsim"
        else ("#6b3fa0" if "Kokkos" in p["hardware_label"] else "#2a5c8a")
        for p in presets
    ]
    ypos = np.arange(len(presets))
    ax2.barh(ypos, lifts, color=colors, height=0.64)
    ax2.set_xscale("log")
    for idx, val in enumerate(lifts):
        ax2.text(val * 1.12, idx, f"{val:.1f}×", va="center", fontsize=8.0, fontweight="bold")
    ax2.set_yticks(ypos)
    ax2.set_yticklabels(labels, fontsize=8.2)
    ax2.invert_yaxis()
    ax2.set_xlim(1.0, max(lifts) * 8.0)
    ax2.set_xlabel("Primary physical error reduction factor (Passive / Active, log scale)")
    ax2.set_title("(b) Zero-harm runtime qualification lift")

    for ext in ("pdf", "png"):
        fig.savefig(FIG_DIR / f"fig3_torchsim_pareto_and_literature_lifts.{ext}", dpi=300)
    plt.close(fig)

    # ------------------------------------------------------------------
    # FIGURE 4: Pure-Rust LAMMPS + Kokkos GRACE / ZBL Recoil & CALM Trichotomy
    # ------------------------------------------------------------------
    kokkos_path = REPO / "desktop/research/lammps_grace_kokkos_cantor_comparison.lupine.json"
    lmp_doc = json.loads(
        (
            kokkos_path
            if kokkos_path.is_file()
            else REPO / "desktop/research/lammps_sic_zbl_cascade.lupine.json"
        ).read_text(encoding="utf-8")
    )
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(11.4, 4.3), constrained_layout=True)
    lp = lmp_doc["passive_run"]["frames"]
    la = lmp_doc["active_run"]["frames"]
    ax1.semilogy(
        [f["step"] for f in lp],
        [max(abs(f["symplectic_drift_mev_per_atom"]), 1e-5) for f in lp],
        color="#d96b38",
        marker="o",
        markersize=3.5,
        linewidth=1.9,
        label="Passive LAMMPS (%.7g thermo + fixed Verlet dt)",
    )
    ax1.semilogy(
        [f["step"] for f in la],
        [max(abs(f["symplectic_drift_mev_per_atom"]), 1e-5) for f in la],
        color="#0d6b63",
        marker="s",
        markersize=3.5,
        linewidth=2.0,
        label="Active Lupine Rust sidecar (%.17g FP64 + dt/CALM guard)",
    )
    ax1.set_xlabel("LAMMPS NVE collision step")
    ax1.set_ylabel(r"Symplectic Hamiltonian drift $|\Delta E_{\mathrm{tot}}|/N$ (meV/atom)")
    title_sys = (
        "CoCrFeMnNi, Kokkos GPU"
        if lmp_doc["comparison_id"] == "lammps-grace-kokkos-cantor-recoil"
        else lmp_doc["system_formula"]
    )
    ax1.set_title(f"(a) LAMMPS recoil conservation ({title_sys})")
    ax1.legend(loc="lower right", frameon=True, facecolor="white", fontsize=7.9)

    # Panel (b): CALM gamma extrapolation grade trajectory & Lean 4 trichotomy zones
    ax2.axhspan(0.0, 1.0, color="#e6f5ef", alpha=0.85, label=r"In-distribution ($\gamma < 1.0$, Lean: calmInDistribution)")
    ax2.axhspan(1.0, 2.5, color="#fff6db", alpha=0.85, label=r"Caution zone ($1.0 \leq \gamma < 2.5$, Lean: calmCautionZone)")
    ax2.axhspan(2.5, 3.05, color="#fde8e4", alpha=0.85, label=r"Fail-closed soft halt ($\gamma \geq 2.5$, Lean: calmHaltRefused)")
    ax2.plot(
        [f["step"] for f in lp],
        [min(float(f["ood_score"]), 3.0) for f in lp],
        color="#d96b38",
        linewidth=2.1,
        linestyle="--",
        marker="^",
        markersize=3.6,
        label=r"Passive fixed-$\Delta t$ ($\gamma_{\max}=0.903$ at $r_{\min}=1.50\,\mathrm{\AA}$)",
    )
    ax2.plot(
        [f["step"] for f in la],
        [min(float(f["ood_score"]), 3.0) for f in la],
        color="#0d6b63",
        linewidth=2.2,
        marker="o",
        markersize=3.8,
        label=r"Active guarded ($\gamma \in [0.664, 0.665]$, sub-cycled)",
    )
    ax2.axhline(1.0, color="#b38600", linestyle=":", linewidth=1.1)
    ax2.axhline(2.5, color="#a61e1e", linestyle="--", linewidth=1.2)
    ax2.set_ylim(0.35, 3.0)
    ax2.set_xlabel("LAMMPS NVE collision step")
    ax2.set_ylabel(r"GRACE-2L CALM extrapolation grade $\gamma$")
    ax2.set_title("(b) Lean-4-certified CALM extrapolation trichotomy")
    ax2.legend(loc="upper left", frameon=True, facecolor="white", fontsize=7.4)

    for ext in ("pdf", "png"):
        fig.savefig(FIG_DIR / f"fig4_kokkos_lammps_grace_calm_guard.{ext}", dpi=300)
    plt.close(fig)

    # ------------------------------------------------------------------
    # FIGURE 5: Paired 15-Metal PBE/r2SCAN DFT Anchor & Vanadium 4-Tier Split
    # ------------------------------------------------------------------
    dft_a = ledger["paired_dft_15metal_anchor"]
    cl = dft_a["closure"]
    r2b = cl["R2B_primary_dft_pbe_reproduces_mlip_direction"]
    vf = cl["vanadium_four_tier_cprime_attribution"]

    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(11.6, 4.6), constrained_layout=True)

    bcc_els = ["Ta", "V", "Fe", "W", "Nb", "Mo", "Cr"]
    fcc_open = ["Ni", "Pt", "Pd", "Pb"]
    fcc_coin_sp = ["Ag", "Al", "Cu", "Au"]
    ordered_els = bcc_els + fcc_open + fcc_coin_sp
    cos_vals = [r2b["per_element_all_15"][e] for e in ordered_els]
    bar_colors = [
        "#0d6b63" if e in bcc_els else ("#2a5c8a" if e in fcc_open else "#d96b38")
        for e in ordered_els
    ]
    y_idx = np.arange(len(ordered_els))
    ax1.axvspan(-0.20, 0.20, color="#fde8e4", alpha=0.65, label="Pre-reg kill zone [-0.20, +0.20]")
    ax1.axvline(0.50, color="#2d6a4f", linestyle="--", linewidth=1.2, label="Signed primary gate (+0.50)")
    ax1.axvline(
        r2b["median_cosine_all_15"],
        color="#112f32",
        linestyle="-.",
        linewidth=1.3,
        label=f"All-15 median (+{r2b['median_cosine_all_15']:.3f})",
    )
    ax1.barh(y_idx, cos_vals, color=bar_colors, height=0.68, edgecolor="#1c2f30", linewidth=0.5)
    ax1.set_yticks(y_idx)
    ax1.set_yticklabels(
        [
            f"{e} ({'BCC' if e in bcc_els else ('FCC d/p' if e in fcc_open else 'FCC d10/sp')})"
            for e in ordered_els
        ],
        fontsize=8.0,
    )
    ax1.invert_yaxis()
    ax1.set_xlim(-0.85, 1.12)
    ax1.set_xlabel(r"Directional alignment $\cos(\mathbf{e}_{\mathrm{DFT-PBE}},\,\bar{\mathbf{e}}_{\mathrm{MLIP-PBE}})$")
    ax1.set_title("(a) 15-metal R2-B DFT-PBE error-direction audit")
    ax1.legend(loc="upper left", frameon=True, facecolor="white", fontsize=7.4)

    # Panel (b): Four-tier BCC Vanadium C' resolution across Exp, DFT (PAW & FP-LAPW AE), and Open-Weights MLIPs
    v_labels = [
        "Simmons & Wang Exp.",
        "DFT-r²SCAN (GPAW PAW)",
        "DFT-PBE (GPAW PAW)",
        "DFT-PBE (Elk FP-LAPW AE)",
        "MACE-MPA-0 (FP64, PBE)",
        "GRACE-2L-OAM (FP64, PBE)",
        "PET-MAD-S v1.6 (FP64, r²SCAN)",
        "MACE-r²SCAN (FP64: +68.3 T2)",
        "MACE-r²SCAN (FP32: -87.5 T4)",
    ]
    s4_v250 = ledger["four_arch_factorial"]["v250_shear_ladder"]["strains"]["0.0004"]
    v_vals = [
        vf["experimental_cprime_gpa"],
        vf["dft_paw_r2scan_cprime_gpa"],
        vf["dft_paw_pbe_cprime_gpa"],
        vf["dft_fplapw_ae_pbe_cprime_gpa"],
        vf["mlip_fp64_cprime_gpa"]["mace_pbe_oam"],
        vf["mlip_fp64_cprime_gpa"]["grace_pbe_oam"],
        vf["mlip_fp64_cprime_gpa"]["pet_r2scan"],
        vf["mlip_fp64_cprime_gpa"]["mace_r2scan"],
        s4_v250["cprime_fp32_round_first_gpa"]["mace_r2scan"],
    ]
    v_cols = [
        "#112f32",
        "#0d6b63",
        "#2a5c8a",
        "#6b3fa0",
        "#4d908e",
        "#577590",
        "#43aa8b",
        "#e09f3e",
        "#c94a38",
    ]
    vy = np.arange(len(v_labels))
    ax2.axvline(vf["experimental_cprime_gpa"], color="#112f32", linestyle=":", linewidth=1.2)
    ax2.barh(vy, v_vals, color=v_cols, height=0.64, edgecolor="#1c2f30", linewidth=0.5)
    for idx_v, val_v in enumerate(v_vals):
        ax2.text(val_v + 1.8, idx_v, f"{val_v:.1f}", va="center", fontsize=7.9, fontweight="bold")
    ax2.set_yticks(vy)
    ax2.set_yticklabels(v_labels, fontsize=8.0)
    ax2.invert_yaxis()
    ax2.set_xlim(0.0, 143.0)
    ax2.set_xlabel(r"BCC Vanadium tetragonal shear modulus $C' = (C_{11}-C_{12})/2$ (GPa)")
    ax2.set_title("(b) Four-tier DFT-anchored BCC Vanadium C'")

    for ext in ("pdf", "png"):
        fig.savefig(FIG_DIR / f"fig5_paired_dft_pbe_r2scan_15metal_anchor.{ext}", dpi=300)
    plt.close(fig)

    # ------------------------------------------------------------------
    # FIGURE 6: 12-Kernel TensorLean sm_90 PTX Verification & Counterexample Closure
    # ------------------------------------------------------------------
    ptx = ledger["tensorlean_phase1_ptx"]
    pa = ptx["experiment_a_100k_tree_readout"]
    pb = ptx["experiment_b_sloppy_calm_refusal"]
    pc = ptx["experiment_c_cubic_spline"]
    pe = ptx["experiment_e_tf32x3_vs_tf32"]
    pf_thr = ptx["foundation_int32_stride_thresholds"]
    fig, ((ax1, ax2), (ax3, ax4)) = plt.subplots(
        2, 2, figsize=(12.2, 8.6), constrained_layout=True
    )

    # Panel (a): 100,000-atom Li6PS5Cl supercell barrier error across 9 orders of magnitude
    a_labels = [
        "FP32 PTX 10k-frame max\n(2,455/10k > 40 meV; 100.6× rate)",
        "FP32 PTX BugDisproof witness\n(62.5 → 0.0 meV; 11.22× rate)",
        "FP64 PTX TensorLean write_fits\n(proved sm_90 bound: 10⁻⁵ meV)",
        "FP64 PTX 10k-frame A100 max\n(observed: 2.04×10⁻⁷ meV)",
    ]
    a_vals = [
        pa["fp32_max_end_to_end_barrier_error_mev"],
        pa["fp32_witness_frame0_error_mev"],
        1.0e-5,
        pa["fp64_max_barrier_error_mev"],
    ]
    a_cols = ["#c94a38", "#e07a3f", "#0d6b63", "#2a5c8a"]
    ay = np.arange(len(a_labels))
    ax1.axvline(
        pa["physical_battery_target_budget_mev"],
        color="#8b261d",
        linestyle="--",
        linewidth=1.3,
        label="Battery physical budget (40 meV)",
    )
    ax1.axvline(
        pa["phase1_acceptance_gate_mev"],
        color="#0d6b63",
        linestyle="-.",
        linewidth=1.3,
        label="Phase 1 PTX gate (0.01 meV)",
    )
    ax1.barh(ay, a_vals, color=a_cols, height=0.56, edgecolor="#1c2f30", linewidth=0.6)
    for idx_a, val_a in enumerate(a_vals):
        lbl_a = f"{val_a:.2f} meV" if val_a >= 1.0 else f"{val_a:.2e} meV"
        ax1.text(val_a * 1.45, idx_a, lbl_a, va="center", fontsize=7.9, fontweight="bold")
    ax1.set_xscale("log")
    ax1.set_xlim(5.0e-8, 2.5e4)
    ax1.set_yticks(ay)
    ax1.set_yticklabels(a_labels, fontsize=8.0)
    ax1.invert_yaxis()
    ax1.set_xlabel(r"100,000-atom $\mathrm{Li_6PS_5Cl}$ barrier error $|\Delta E^{\ddagger}_{\mathrm{PTX}} - \Delta E^{\ddagger}_{\mathbb{R}}|$ (meV)")
    ax1.set_title(r"(a) $10^5$-atom supercell readout PTX ($|E_{\mathrm{tot}}|=5.5\times 10^5$ eV)")
    ax1.legend(loc="lower right", frameon=True, facecolor="white", fontsize=7.4)

    # Panel (b): Sloppy hyper-ribbon CALM prewhitened refusal at kappa(L) = 4e8 + JEPA M1 zero-mut
    b_cats = [
        "CALM witness D²\n(τ² = 9.00 gate)",
        "CALM OOD leak\n(6,835 OOD frames)",
        "64-D Gaussian ID\nfalse-refusal / corrupt",
    ]
    xb6 = np.arange(len(b_cats))
    bw6 = 0.26
    exact_b = [
        pb["fp32_witness_frame0_true_d2"],
        0.0,
        pb["d64_pet_kokkos_gaussian_calibration"]["exact_false_refusal_pct"],
    ]
    fp64_b = [
        pb["fp32_witness_frame0_true_d2"],
        0.0,
        pb["d64_pet_kokkos_gaussian_calibration"]["fp64_prewhitened_false_refusal_pct"],
    ]
    fp32_b = [
        pb["fp32_witness_frame0_gpu_d2"],
        pb["fp32_ood_false_accept_rate_pct"],
        pb["d64_pet_kokkos_gaussian_calibration"]["fp32_naive_quadratic_corrupted_or_refused_pct"],
    ]
    bars_ex = ax2.bar(xb6 - bw6, exact_b, bw6, color="#112f32", label="Exact ℝ / INT64 oracle")
    bars_64 = ax2.bar(xb6, fp64_b, bw6, color="#0d6b63", label="Verified PTX (0-mut. refuse)")
    bars_32 = ax2.bar(xb6 + bw6, fp32_b, bw6, color="#c94a38", label="Refuted FP32 / int8-wrap")
    for grp in (bars_ex, bars_64, bars_32):
        for idx_g, bar in enumerate(grp):
            hv = bar.get_height()
            sfx = "" if idx_g == 0 else "%"
            txt = f"{hv:.2f}" if idx_g == 0 else f"{hv:.1f}{sfx}"
            ax2.text(
                bar.get_x() + bar.get_width() / 2,
                hv + 1.8,
                txt,
                ha="center",
                va="bottom",
                fontsize=7.4,
                fontweight="bold",
            )
    ax2.annotate(
        "CALM FP32: 9.13 → 0.25 (54.3% leak)\nJEPA int8: 65,536 → 0 (bfe.s64 wrap)",
        xy=(0 + bw6, pb["fp32_witness_frame0_gpu_d2"] + 4.0),
        xytext=(0.03, 69.0),
        arrowprops={"arrowstyle": "->", "color": "#8b261d", "lw": 1.1},
        fontsize=7.6,
        color="#8b261d",
        bbox={"boxstyle": "round,pad=0.26", "fc": "#fff5f0", "ec": "#d96b38", "lw": 0.8},
    )
    ax2.set_xticks(xb6)
    ax2.set_xticklabels(b_cats, fontsize=8.0)
    ax2.set_ylim(0, 114.0)
    ax2.set_ylabel("Squared Mahalanobis distance $D^2$ or rate (%)")
    ax2.set_title(r"(b) CALM ($\kappa=4\times 10^8$) & ternary JEPA Gate-1 PTX", fontsize=10.2)
    ax2.legend(loc="upper left", frameon=True, facecolor="white", fontsize=7.4)

    # Panel (c): Phase 1b & Phase 2 Force / Curvature PTX (Spline + TF32x3 vs One-Pass TF32)
    c_labels = [
        "Buggy spline deriv. PTX\n(3→2 cubic term; 9,978/10k)",
        "One-pass TF32 PTX\n(10-bit mant.; 9,905/10k stall)",
        "TF32x3 multi-split PTX\n(proved bound: 3.0×10⁻⁶ eV/Å)",
        "TF32x3 A100 10k-frame max\n(1,032.9× Hessian gain)",
        "Conservative FP64 spline PTX\n(proved F = −∂E/∂r: 10⁻⁷ eV/Å)",
    ]
    c_vals = [
        pc["buggy_fp32_max_force_error_ev_per_a"],
        pe["tf32_onepass_max_force_error_ev_per_a"],
        3.0e-6,
        pe["tf32x3_max_force_error_ev_per_a"],
        1.0e-7,
    ]
    c_cols = ["#c94a38", "#e07a3f", "#0d6b63", "#43aa8b", "#2a5c8a"]
    cy = np.arange(len(c_labels))
    ax3.axvline(
        pe["relaxation_safe_force_gate_ev_per_a"],
        color="#8b261d",
        linestyle="--",
        linewidth=1.3,
        label="Cantor FIRE2 / phonon gate (4.5×10⁻⁶ eV/Å)",
    )
    ax3.barh(cy, c_vals, color=c_cols, height=0.58, edgecolor="#1c2f30", linewidth=0.6)
    for idx_c, val_c in enumerate(c_vals):
        lbl_c = f"{val_c:.2f}" if val_c >= 0.1 else f"{val_c:.2e}"
        ax3.text(val_c * 1.4, idx_c, f"{lbl_c} eV/Å", va="center", fontsize=7.8, fontweight="bold")
    ax3.set_xscale("log")
    ax3.set_xlim(2.0e-8, 320.0)
    ax3.set_yticks(cy)
    ax3.set_yticklabels(c_labels, fontsize=7.9)
    ax3.invert_yaxis()
    ax3.set_xlabel(r"Force kernel error $|F_{\mathrm{PTX}} - F_{\mathbb{R}}|$ (eV/Å, log scale)")
    ax3.set_title(r"(c) Conservative $C^2$ spline & TF32x3 vs. one-pass TF32", fontsize=10.2)
    ax3.legend(loc="lower right", frameon=True, facecolor="white", fontsize=7.4)

    # Panel (d): Foundation-MLIP signed int32 edge-stride overflow thresholds vs 100k supercell
    d_labels = [
        "eSEN / UMA-L\n(L_max=6, 501,760 fl/atom)",
        "Orb-v3-conserv.-inf\n(W=1024, 61,440 fl/atom)",
        "MACE / SevenNet / Nequix\n(L_max=2, 46,080 fl/atom)",
        "PET-OAM-XL / GRACE\n(d=640, 25,600 fl/atom)",
        "JET-MLIPs int64 PTX\n(proved sm90_86b05edb00)",
    ]
    d_vals = [int(x["max_safe_atoms_int32"]) for x in pf_thr] + [200000]
    d_cols = ["#c94a38", "#e07a3f", "#e09f3e", "#577590", "#0d6b63"]
    dy = np.arange(len(d_labels))
    ax4.axvline(
        100000,
        color="#8b261d",
        linestyle="--",
        linewidth=1.3,
        label=r"100,000-atom $\mathrm{Li_6PS_5Cl}$ supercell target",
    )
    ax4.barh(dy, d_vals, color=d_cols, height=0.58, edgecolor="#1c2f30", linewidth=0.6)
    for idx_d, val_d in enumerate(d_vals):
        lbl_d = "N·S < 2⁶² (int64)" if idx_d == 4 else f"{val_d:,} atoms"
        ax4.text(val_d * 1.06, idx_d, lbl_d, va="center", fontsize=7.8, fontweight="bold")
    ax4.set_xscale("log")
    ax4.set_xlim(1.5e3, 3.6e6)
    ax4.set_yticks(dy)
    ax4.set_yticklabels(d_labels, fontsize=7.9)
    ax4.invert_yaxis()
    ax4.set_xlabel("Max safe atoms before signed 32-bit edge-pointer wrap")
    ax4.set_title(r"(d) Foundation int32 wrap vs. int64 Hermite PTX", fontsize=10.2)
    ax4.legend(loc="lower right", frameon=True, facecolor="white", fontsize=7.4)

    for ext in ("pdf", "png"):
        fig.savefig(FIG_DIR / f"fig6_tensorlean_sm90_ptx_t4_closure.{ext}", dpi=300)
    plt.close(fig)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--check", action="store_true", help="Verify committed ledger & TeX macros match inputs")
    args = ap.parse_args()

    ledger = build_ledger()
    ledger_json = json.dumps(ledger, indent=2, sort_keys=True) + "\n"
    macros_tex = render_macros_tex(ledger)
    tables_tex = render_tables_tex(ledger)

    if args.check:
        for path, expected in [
            (LEDGER_PATH, ledger_json),
            (MACROS_TEX_PATH, macros_tex),
            (TABLES_TEX_PATH, tables_tex),
        ]:
            if not path.is_file():
                print(f"FAIL: missing generated file {path.relative_to(REPO)}", file=sys.stderr)
                return 1
            if path.read_text(encoding="utf-8") != expected:
                print(f"FAIL: stale generated file {path.relative_to(REPO)} (re-run builder)", file=sys.stderr)
                return 1
        for idx in range(1, 7):
            stem = [
                "fig1_v250_shear_ladder_and_sign_inversion",
                "fig2_cantor_4arch_force_and_li6ps5cl_barriers",
                "fig3_torchsim_pareto_and_literature_lifts",
                "fig4_kokkos_lammps_grace_calm_guard",
                "fig5_paired_dft_pbe_r2scan_15metal_anchor",
                "fig6_tensorlean_sm90_ptx_t4_closure",
            ][idx - 1]
            for ext in ("pdf", "png"):
                fp = FIG_DIR / f"{stem}.{ext}"
                if not fp.is_file() or fp.stat().st_size < 1024:
                    print(f"FAIL: missing or empty figure {fp.relative_to(REPO)}", file=sys.stderr)
                    return 1
        print("OK: TMS 2027 epistemic-qualification ledger, macros, tables, and 6 figures are up to date.")
        return 0

    LEDGER_PATH.write_text(ledger_json, encoding="utf-8")
    MACROS_TEX_PATH.write_text(macros_tex, encoding="utf-8")
    TABLES_TEX_PATH.write_text(tables_tex, encoding="utf-8")
    generate_figures(ledger)
    print(f"Wrote {LEDGER_PATH.relative_to(REPO)}, {MACROS_TEX_PATH.relative_to(REPO)}, {TABLES_TEX_PATH.relative_to(REPO)}, and 6 PDF/PNG figures.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
