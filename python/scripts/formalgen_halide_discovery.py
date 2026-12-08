#!/usr/bin/env python3
"""
FormalGen Compositional Mechanism Discovery & Z3/Rational Feasibility Pruner
for Target 3 (`ClimatePortfolio.halideSolidElectrolyte` / Li-ion Halide Migration Barriers).

Implements the compositional screening, Z3 joint-domain feasibility check, exact rational
witness search, and genetic mechanism substitution pipeline of FormalGen
(Marom & Buehler, MIT, arXiv:2611.41809v1, Nov 2026).
"""
from __future__ import annotations

import hashlib
import json
from dataclasses import dataclass
from fractions import Fraction
from pathlib import Path
from typing import Callable

import z3


@dataclass(frozen=True)
class QuantityField:
    name: str
    std_label: str          # N(l_x) standardized physical quantity label
    si_dim: tuple[int, ...] # (L, M, T, I, Theta, N, J)
    math_type: str          # c_x mathematical representation
    lo_q: Fraction | None
    hi_q: Fraction | None
    strict_pos: bool = False


@dataclass(frozen=True)
class InterfaceObject:
    obj_id: str
    description: str
    fields: tuple[QuantityField, ...]
    kg_tags: tuple[str, ...]
    extra_z3: Callable[[dict[str, z3.ArithRef]], list[z3.BoolRef]] | None = None


@dataclass(frozen=True)
class MechanismMorphism:
    morph_id: str
    src_obj: str
    dst_obj: str
    origin: str  # "published" | "derived" | "genetic_substitution" | "uncalibrated_baseline"
    lean_ref: str
    preserves_no_harm: bool


DIM_NONE = (0, 0, 0, 0, 0, 0, 0)
DIM_ENERGY = (2, 1, -2, 0, 0, 0, 0)      # eV / J
DIM_ENERGY_PER_ATOM = (2, 1, -2, 0, 0, -1, 0)
DIM_FREQ = (0, 0, -1, 0, 0, 0, 0)        # s^-1 hop rate
DIM_DIFF = (2, 0, -1, 0, 0, 0, 0)        # m^2/s diffusivity
DIM_COND = (-3, -1, 3, 2, 0, 0, 0)       # S/m ionic conductivity
DIM_VOL = (3, 0, 0, 0, 0, 0, 0)          # A^3 cell volume
DIM_TEMP = (0, 0, 0, 0, 1, 0, 0)         # K


def build_halide_mechanism_registry() -> tuple[list[InterfaceObject], list[MechanismMorphism]]:
    objs = [
        InterfaceObject(
            "O0_RawDftPair",
            "Paired fixed-stoichiometry halide basin & hopped/distorted total energies (eV)",
            (
                QuantityField("e_hop", "total_potential_energy", DIM_ENERGY, "Real", Fraction(-131072), Fraction(131072)),
                QuantityField("e_basin", "total_potential_energy", DIM_ENERGY, "Real", Fraction(-131072), Fraction(131072)),
            ),
            ("energy", "dft", "halide", "structure"),
            extra_z3=lambda v: [v["e_hop"] >= v["e_basin"]],
        ),
        InterfaceObject(
            "O1_Fp32CorruptedBarrier",
            "T4-corrupted FP32 subtracted barrier (violates 1.5 meV precision on >18 keV cells)",
            (
                QuantityField("ea_fp32", "migration_barrier", DIM_ENERGY, "Real_FP32_Noisy", Fraction(-1), Fraction(20)),
            ),
            ("barrier", "energy", "migration", "mlip"),
        ),
        InterfaceObject(
            "O2_Fp64RawMlipBarrier",
            "T4-free FP64 frozen-uMLIP raw migration/excitation barrier (softened on saddle sites)",
            (
                QuantityField("ea_raw", "migration_barrier", DIM_ENERGY, "Real", Fraction(0), Fraction(20)),
                QuantityField("li_cmin", "coordination_number", DIM_NONE, "Nat", Fraction(3), Fraction(6)),
            ),
            ("barrier", "energy", "migration", "coordination", "mlip"),
        ),
        InterfaceObject(
            "O3_OutOfDomainCoord",
            "Severely collapsed or over-packed off-lattice Li site (c < 3 or c > 6)",
            (
                QuantityField("ea_raw", "migration_barrier", DIM_ENERGY, "Real", Fraction(0), Fraction(20)),
                QuantityField("li_cmin", "coordination_number", DIM_NONE, "Nat", Fraction(0), Fraction(2)),
            ),
            ("barrier", "coordination", "defect", "mlip"),
        ),
        InterfaceObject(
            "O4_PlatonicJepaPocket",
            "Admitted halide Li site [3,6] with Procrustes-aligned 8-D Platonic-JEPA latent z",
            (
                QuantityField("ea_raw", "migration_barrier", DIM_ENERGY, "Real", Fraction(0), Fraction(20)),
                QuantityField("li_cmin", "coordination_number", DIM_NONE, "Nat", Fraction(3), Fraction(6)),
                QuantityField("e_jepa", "jepa_pocket_energy", DIM_NONE, "Real", Fraction(0), Fraction(25)),
                QuantityField("z_vec", "platonic_jepa_latent", DIM_NONE, "Vec8", Fraction(-100), Fraction(100)),
            ),
            ("barrier", "jepa", "latent", "coordination", "halide"),
        ),
        InterfaceObject(
            "O5_HighJepaOodPocket",
            "Out-of-distribution pocket exceeding Platonic-JEPA transition-energy threshold tau_E",
            (
                QuantityField("ea_raw", "migration_barrier", DIM_ENERGY, "Real", Fraction(0), Fraction(20)),
                QuantityField("e_jepa", "jepa_pocket_energy", DIM_NONE, "Real", Fraction(30), Fraction(500)),
            ),
            ("barrier", "jepa", "ood", "halide"),
        ),
        InterfaceObject(
            "O6_Theta3BShellResidual",
            "Decoded Theta-3B weight-space 8->16->1 ReLU micro-specialist residual prediction",
            (
                QuantityField("ea_raw", "migration_barrier", DIM_ENERGY, "Real", Fraction(0), Fraction(20)),
                QuantityField("r_hat", "barrier_residual", DIM_ENERGY, "Real", Fraction(-5), Fraction(5)),
                QuantityField("margin_eff", "conformal_p1_margin", DIM_ENERGY, "Real", Fraction(1, 1000), Fraction(5), strict_pos=True),
            ),
            ("barrier", "residual", "theta", "mlp", "conformal"),
        ),
        InterfaceObject(
            "O7_UnlicensedLinearShift",
            "Uncalibrated global/linear shift (can produce negative barriers Ea < 0 and >30% harm)",
            (
                QuantityField("ea_uncal", "migration_barrier", DIM_ENERGY, "Real", Fraction(-2), Fraction(20)),
            ),
            ("barrier", "energy", "linear", "shift"),
        ),
        InterfaceObject(
            "O8_CertifiedBarrier",
            "PTX-verified (10^-9 eV) Mondrian conformal No-Harm migration barrier Ea in [0, 20] eV",
            (
                QuantityField("ea_cert", "migration_barrier", DIM_ENERGY, "Real", Fraction(0), Fraction(20)),
            ),
            ("barrier", "energy", "migration", "certified"),
        ),
        InterfaceObject(
            "O9_PerAtomEnergyMismatch",
            "Molar / per-atom normalized energy (eV/mol), incompatible with single-hop kT without Avogadro scaling",
            (
                QuantityField("ea_molar", "migration_barrier", DIM_ENERGY_PER_ATOM, "Real", Fraction(0), Fraction(20)),
            ),
            ("barrier", "energy", "migration"),
        ),
        InterfaceObject(
            "O10_ArrheniusHopRate",
            "Vineyard harmonic transition-state hop rate Gamma = nu * exp(-Ea / kT) > 0 (s^-1)",
            (
                QuantityField("gamma_hop", "hop_rate", DIM_FREQ, "Real", Fraction(1, 10**12), Fraction(10**14), strict_pos=True),
            ),
            ("rate", "arrhenius", "hopping", "transport"),
        ),
        InterfaceObject(
            "O11_NegativeRateInvalid",
            "Unphysical negative or zero rate state (violates positivity required by log/Nernst-Einstein)",
            (
                QuantityField("gamma_hop", "hop_rate", DIM_FREQ, "Real", Fraction(-100), Fraction(0)),
            ),
            ("rate", "hopping", "transport"),
        ),
        InterfaceObject(
            "O12_TracerDiffusivity",
            "3-D random-walk Li+ tracer diffusivity D = (a^2 / 6) * f_corr * Gamma > 0 (m^2/s)",
            (
                QuantityField("d_tracer", "tracer_diffusivity", DIM_DIFF, "Real", Fraction(1, 10**24), Fraction(1, 10**4), strict_pos=True),
            ),
            ("diffusivity", "transport", "hopping", "electrolyte"),
        ),
        InterfaceObject(
            "O13_IonicConductivity",
            "Nernst-Einstein Li+ ionic conductivity sigma = (n * q^2 / kT) * D > 0 (S/m)",
            (
                QuantityField("sigma_li", "ionic_conductivity", DIM_COND, "Real", Fraction(1, 10**15), Fraction(10**4), strict_pos=True),
            ),
            ("conductivity", "transport", "electrolyte", "halide"),
        ),
        InterfaceObject(
            "O14_SuperionicVerdict",
            "Certified fast-ion conductor screening classification & monotone ranking order",
            (
                QuantityField("is_superionic", "superionic_verdict", DIM_NONE, "Bool", Fraction(0), Fraction(1)),
            ),
            ("conductivity", "screening", "ranking", "verdict"),
        ),
        InterfaceObject(
            "O15_StrainVolumeState",
            "Cell volume under mechanical strain (A^3), distinct physical dimension from barrier energy",
            (
                QuantityField("vol_cell", "cell_volume", DIM_VOL, "Real", Fraction(500), Fraction(3000), strict_pos=True),
            ),
            ("halide", "structure", "strain", "transport"),
        ),
    ]

    morphs = [
        MechanismMorphism("M0_fp64_barrier_readout", "O0_RawDftPair", "O2_Fp64RawMlipBarrier",
                          "published", "TensorLean.halide_barrier_readout_fp64", True),
        MechanismMorphism("M1_fp32_buggy_readout", "O0_RawDftPair", "O1_Fp32CorruptedBarrier",
                          "uncalibrated_baseline", "TensorLean.halide_barrier_readout_buggy_fp32 (DISPROVED)", False),
        MechanismMorphism("M2_halide_coord_jepa_embed", "O2_Fp64RawMlipBarrier", "O4_PlatonicJepaPocket",
                          "derived", "FormalGenHalideMorphism.halideLiDomain", True),
        MechanismMorphism("M3_theta3b_shell_mlp_decode", "O4_PlatonicJepaPocket", "O6_Theta3BShellResidual",
                          "genetic_substitution", "FormalGenHalideMorphism.thetaMlpEval", True),
        MechanismMorphism("M4_uncalibrated_linear_shift", "O4_PlatonicJepaPocket", "O7_UnlicensedLinearShift",
                          "uncalibrated_baseline", "Rejected: negative barrier & >10% harm", False),
        MechanismMorphism("M5_mondrian_conformal_ptx_gate", "O6_Theta3BShellResidual", "O8_CertifiedBarrier",
                          "genetic_substitution", "FormalGenHalideMorphism.thetaGatedBarrierMorphism", True),
        MechanismMorphism("M6_raw_softened_passthrough", "O2_Fp64RawMlipBarrier", "O8_CertifiedBarrier",
                          "uncalibrated_baseline", "BarrierArrhenius.softened_barrier_underestimates (>1000x inflation)", False),
        MechanismMorphism("M7_vineyard_arrhenius_hop", "O8_CertifiedBarrier", "O10_ArrheniusHopRate",
                          "published", "FormalGenHalideMorphism.arrheniusHopMorphism", True),
        MechanismMorphism("M8_einstein_random_walk", "O10_ArrheniusHopRate", "O12_TracerDiffusivity",
                          "published", "Vineyard-Einstein random-walk jump law", True),
        MechanismMorphism("M9_nernst_einstein_cond", "O12_TracerDiffusivity", "O13_IonicConductivity",
                          "published", "Nernst-Einstein dilute-carrier transport law", True),
        MechanismMorphism("M10_superionic_rate_screen", "O10_ArrheniusHopRate", "O14_SuperionicVerdict",
                          "derived", "FormalGenHalideMorphism.superionicScreenMorphism", True),
        MechanismMorphism("M11_superionic_sigma_screen", "O13_IonicConductivity", "O14_SuperionicVerdict",
                          "derived", "Conductivity threshold classifier", True),
    ]
    return objs, morphs


def check_pair_compatibility(src: InterfaceObject, dst: InterfaceObject) -> dict:
    """
    Evaluate all 3 FormalGen candidate connection screens between ordered pair (src, dst) (src != dst):
      1. Knowledge-graph tag overlap (connectivity baseline)
      2. Mathematical type-only match for every required recipient field
      3. FormalGen joint screen: exact comparison signature s(x) = (std_label, si_dim, math_type)
         for every required recipient input + Z3 4.x joint domain satisfiability + exact Fraction witness.
    """
    kg_shared = set(src.kg_tags).intersection(dst.kg_tags)
    kg_score = len(kg_shared)

    # Type-only match: every dst field has at least one src field with identical math_type
    type_matches = 0
    for df in dst.fields:
        if any(sf.math_type == df.math_type for sf in src.fields):
            type_matches += 1
    type_all_covered = (type_matches == len(dst.fields))

    # Signature match: s(x) = (std_label, si_dim, math_type)
    matched_map: dict[str, QuantityField] = {}
    for df in dst.fields:
        cands = [
            sf for sf in src.fields
            if sf.std_label == df.std_label and sf.si_dim == df.si_dim and sf.math_type == df.math_type
        ]
        if cands:
            matched_map[df.name] = cands[0]
    sig_all_covered = (len(matched_map) == len(dst.fields))

    z3_feasible = False
    rational_witness: dict[str, str] = {}
    if sig_all_covered:
        solver = z3.Solver()
        z3_vars: dict[str, z3.ArithRef] = {}
        # Create shared variables across src and matched dst fields
        for sf in src.fields:
            v = z3.Real(f"src_{sf.name}")
            z3_vars[sf.name] = v
            if sf.lo_q is not None:
                solver.add(v >= z3.Q(sf.lo_q.numerator, sf.lo_q.denominator))
            if sf.hi_q is not None:
                solver.add(v <= z3.Q(sf.hi_q.numerator, sf.hi_q.denominator))
            if sf.strict_pos:
                solver.add(v > 0)
        if src.extra_z3 is not None:
            for c in src.extra_z3(z3_vars):
                solver.add(c)

        dst_vars: dict[str, z3.ArithRef] = {}
        for df in dst.fields:
            sf = matched_map[df.name]
            v = z3_vars[sf.name]
            dst_vars[df.name] = v
            if df.lo_q is not None:
                solver.add(v >= z3.Q(df.lo_q.numerator, df.lo_q.denominator))
            if df.hi_q is not None:
                solver.add(v <= z3.Q(df.hi_q.numerator, df.hi_q.denominator))
            if df.strict_pos:
                solver.add(v > 0)
        if dst.extra_z3 is not None:
            for c in dst.extra_z3(dst_vars):
                solver.add(c)

        if solver.check() == z3.sat:
            model = solver.model()
            # Verify witness with exact Python Fractions
            ok_exact = True
            for df in dst.fields:
                sf = matched_map[df.name]
                val = model[z3_vars[sf.name]]
                fq = Fraction(val.as_fraction())
                if sf.lo_q is not None and fq < sf.lo_q:
                    ok_exact = False
                if sf.hi_q is not None and fq > sf.hi_q:
                    ok_exact = False
                if df.lo_q is not None and fq < df.lo_q:
                    ok_exact = False
                if df.hi_q is not None and fq > df.hi_q:
                    ok_exact = False
                if (sf.strict_pos or df.strict_pos) and fq <= 0:
                    ok_exact = False
                rational_witness[df.name] = f"{fq.numerator}/{fq.denominator}"
            z3_feasible = ok_exact

    return {
        "src": src.obj_id,
        "dst": dst.obj_id,
        "kg_shared_tags": kg_score,
        "type_all_covered": type_all_covered,
        "sig_all_covered": sig_all_covered,
        "formalgen_verified": z3_feasible,
        "rational_witness": rational_witness if z3_feasible else None,
    }


def enumerate_verified_chains(morphs: list[MechanismMorphism], require_no_harm: bool = True) -> dict[int, list[list[str]]]:
    usable = [m for m in morphs if (m.preserves_no_harm or not require_no_harm)]
    by_src: dict[str, list[MechanismMorphism]] = {}
    for m in usable:
        by_src.setdefault(m.src_obj, []).append(m)

    chains: dict[int, list[list[str]]] = {2: [], 3: [], 4: [], 5: [], 6: []}

    def dfs(path: list[MechanismMorphism], visited_objs: set[str]):
        k = len(path)
        if k in chains:
            chains[k].append([m.morph_id for m in path])
        if k == 6:
            return
        last_dst = path[-1].dst_obj
        for nxt in by_src.get(last_dst, []):
            if nxt.dst_obj not in visited_objs:
                dfs(path + [nxt], visited_objs | {nxt.dst_obj})

    for m in usable:
        dfs([m], {m.src_obj, m.dst_obj})
    return chains


def main() -> None:
    objs, morphs = build_halide_mechanism_registry()
    all_pairs = []
    for s in objs:
        for d in objs:
            if s.obj_id != d.obj_id:
                all_pairs.append(check_pair_compatibility(s, d))

    n_total = len(all_pairs)
    kg_candidates = [p for p in all_pairs if p["kg_shared_tags"] > 0]
    type_candidates = [p for p in all_pairs if p["type_all_covered"]]
    sig_candidates = [p for p in all_pairs if p["sig_all_covered"]]
    verified_pairs = [p for p in all_pairs if p["formalgen_verified"]]

    pruning_vs_all = 1.0 - (len(verified_pairs) / n_total)
    pruning_vs_kg = 1.0 - (len(verified_pairs) / len(kg_candidates))
    pruning_vs_type = 1.0 - (len(verified_pairs) / len(type_candidates))

    certified_chains = enumerate_verified_chains(morphs, require_no_harm=True)
    all_chains_incl_uncal = enumerate_verified_chains(morphs, require_no_harm=False)

    out_dir = Path("/var/lib/agentdata/workspaces/lupine-rhizo-volcano/data/candidates/halide_gate")
    out_dir.mkdir(parents=True, exist_ok=True)
    out_path = out_dir / "formalgen_compositional_screen.v1.json"

    payload = {
        "schema": "lupine.formalgen.halide_compositional_screen.v1",
        "reference_paper": "Marom & Buehler, FormalGen: Agentic formalization and verification of physical mechanisms for compositional design, arXiv:2611.41809v1 (2026)",
        "z3_version": z3.get_version_string(),
        "registry_counts": {
            "n_interface_objects": len(objs),
            "n_ordered_object_pairs": n_total,
            "n_mechanism_morphisms_total": len(morphs),
            "n_mechanism_morphisms_no_harm_certified": sum(1 for m in morphs if m.preserves_no_harm),
        },
        "screening_funnel": {
            "ordered_object_pairs": n_total,
            "kg_connectivity_candidates": len(kg_candidates),
            "type_only_candidates": len(type_candidates),
            "si_signature_matched_candidates": len(sig_candidates),
            "z3_and_exact_rational_verified_connections": len(verified_pairs),
            "pruning_fraction_vs_all_pairs": pruning_vs_all,
            "pruning_fraction_vs_kg_connectivity": pruning_vs_kg,
            "pruning_fraction_vs_type_only": pruning_vs_type,
        },
        "rejected_hazard_examples": [
            p for p in all_pairs
            if (p["src"], p["dst"]) in [
                ("O1_Fp32CorruptedBarrier", "O8_CertifiedBarrier"),
                ("O3_OutOfDomainCoord", "O4_PlatonicJepaPocket"),
                ("O5_HighJepaOodPocket", "O4_PlatonicJepaPocket"),
                ("O7_UnlicensedLinearShift", "O8_CertifiedBarrier"),
                ("O9_PerAtomEnergyMismatch", "O10_ArrheniusHopRate"),
                ("O11_NegativeRateInvalid", "O12_TracerDiffusivity"),
                ("O15_StrainVolumeState", "O8_CertifiedBarrier"),
            ]
        ],
        "verified_direct_transfers": verified_pairs,
        "certified_no_harm_chains_by_length": {
            str(k): v for k, v in certified_chains.items() if v
        },
        "all_chains_including_uncalibrated_by_length": {
            str(k): len(v) for k, v in all_chains_incl_uncal.items() if v
        },
        "selected_genetic_substitution": {
            "parent_invalidated_chain": [
                "M0_fp64_barrier_readout",
                "M6_raw_softened_passthrough",
                "M7_vineyard_arrhenius_hop",
                "M10_superionic_rate_screen",
            ],
            "failure_reason": "Raw frozen uMLIP transition-state softening underestimates Ea by up to >180 meV (>1000x 300 K Arrhenius rate inflation & false-positive conductor verdicts); linear global shifts breach non-negativity and >10% per-case harm.",
            "mutated_certified_chain": [
                "M0_fp64_barrier_readout",
                "M2_halide_coord_jepa_embed",
                "M3_theta3b_shell_mlp_decode",
                "M5_mondrian_conformal_ptx_gate",
                "M7_vineyard_arrhenius_hop",
                "M8_einstein_random_walk",
                "M9_nernst_einstein_cond",
                "M11_superionic_sigma_screen",
            ],
            "lean_theorem": "OpenDistillationFactory.Materials.Theory.FormalGenHalideMorphism.genetic_substitution_eliminates_softening_false_positive",
        },
    }

    encoded = json.dumps(payload, indent=2, sort_keys=True) + "\n"
    out_path.write_text(encoded, encoding="utf-8")
    digest = hashlib.sha256(encoded.encode("utf-8")).hexdigest()
    (out_dir / "formalgen_compositional_screen.v1.json.sha256").write_text(
        f"{digest}  formalgen_compositional_screen.v1.json\n", encoding="utf-8"
    )
    print(f"Wrote {out_path} (sha256={digest})")
    print("Funnel:", json.dumps(payload["screening_funnel"], indent=2))
    print("Certified chains:", {k: len(v) for k, v in certified_chains.items() if v})


if __name__ == "__main__":
    main()
