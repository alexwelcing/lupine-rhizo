"""Staging-cycle tests for nightly evidence-to-ontology feedback."""

from __future__ import annotations

import json
import shutil
import sqlite3
import sys
import tempfile
import unittest
from pathlib import Path

from tools.nightly_ontology_feedback import build_feedback_plan, render_feedback_sql
from tools.run_nightly_cycle import run_cycle

ROOT = Path(__file__).resolve().parents[2]
MIGRATIONS = ROOT / "glim-think" / "migrations"
BUNDLE_A = "sha256:" + "a" * 64
BUNDLE_B = "sha256:" + "b" * 64


def apply_migrations(connection: sqlite3.Connection) -> None:
    connection.execute("PRAGMA foreign_keys = ON")
    for path in sorted(MIGRATIONS.glob("*.sql")):
        connection.executescript(path.read_text(encoding="utf-8"))


def hypothesis(
    chain: str,
    acceptance: str,
    *,
    readiness: str = "L",
    metric: str = "barrier_mae",
    predicate: str = "barrier_mae_mev<=40",
) -> dict:
    return {
        "source": {
            "arxiv_id": "2601.00001",
            "openalex_id": None,
            "ss_id": None,
            "doi": None,
            "url": "https://arxiv.org/abs/2601.00001",
            "asOf": "2026-08-01",
        },
        "claim_text": f"Test {chain} with dated, defined evidence.",
        "bindings": {
            "errorTypes": ["T2"],
            "materialClasses": ["MC4"],
            "chains": [chain],
            "acceptanceTests": [acceptance],
        },
        "epistemicMarker": "PRP",
        "readiness": readiness,
        "confidence": "Medium",
        "proposedExperiment": {
            "metric": metric,
            "predicate": predicate,
            "estimated_cells": 4,
            "estimated_gpu_hours": 1,
        },
        "status": "proposed",
    }


def bundle(bundle_id: str, *, outcome: str, campaign: str, status: str) -> dict:
    return {
        "bundle_id": bundle_id,
        "claim_predicate": "barrier_mae_mev<=40",
        "epistemic_status": status,
        "scope": {"structures": ["fcc"], "chemistries": ["Ni"], "properties": ["barrier"], "conditions": {}},
        "evidence_refs": [
            {
                "campaign": campaign,
                "campaign_manifest": "campaigns/v1/staging.json",
                "campaign_manifest_hash": "sha256:" + "c" * 64,
                "run_id": f"run-{campaign}",
                "artifact": "data/staging.json",
                "artifact_hash": "sha256:" + "d" * 64,
                "thresholds_version": "v1",
            }
        ],
        "provenance": {
            "agent": "staging-runner",
            "human": "preregistered-fixture",
            "timestamp": "2026-08-01T01:00:00Z",
            "preregistration_id": "prereg.staging.v1",
        },
        "measurements": [
            {
                "metric": "barrier_mae",
                "value": 30 if outcome == "pass" else 70,
                "unit": "meV",
                "acceptance_test": {
                    "comparator": "less_than_or_equal",
                    "threshold": 40,
                    "outcome": outcome,
                },
                "sample_count": 4,
            }
        ],
        "supersedes": [],
    }


class NightlyFeedbackTests(unittest.TestCase):
    def test_runner_executes_ingest_assumption_and_runtime_gate_stages(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "repo"
            for name in ("registry", "evidence", "campaigns", "config"):
                source = ROOT / name
                if source.is_dir():
                    import shutil

                    shutil.copytree(source, root / name)
            import shutil

            fixture = root / "python" / "tests" / "fixtures" / "round4_ingest"
            shutil.copytree(
                ROOT / "python" / "tests" / "fixtures" / "round4_ingest",
                fixture,
            )
            output = root / "nightly-output"

            result = run_cycle(
                root=root,
                campaigns=[
                    {
                        "manifest": fixture / "manifest.json",
                        "measurements": fixture / "measurements.jsonl",
                    }
                ],
                output_dir=output,
            )

            self.assertEqual(len(result["ingested_bundle_ids"]), 2)
            self.assertGreater(
                len(result["sync_candidate_bundle_ids"]),
                len(result["ingested_bundle_ids"]),
            )
            self.assertTrue(
                set(result["ingested_bundle_ids"]).issubset(
                    result["sync_candidate_bundle_ids"]
                )
            )
            self.assertTrue((output / "runtime-gates.json").is_file())
            self.assertTrue((output / "ingested-bundles.json").is_file())
            self.assertTrue((output / "sync-candidates.json").is_file())
            regenerated = json.loads((root / "registry" / "assumptions.v1.json").read_text())
            self.assertGreater(len(regenerated["assumptions"]), 0)

    def test_full_staging_cycle_supersedes_refuted_hypothesis_and_prioritizes_gap(self) -> None:
        ontology = {
            "discoveryChains": [
                {"id": "C1", "readiness": "L"},
                {"id": "C2", "readiness": "L"},
            ],
            "acceptanceTests": [
                {"id": "Z1", "chain": "C1"},
                {"id": "Z2", "chain": "C2"},
            ],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "refuted",
                    "evidence": [{"bundle_id": BUNDLE_A, "epistemic_status": "negative"}],
                }
            ]
        }
        hypotheses = [
            {"literature_hypothesis_id": "hyp.refuted", "contract_json": hypothesis("C1", "Z1")},
            {"literature_hypothesis_id": "hyp.gap", "contract_json": hypothesis("C2", "Z2")},
        ]
        evidence = {BUNDLE_A: bundle(BUNDLE_A, outcome="fail", campaign="c1", status="negative")}

        plan = build_feedback_plan(
            ontology=ontology,
            assumptions=assumptions,
            evidence_by_id=evidence,
            hypotheses=hypotheses,
            new_bundle_ids={BUNDLE_A},
            as_of="2026-08-01",
        )

        self.assertEqual(plan["updates"][0]["hypothesis_id"], "hyp.refuted")
        self.assertEqual(plan["updates"][0]["to_status"], "superseded")
        self.assertEqual(plan["updates"][0]["evidence_bundle_id"], BUNDLE_A)
        self.assertEqual([row["hypothesis_id"] for row in plan["queue"]], ["hyp.gap"])
        self.assertEqual(plan["queue"][0]["chain_priority"], 2)
        self.assertIn("hyp.refuted", plan["digest_markdown"])
        self.assertIn("hyp.gap", plan["digest_markdown"])

    def test_dated_untyped_negative_bundle_supersedes_refuted_hypothesis(self) -> None:
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "refuted",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "negative"}
                    ],
                }
            ]
        }
        negative = bundle(
            BUNDLE_A,
            outcome="fail",
            campaign="one",
            status="negative",
        )
        del negative["measurements"]

        plan = build_feedback_plan(
            ontology=ontology,
            assumptions=assumptions,
            evidence_by_id={BUNDLE_A: negative},
            hypotheses=[
                {
                    "literature_hypothesis_id": "hyp.untyped-negative",
                    "contract_json": hypothesis("C1", "Z1"),
                }
            ],
            new_bundle_ids={BUNDLE_A},
            as_of="2026-08-01",
        )

        self.assertEqual(len(plan["updates"]), 1)
        self.assertEqual(plan["updates"][0]["to_status"], "superseded")
        self.assertEqual(plan["updates"][0]["evidence_bundle_id"], BUNDLE_A)

    def test_fresh_bundle_is_synced_to_d1_even_without_a_hypothesis_transition(self) -> None:
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "supported",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "confirmatory"}
                    ],
                }
            ]
        }
        evidence = {
            BUNDLE_A: bundle(
                BUNDLE_A,
                outcome="pass",
                campaign="one",
                status="confirmatory",
            )
        }

        plan = build_feedback_plan(
            ontology=ontology,
            assumptions=assumptions,
            evidence_by_id=evidence,
            hypotheses=[
                {
                    "literature_hypothesis_id": "hyp.already-ready",
                    "contract_json": hypothesis("C1", "Z1", readiness="M"),
                }
            ],
            new_bundle_ids={BUNDLE_A},
            as_of="2026-08-01",
        )

        self.assertEqual(plan["updates"], [])
        self.assertEqual(
            [row["bundle_id"] for row in plan["evidence"]],
            [BUNDLE_A],
        )

    def test_readiness_requires_dated_defined_new_evidence_and_two_independent_demonstrations_for_h(self) -> None:
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "supported",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "confirmatory"},
                        {"bundle_id": BUNDLE_B, "epistemic_status": "confirmatory"},
                    ],
                }
            ]
        }
        evidence = {
            BUNDLE_A: bundle(BUNDLE_A, outcome="pass", campaign="one", status="confirmatory"),
            BUNDLE_B: bundle(BUNDLE_B, outcome="pass", campaign="two", status="confirmatory"),
        }
        hypotheses = [
            {"literature_hypothesis_id": "hyp.ready", "contract_json": hypothesis("C1", "Z1")}
        ]

        plan = build_feedback_plan(
            ontology=ontology,
            assumptions=assumptions,
            evidence_by_id=evidence,
            hypotheses=hypotheses,
            new_bundle_ids={BUNDLE_B},
            as_of="2026-08-01",
        )

        self.assertEqual(plan["updates"][0]["to_readiness"], "H")
        self.assertEqual(plan["updates"][0]["evidence_bundle_id"], BUNDLE_B)
        self.assertEqual(plan["queue"], [])

    def test_readiness_rejects_an_asserted_outcome_that_disagrees_with_the_measurement(self) -> None:
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "supported",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "confirmatory"}
                    ],
                }
            ]
        }
        inconsistent = bundle(
            BUNDLE_A,
            outcome="pass",
            campaign="one",
            status="confirmatory",
        )
        inconsistent["measurements"][0]["value"] = 70

        with self.assertRaisesRegex(ValueError, "asserted acceptance outcome"):
            build_feedback_plan(
                ontology=ontology,
                assumptions=assumptions,
                evidence_by_id={BUNDLE_A: inconsistent},
                hypotheses=[
                    {
                        "literature_hypothesis_id": "hyp.inconsistent",
                        "contract_json": hypothesis("C1", "Z1"),
                    }
                ],
                new_bundle_ids={BUNDLE_A},
                as_of="2026-08-01",
            )

    def test_sign_skew_bundle_yields_typed_outcomes_without_promoting_barrier_predicate(self) -> None:
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "supported",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "confirmatory"}
                    ],
                }
            ]
        }
        skew = bundle(BUNDLE_A, outcome="pass", campaign="one", status="confirmatory")
        skew["claim_predicate"] = "signed_error_positive_fraction>0.5"
        skew["measurements"] = [
            {
                "metric": "signed_error_positive",
                "value": 0.9545,
                "unit": "fraction",
                "acceptance_test": {
                    "comparator": "greater_than",
                    "threshold": 0.5,
                    "outcome": "pass",
                },
                "sample_count": 22,
            },
            {
                "metric": "median_signed_error",
                "value": 460.14,
                "unit": "meV",
                "acceptance_test": {
                    "comparator": "greater_than_or_equal",
                    "threshold": 400,
                    "outcome": "pass",
                },
                "sample_count": 22,
            },
            {
                "metric": "median_signed_error",
                "value": 460.14,
                "unit": "meV",
                "acceptance_test": {
                    "comparator": "less_than_or_equal",
                    "threshold": 600,
                    "outcome": "pass",
                },
                "sample_count": 22,
            },
        ]

        plan = build_feedback_plan(
            ontology=ontology,
            assumptions=assumptions,
            evidence_by_id={BUNDLE_A: skew},
            hypotheses=[
                {
                    "literature_hypothesis_id": "hyp.sign-skew",
                    "contract_json": hypothesis("C1", "Z1"),
                }
            ],
            new_bundle_ids={BUNDLE_A},
            as_of="2026-08-01",
        )

        # The skew receipt is dated and defined, but it must not count as a passing
        # barrier_mae_mev<=40 demonstration for the bound hypothesis.
        self.assertEqual(plan["updates"], [])

    def test_sign_skew_bundle_rejects_an_asserted_outcome_that_disagrees(self) -> None:
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "supported",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "confirmatory"}
                    ],
                }
            ]
        }
        skew = bundle(BUNDLE_A, outcome="pass", campaign="one", status="confirmatory")
        skew["claim_predicate"] = "signed_error_positive_fraction>0.5"
        skew["measurements"] = [
            {
                "metric": "signed_error_positive",
                "value": 0.4,
                "unit": "fraction",
                "acceptance_test": {
                    "comparator": "greater_than",
                    "threshold": 0.5,
                    "outcome": "pass",
                },
                "sample_count": 22,
            }
        ]

        with self.assertRaisesRegex(ValueError, "asserted acceptance outcome"):
            build_feedback_plan(
                ontology=ontology,
                assumptions=assumptions,
                evidence_by_id={BUNDLE_A: skew},
                hypotheses=[
                    {
                        "literature_hypothesis_id": "hyp.sign-skew-inconsistent",
                        "contract_json": hypothesis("C1", "Z1"),
                    }
                ],
                new_bundle_ids={BUNDLE_A},
                as_of="2026-08-01",
            )

    def test_negative_barrier_receipt_does_not_supersede_the_sign_skew_hypothesis(self) -> None:
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "refuted",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "negative"}
                    ],
                }
            ]
        }
        negative = bundle(BUNDLE_A, outcome="fail", campaign="one", status="negative")
        del negative["measurements"]

        plan = build_feedback_plan(
            ontology=ontology,
            assumptions=assumptions,
            evidence_by_id={BUNDLE_A: negative},
            hypotheses=[
                {
                    "literature_hypothesis_id": "hyp.cross-predicate-negative",
                    "contract_json": hypothesis(
                        "C1",
                        "Z1",
                        metric="signed_error_positive",
                        predicate="signed_error_positive_fraction>0.5",
                    ),
                }
            ],
            new_bundle_ids={BUNDLE_A},
            as_of="2026-08-01",
        )

        self.assertEqual(plan["updates"], [])

    def test_h_readiness_counts_distinct_dataset_fingerprints_not_campaigns(self, tmp_path=None) -> None:
        import tempfile

        import tools.nightly_ontology_feedback as feedback_module

        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        artifact_root = Path(temporary.name)
        original_root = feedback_module._REPO_ROOT
        self.addCleanup(setattr, feedback_module, "_REPO_ROOT", original_root)
        feedback_module._REPO_ROOT = artifact_root
        canonical_dir = artifact_root / "data" / "candidates"
        canonical_dir.mkdir(parents=True, exist_ok=True)
        (canonical_dir / "z1-union-campaign.json").write_text(
            json.dumps(
                {
                    "per_path": [
                        {
                            "path_index": 0,
                            "path_id": "mp-canonical_0_0_0_0_0",
                            "reference_barrier_ev": 9.99,
                            "per_model": {
                                "chgnet": {"vasp_signed_error_mev": 999.0, "complete": True}
                            },
                            "models_missing": {},
                        }
                    ]
                }
            )
        )
        manifest_dir = artifact_root / "campaigns" / "v1"
        manifest_dir.mkdir(parents=True)
        (manifest_dir / "staging.json").write_text(
            json.dumps(
                {
                    "available_models": [
                        {"model_id": model}
                        for model in ("chgnet", "mace-mp-medium", "mace-mp-small", "mace-mpa-0-medium")
                    ]
                }
            )
        )
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "supported",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "confirmatory"},
                        {"bundle_id": BUNDLE_B, "epistemic_status": "confirmatory"},
                    ],
                }
            ]
        }

        def write_artifact(name: str, value: float) -> str:
            rows = [
                {
                    "path_index": index,
                    "path_id": f"mp-{1000 + index}_0_0_0_0_0",
                    "chemical_system": f"Chem-{index}",
                    "model": model,
                    "status": "measured",
                    "signed_error_mev": value,
                }
                for index in range(22)
                for model in ("chgnet", "mace-mp-medium", "mace-mp-small", "mace-mpa-0-medium")
            ]
            (artifact_root / name).write_text(json.dumps({"per_row": rows}))
            return feedback_module._artifact_fingerprint(artifact_root / name)

        import hashlib as _hashlib

        def write_manifest(name: str, value: float, campaign_id: str) -> tuple[str, str]:
            models = ("chgnet", "mace-mp-medium", "mace-mp-small", "mace-mpa-0-medium")
            locked_source = {
                "per_path": [
                    {
                        "path_index": index,
                        "path_id": f"mp-{1000 + index}_0_0_0_0_0",
                        "chemical_system": f"Chem-{index}",
                        "reference_barrier_ev": round(5.0 + index * 0.01, 9),
                        "per_model": {
                            model: {"vasp_signed_error_mev": value, "complete": True}
                            for model in models
                        },
                        "models_missing": {},
                    }
                    for index in range(22)
                ]
            }
            locked_bytes = json.dumps(locked_source).encode()
            (artifact_root / f"locked-{name}").write_bytes(locked_bytes)
            panel_bytes = json.dumps(
                {"paths": [{"path_id": f"mp-{1000 + index}_0_0_0_0_0", "chemical_system": f"Chem-{index}"} for index in range(22)]}
            ).encode()
            (artifact_root / f"panel-{name}").write_bytes(panel_bytes)
            document = {
                "campaign_id": campaign_id,
                "acceptance_test": {
                    "metric": "signed_error_positive",
                    "operator": "gt",
                    "threshold": 0.5,
                    "unit": "fraction",
                },
                "execution": {
                    "candidate_panel": {
                        "path": f"panel-{name}",
                        "sha256": "sha256:" + _hashlib.sha256(panel_bytes).hexdigest(),
                    }
                },
                "available_models": [
                        {
                            "model_id": model,
                            "artifact_hash": {
                                "chgnet": "sha256:27dbc19f3fa710bbb58b6f5e64e0fde5a6941edcb538f92d228b2d90e93f8890",
                                "mace-mp-small": "sha256:c69cbc43286d05a8e9974412a4fb5f4e28405f92ac15287537263475dfc3c694",
                                "mace-mp-medium": "sha256:1d80b5c4898b2d22d73dc82b17e1cabe1111d9cd6be4c2a7403dea6fa0ac83f3",
                                "mace-mpa-0-medium": "sha256:59b5d1db18664525ad20358fe381b7ba71bdb260c8a3d6bbfe5fb5201e3be0d9",
                            }[model],
                            "version": {
                                "chgnet": "chgnet 0.4.2",
                                "mace-mp-small": "mace-torch 0.3.16 / small",
                                "mace-mp-medium": "mace-torch 0.3.16 / medium",
                                "mace-mpa-0-medium": "mace-torch 0.3.16 / mpa-0 medium",
                            }[model],
                        }
                        for model in models
                    ],
                "preregistration": {
                    "recorded_inputs": [
                        {
                            "path": f"locked-{name}",
                            "sha256": "sha256:" + _hashlib.sha256(locked_bytes).hexdigest(),
                        }
                    ]
                },
            }
            payload = json.dumps(document, ensure_ascii=False, separators=(",", ":"), sort_keys=True).encode()
            document["content_hash"] = "sha256:" + _hashlib.sha256(payload).hexdigest()
            raw = json.dumps(document).encode()
            manifest_dir = artifact_root / "campaigns" / "v1"
            manifest_dir.mkdir(parents=True, exist_ok=True)
            (manifest_dir / name).write_bytes(raw)
            registry_file = artifact_root / "registry" / "campaigns.v1.json"
            registry_file.parent.mkdir(parents=True, exist_ok=True)
            registry = (
                json.loads(registry_file.read_text())
                if registry_file.exists()
                else {"campaigns": []}
            )
            registry["campaigns"].append(
                {"campaign_id": campaign_id, "content_hash": document["content_hash"]}
            )
            registry_file.write_text(json.dumps(registry))
            return f"campaigns/v1/{name}", "sha256:" + _hashlib.sha256(raw).hexdigest()

        manifest_one, manifest_one_hash = write_manifest("staging-one.json", 500.0, "campaign-one")
        manifest_two, manifest_two_hash = write_manifest("staging-two.json", 520.0, "campaign-two")

        def skew(bundle_id: str, campaign: str, fingerprint: str, artifact_name: str, median: float, manifest: str = "", manifest_hash: str = "") -> dict:
            receipt = bundle(BUNDLE_A, outcome="pass", campaign=campaign, status="confirmatory")
            receipt["bundle_id"] = bundle_id
            receipt["claim_predicate"] = "signed_error_positive_fraction>0.5"
            receipt["evidence_refs"][0]["artifact"] = artifact_name
            receipt["evidence_refs"][0]["artifact_hash"] = (
                "sha256:" + _hashlib.sha256((artifact_root / artifact_name).read_bytes()).hexdigest()
            )
            if manifest:
                receipt["evidence_refs"][0]["campaign_manifest"] = manifest
                receipt["evidence_refs"][0]["campaign_manifest_hash"] = manifest_hash
            receipt["measurements"] = [
                {
                    "metric": "signed_error_positive",
                    "value": 1.0,
                    "unit": "fraction",
                    "acceptance_test": {"comparator": "greater_than", "threshold": 0.5, "outcome": "pass"},
                    "sample_count": 22,
                },
                {
                    "metric": "median_signed_error",
                    "value": median,
                    "unit": "meV",
                    "acceptance_test": {"comparator": "greater_than_or_equal", "threshold": 400, "outcome": "pass"},
                    "sample_count": 22,
                },
                {
                    "metric": "median_signed_error",
                    "value": median,
                    "unit": "meV",
                    "acceptance_test": {"comparator": "less_than_or_equal", "threshold": 600, "outcome": "pass"},
                    "sample_count": 22,
                },
            ]
            receipt["evidence_refs"][0]["dataset_fingerprint"] = fingerprint
            return receipt

        fingerprint_one = write_artifact("art-one.json", 500.0)
        fingerprint_two = write_artifact("art-two.json", 520.0)

        hypothesis_row = {
            "literature_hypothesis_id": "hyp.sign-skew-h-grade",
            "contract_json": hypothesis(
                "C1", "Z1", readiness="M",
                metric="signed_error_positive",
                predicate="signed_error_positive_fraction>0.5",
            ),
        }
        same_dataset = {
            BUNDLE_A: skew(BUNDLE_A, "campaign-one", fingerprint_one, "art-one.json", 500.0, manifest_one, manifest_one_hash),
            BUNDLE_B: skew(BUNDLE_B, "campaign-two", fingerprint_one, "art-one.json", 500.0, manifest_one, manifest_one_hash),
        }
        plan = build_feedback_plan(
            ontology=ontology,
            assumptions=assumptions,
            evidence_by_id=same_dataset,
            hypotheses=[hypothesis_row],
            new_bundle_ids={BUNDLE_A, BUNDLE_B},
            as_of="2026-08-01",
        )
        self.assertEqual(plan["updates"], [])

        two_refs_one_bundle = skew(BUNDLE_A, "campaign-one", fingerprint_one, "art-one.json", 500.0, manifest_one, manifest_one_hash)
        two_refs_one_bundle["evidence_refs"].append(
            dict(two_refs_one_bundle["evidence_refs"][0], dataset_fingerprint=fingerprint_two)
        )
        single_bundle_assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "supported",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "confirmatory"},
                    ],
                }
            ]
        }
        plan = build_feedback_plan(
            ontology=ontology,
            assumptions=single_bundle_assumptions,
            evidence_by_id={BUNDLE_A: two_refs_one_bundle},
            hypotheses=[hypothesis_row],
            new_bundle_ids={BUNDLE_A},
            as_of="2026-08-01",
        )
        self.assertEqual(plan["updates"], [])

        duplicated_artifact = artifact_root / "art-dupe.json"
        duplicated_artifact.write_text(
            json.dumps(
                {
                    "per_row": [
                        {
                            "path_index": 0,
                            "path_id": "mp-1000_0_0_0_0_0",
                            "model": "chgnet",
                            "status": "measured",
                            "signed_error_mev": 500.0,
                        }
                    ]
                    * 2
                }
            )
        )
        self.assertIsNone(feedback_module._artifact_fingerprint(duplicated_artifact))

        fabricated = skew(BUNDLE_A, "campaign-one", "sha256:" + "a" * 64, "art-one.json", 500.0, manifest_one, manifest_one_hash)
        plan = build_feedback_plan(
            ontology=ontology,
            assumptions=single_bundle_assumptions,
            evidence_by_id={BUNDLE_A: fabricated},
            hypotheses=[hypothesis_row],
            new_bundle_ids={BUNDLE_A},
            as_of="2026-08-01",
        )
        self.assertEqual(plan["updates"], [])

        distinct_datasets = {
            BUNDLE_A: skew(BUNDLE_A, "campaign-one", fingerprint_one, "art-one.json", 500.0, manifest_one, manifest_one_hash),
            BUNDLE_B: skew(BUNDLE_B, "campaign-two", fingerprint_two, "art-two.json", 520.0, manifest_two, manifest_two_hash),
        }
        plan = build_feedback_plan(
            ontology=ontology,
            assumptions=assumptions,
            evidence_by_id=distinct_datasets,
            hypotheses=[hypothesis_row],
            new_bundle_ids={BUNDLE_A, BUNDLE_B},
            as_of="2026-08-01",
        )
        self.assertEqual(len(plan["updates"]), 1)
        self.assertEqual(plan["updates"][0]["to_readiness"], "H")

    def test_mislabeled_negative_receipt_with_passing_suite_does_not_supersede(self) -> None:
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "refuted",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "negative"}
                    ],
                }
            ]
        }
        mislabeled = bundle(BUNDLE_A, outcome="pass", campaign="one", status="negative")
        mislabeled["claim_predicate"] = "signed_error_positive_fraction>0.5"
        mislabeled["measurements"] = [
            {
                "metric": "signed_error_positive",
                "value": 0.9545,
                "unit": "fraction",
                "acceptance_test": {
                    "comparator": "greater_than",
                    "threshold": 0.5,
                    "outcome": "pass",
                },
                "sample_count": 22,
            },
            {
                "metric": "median_signed_error",
                "value": 460.14,
                "unit": "meV",
                "acceptance_test": {
                    "comparator": "greater_than_or_equal",
                    "threshold": 400,
                    "outcome": "pass",
                },
                "sample_count": 22,
            },
            {
                "metric": "median_signed_error",
                "value": 460.14,
                "unit": "meV",
                "acceptance_test": {
                    "comparator": "less_than_or_equal",
                    "threshold": 600,
                    "outcome": "pass",
                },
                "sample_count": 22,
            },
        ]

        plan = build_feedback_plan(
            ontology=ontology,
            assumptions=assumptions,
            evidence_by_id={BUNDLE_A: mislabeled},
            hypotheses=[
                {
                    "literature_hypothesis_id": "hyp.mislabeled-negative",
                    "contract_json": hypothesis(
                        "C1",
                        "Z1",
                        metric="signed_error_positive",
                        predicate="signed_error_positive_fraction>0.5",
                    ),
                }
            ],
            new_bundle_ids={BUNDLE_A},
            as_of="2026-08-01",
        )

        self.assertEqual(plan["updates"], [])

    def test_negative_sign_skew_receipt_supersedes_the_sign_skew_hypothesis(self) -> None:
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "refuted",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "negative"}
                    ],
                }
            ]
        }
        negative = bundle(BUNDLE_A, outcome="fail", campaign="one", status="negative")
        negative["claim_predicate"] = "signed_error_positive_fraction>0.5"
        del negative["measurements"]

        plan = build_feedback_plan(
            ontology=ontology,
            assumptions=assumptions,
            evidence_by_id={BUNDLE_A: negative},
            hypotheses=[
                {
                    "literature_hypothesis_id": "hyp.own-predicate-negative",
                    "contract_json": hypothesis(
                        "C1",
                        "Z1",
                        metric="signed_error_positive",
                        predicate="signed_error_positive_fraction>0.5",
                    ),
                }
            ],
            new_bundle_ids={BUNDLE_A},
            as_of="2026-08-01",
        )

        self.assertEqual(len(plan["updates"]), 1)
        self.assertEqual(plan["updates"][0]["to_status"], "superseded")
        self.assertEqual(plan["updates"][0]["evidence_bundle_id"], BUNDLE_A)

    def test_permissive_auxiliary_median_thresholds_are_rejected(self) -> None:
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "supported",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "confirmatory"}
                    ],
                }
            ]
        }
        skew = bundle(BUNDLE_A, outcome="pass", campaign="one", status="confirmatory")
        skew["claim_predicate"] = "signed_error_positive_fraction>0.5"
        skew["measurements"] = [
            {
                "metric": "signed_error_positive",
                "value": 0.9545,
                "unit": "fraction",
                "acceptance_test": {
                    "comparator": "greater_than",
                    "threshold": 0.5,
                    "outcome": "pass",
                },
                "sample_count": 22,
            },
            {
                "metric": "median_signed_error",
                "value": 460.14,
                "unit": "meV",
                "acceptance_test": {
                    "comparator": "greater_than_or_equal",
                    "threshold": 300,
                    "outcome": "pass",
                },
                "sample_count": 22,
            },
        ]

        with self.assertRaisesRegex(ValueError, "outside the frozen acceptance suite"):
            build_feedback_plan(
                ontology=ontology,
                assumptions=assumptions,
                evidence_by_id={BUNDLE_A: skew},
                hypotheses=[
                    {
                        "literature_hypothesis_id": "hyp.permissive-aux",
                        "contract_json": hypothesis(
                            "C1",
                            "Z1",
                            metric="signed_error_positive",
                            predicate="signed_error_positive_fraction>0.5",
                        ),
                    }
                ],
                new_bundle_ids={BUNDLE_A},
                as_of="2026-08-01",
            )

    def test_incomplete_acceptance_suite_is_rejected(self) -> None:
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "supported",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "confirmatory"}
                    ],
                }
            ]
        }
        skew = bundle(BUNDLE_A, outcome="pass", campaign="one", status="confirmatory")
        skew["claim_predicate"] = "signed_error_positive_fraction>0.5"
        skew["measurements"] = [
            {
                "metric": "signed_error_positive",
                "value": 0.9545,
                "unit": "fraction",
                "acceptance_test": {
                    "comparator": "greater_than",
                    "threshold": 0.5,
                    "outcome": "pass",
                },
                "sample_count": 22,
            },
            {
                "metric": "median_signed_error",
                "value": 720.0,
                "unit": "meV",
                "acceptance_test": {
                    "comparator": "greater_than_or_equal",
                    "threshold": 400,
                    "outcome": "pass",
                },
                "sample_count": 22,
            },
        ]

        with self.assertRaisesRegex(ValueError, "incomplete acceptance suite"):
            build_feedback_plan(
                ontology=ontology,
                assumptions=assumptions,
                evidence_by_id={BUNDLE_A: skew},
                hypotheses=[
                    {
                        "literature_hypothesis_id": "hyp.incomplete-suite",
                        "contract_json": hypothesis(
                            "C1",
                            "Z1",
                            metric="signed_error_positive",
                            predicate="signed_error_positive_fraction>0.5",
                        ),
                    }
                ],
                new_bundle_ids={BUNDLE_A},
                as_of="2026-08-01",
            )

    def test_sign_skew_receipt_promotes_the_sign_skew_hypothesis(self) -> None:
        import tempfile

        import tools.nightly_ontology_feedback as feedback_module

        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        artifact_root = Path(temporary.name)
        original_root = feedback_module._REPO_ROOT
        self.addCleanup(setattr, feedback_module, "_REPO_ROOT", original_root)
        feedback_module._REPO_ROOT = artifact_root
        canonical_dir = artifact_root / "data" / "candidates"
        canonical_dir.mkdir(parents=True, exist_ok=True)
        (canonical_dir / "z1-union-campaign.json").write_text(
            json.dumps(
                {
                    "per_path": [
                        {
                            "path_index": 0,
                            "path_id": "mp-canonical_0_0_0_0_0",
                            "reference_barrier_ev": 9.99,
                            "per_model": {
                                "chgnet": {"vasp_signed_error_mev": 999.0, "complete": True}
                            },
                            "models_missing": {},
                        }
                    ]
                }
            )
        )
        models = ("chgnet", "mace-mp-medium", "mace-mp-small", "mace-mpa-0-medium")
        rows = [
            {
                "path_index": index,
                "path_id": f"mp-{1000 + index}_0_0_0_0_0",
                "chemical_system": f"Chem-{index}",
                "model": model,
                "status": "measured",
                "signed_error_mev": 460.14,
            }
            for index in range(22)
            for model in models
        ]
        (artifact_root / "data").mkdir(exist_ok=True)
        (artifact_root / "data" / "staging.json").write_text(json.dumps({"per_row": rows}))
        locked_source = {
            "per_path": [
                {
                    "path_index": index,
                    "path_id": f"mp-{1000 + index}_0_0_0_0_0",
                    "chemical_system": f"Chem-{index}",
                    "per_model": {
                        model: {"vasp_signed_error_mev": 460.14, "complete": True}
                        for model in models
                    },
                    "models_missing": {},
                }
                for index in range(22)
            ]
        }
        locked_bytes = json.dumps(locked_source).encode()
        (artifact_root / "locked-source.json").write_bytes(locked_bytes)
        manifest_dir = artifact_root / "campaigns" / "v1"
        manifest_dir.mkdir(parents=True)
        import hashlib as _hashlib

        panel_bytes = json.dumps(
            {"paths": [{"path_id": f"mp-{1000 + index}_0_0_0_0_0", "chemical_system": f"Chem-{index}"} for index in range(22)]}
        ).encode()
        (artifact_root / "panel.json").write_bytes(panel_bytes)
        document = {
            "campaign_id": "one",
            "acceptance_test": {
                "metric": "signed_error_positive",
                "operator": "gt",
                "threshold": 0.5,
                "unit": "fraction",
            },
            "execution": {
                "candidate_panel": {
                    "path": "panel.json",
                    "sha256": "sha256:" + _hashlib.sha256(panel_bytes).hexdigest(),
                }
            },
            "available_models": [
                        {
                            "model_id": model,
                            "artifact_hash": {
                                "chgnet": "sha256:27dbc19f3fa710bbb58b6f5e64e0fde5a6941edcb538f92d228b2d90e93f8890",
                                "mace-mp-small": "sha256:c69cbc43286d05a8e9974412a4fb5f4e28405f92ac15287537263475dfc3c694",
                                "mace-mp-medium": "sha256:1d80b5c4898b2d22d73dc82b17e1cabe1111d9cd6be4c2a7403dea6fa0ac83f3",
                                "mace-mpa-0-medium": "sha256:59b5d1db18664525ad20358fe381b7ba71bdb260c8a3d6bbfe5fb5201e3be0d9",
                            }[model],
                            "version": {
                                "chgnet": "chgnet 0.4.2",
                                "mace-mp-small": "mace-torch 0.3.16 / small",
                                "mace-mp-medium": "mace-torch 0.3.16 / medium",
                                "mace-mpa-0-medium": "mace-torch 0.3.16 / mpa-0 medium",
                            }[model],
                        }
                        for model in models
                    ],
            "preregistration": {
                "recorded_inputs": [
                    {
                        "path": "locked-source.json",
                        "sha256": "sha256:" + _hashlib.sha256(locked_bytes).hexdigest(),
                    }
                ]
            },
        }
        payload = json.dumps(document, ensure_ascii=False, separators=(",", ":"), sort_keys=True).encode()
        document["content_hash"] = "sha256:" + _hashlib.sha256(payload).hexdigest()
        manifest_raw = json.dumps(document).encode()
        (manifest_dir / "staging.json").write_bytes(manifest_raw)
        registry_file = artifact_root / "registry" / "campaigns.v1.json"
        registry_file.parent.mkdir(parents=True, exist_ok=True)
        registry_file.write_text(
            json.dumps(
                {"campaigns": [{"campaign_id": "one", "content_hash": document["content_hash"]}]}
            )
        )
        fingerprint = feedback_module._artifact_fingerprint(artifact_root / "data" / "staging.json")
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "supported",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "confirmatory"}
                    ],
                }
            ]
        }
        skew = bundle(BUNDLE_A, outcome="pass", campaign="one", status="confirmatory")
        skew["claim_predicate"] = "signed_error_positive_fraction>0.5"
        skew["evidence_refs"][0]["dataset_fingerprint"] = fingerprint
        skew["evidence_refs"][0]["campaign_manifest_hash"] = (
            "sha256:" + _hashlib.sha256(manifest_raw).hexdigest()
        )
        skew["evidence_refs"][0]["artifact_hash"] = (
            "sha256:"
            + _hashlib.sha256((artifact_root / "data" / "staging.json").read_bytes()).hexdigest()
        )
        skew["measurements"] = [
            {
                "metric": "signed_error_positive",
                "value": 1.0,
                "unit": "fraction",
                "acceptance_test": {
                    "comparator": "greater_than",
                    "threshold": 0.5,
                    "outcome": "pass",
                },
                "sample_count": 22,
            },
            {
                "metric": "median_signed_error",
                "value": 460.14,
                "unit": "meV",
                "acceptance_test": {
                    "comparator": "greater_than_or_equal",
                    "threshold": 400,
                    "outcome": "pass",
                },
                "sample_count": 22,
            },
            {
                "metric": "median_signed_error",
                "value": 460.14,
                "unit": "meV",
                "acceptance_test": {
                    "comparator": "less_than_or_equal",
                    "threshold": 600,
                    "outcome": "pass",
                },
                "sample_count": 22,
            },
        ]

        plan = build_feedback_plan(
            ontology=ontology,
            assumptions=assumptions,
            evidence_by_id={BUNDLE_A: skew},
            hypotheses=[
                {
                    "literature_hypothesis_id": "hyp.sign-skew-promotion",
                    "contract_json": hypothesis(
                        "C1",
                        "Z1",
                        metric="signed_error_positive",
                        predicate="signed_error_positive_fraction>0.5",
                    ),
                }
            ],
            new_bundle_ids={BUNDLE_A},
            as_of="2026-08-01",
        )

        self.assertEqual(len(plan["updates"]), 1)
        update = plan["updates"][0]
        self.assertEqual(update["hypothesis_id"], "hyp.sign-skew-promotion")
        self.assertEqual(update["to_readiness"], "M")
        self.assertEqual(update["evidence_bundle_id"], BUNDLE_A)

    def test_sign_skew_receipt_with_out_of_band_median_does_not_promote(self) -> None:
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "supported",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "confirmatory"}
                    ],
                }
            ]
        }
        skew = bundle(BUNDLE_A, outcome="pass", campaign="one", status="confirmatory")
        skew["claim_predicate"] = "signed_error_positive_fraction>0.5"
        skew["measurements"] = [
            {
                "metric": "signed_error_positive",
                "value": 0.9545,
                "unit": "fraction",
                "acceptance_test": {
                    "comparator": "greater_than",
                    "threshold": 0.5,
                    "outcome": "pass",
                },
                "sample_count": 22,
            },
            {
                "metric": "median_signed_error",
                "value": 720.0,
                "unit": "meV",
                "acceptance_test": {
                    "comparator": "greater_than_or_equal",
                    "threshold": 400,
                    "outcome": "pass",
                },
                "sample_count": 22,
            },
            {
                "metric": "median_signed_error",
                "value": 720.0,
                "unit": "meV",
                "acceptance_test": {
                    "comparator": "less_than_or_equal",
                    "threshold": 600,
                    "outcome": "fail",
                },
                "sample_count": 22,
            },
        ]

        plan = build_feedback_plan(
            ontology=ontology,
            assumptions=assumptions,
            evidence_by_id={BUNDLE_A: skew},
            hypotheses=[
                {
                    "literature_hypothesis_id": "hyp.sign-skew-band",
                    "contract_json": hypothesis(
                        "C1",
                        "Z1",
                        metric="signed_error_positive",
                        predicate="signed_error_positive_fraction>0.5",
                    ),
                }
            ],
            new_bundle_ids={BUNDLE_A},
            as_of="2026-08-01",
        )

        self.assertEqual(plan["updates"], [])

    def test_readiness_rejects_a_threshold_that_disagrees_with_the_bound_predicate(self) -> None:
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "supported",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "confirmatory"}
                    ],
                }
            ]
        }
        inconsistent = bundle(
            BUNDLE_A,
            outcome="pass",
            campaign="one",
            status="confirmatory",
        )
        inconsistent["measurements"][0]["value"] = 70
        inconsistent["measurements"][0]["acceptance_test"]["threshold"] = 80

        with self.assertRaisesRegex(ValueError, "acceptance threshold"):
            build_feedback_plan(
                ontology=ontology,
                assumptions=assumptions,
                evidence_by_id={BUNDLE_A: inconsistent},
                hypotheses=[
                    {
                        "literature_hypothesis_id": "hyp.inconsistent-threshold",
                        "contract_json": hypothesis("C1", "Z1"),
                    }
                ],
                new_bundle_ids={BUNDLE_A},
                as_of="2026-08-01",
            )

    def test_readiness_requires_every_acceptance_measurement_to_pass(self) -> None:
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "supported",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "confirmatory"}
                    ],
                }
            ]
        }
        partial = bundle(
            BUNDLE_A,
            outcome="pass",
            campaign="one",
            status="confirmatory",
        )
        failing_measurement = json.loads(json.dumps(partial["measurements"][0]))
        failing_measurement["value"] = 70
        failing_measurement["acceptance_test"]["outcome"] = "fail"
        partial["measurements"].append(failing_measurement)

        plan = build_feedback_plan(
            ontology=ontology,
            assumptions=assumptions,
            evidence_by_id={BUNDLE_A: partial},
            hypotheses=[
                {
                    "literature_hypothesis_id": "hyp.partial",
                    "contract_json": hypothesis("C1", "Z1"),
                }
            ],
            new_bundle_ids={BUNDLE_A},
            as_of="2026-08-01",
        )

        self.assertEqual(plan["updates"], [])
        self.assertEqual(plan["queue"][0]["evidence_gap"]["current_readiness"], "L")

    def test_readiness_requires_hypothesis_bound_acceptance_predicate(self) -> None:
        ontology = {
            "discoveryChains": [{"id": "C1", "readiness": "L"}],
            "acceptanceTests": [{"id": "Z1", "chain": "C1"}],
        }
        assumptions = {
            "assumptions": [
                {
                    "claim_id": "discovery.z1.barrier-accuracy.v1",
                    "disposition": "supported",
                    "evidence": [
                        {"bundle_id": BUNDLE_A, "epistemic_status": "confirmatory"}
                    ],
                }
            ]
        }
        self_authorized = bundle(
            BUNDLE_A,
            outcome="pass",
            campaign="one",
            status="confirmatory",
        )
        self_authorized["claim_predicate"] = "barrier_mae_mev<=999"
        self_authorized["measurements"][0]["value"] = 70
        self_authorized["measurements"][0]["acceptance_test"]["threshold"] = 999

        plan = build_feedback_plan(
            ontology=ontology,
            assumptions=assumptions,
            evidence_by_id={BUNDLE_A: self_authorized},
            hypotheses=[
                {
                    "literature_hypothesis_id": "hyp.threshold-launder",
                    "contract_json": hypothesis("C1", "Z1"),
                }
            ],
            new_bundle_ids={BUNDLE_A},
            as_of="2026-08-01",
        )

        self.assertEqual(plan["updates"], [])
        self.assertEqual(plan["queue"][0]["evidence_gap"]["current_readiness"], "L")

    def test_supersession_edges_are_all_persisted(self) -> None:
        connection = sqlite3.connect(":memory:")
        self.addCleanup(connection.close)
        apply_migrations(connection)
        predecessor_a = bundle(BUNDLE_A, outcome="fail", campaign="one", status="negative")
        predecessor_e = bundle("sha256:" + "e" * 64, outcome="fail", campaign="zero", status="negative")
        replacement = {
            **bundle(BUNDLE_B, outcome="pass", campaign="two", status="confirmatory"),
            "supersedes": [BUNDLE_A, "sha256:" + "e" * 64],
        }
        plan = {"as_of": "2026-08-01", "updates": [], "queue": [], "evidence": [replacement, predecessor_a, predecessor_e]}
        sql = render_feedback_sql(plan)
        connection.executescript(sql)
        row = connection.execute(
            "SELECT supersedes_bundle_id, supersedes_bundle_ids_json FROM evidence_bundle WHERE bundle_id = ?",
            (BUNDLE_B,),
        ).fetchone()
        self.assertEqual(row[0], BUNDLE_A)
        self.assertEqual(json.loads(row[1]), sorted([BUNDLE_A, "sha256:" + "e" * 64]))

    def test_superseded_predecessors_insert_before_replacements(self) -> None:
        connection = sqlite3.connect(":memory:")
        self.addCleanup(connection.close)
        apply_migrations(connection)
        predecessor = bundle(BUNDLE_A, outcome="fail", campaign="one", status="negative")
        replacement = {
            **bundle(BUNDLE_B, outcome="pass", campaign="two", status="confirmatory"),
            "supersedes": [BUNDLE_A],
        }
        # Hash order would place the replacement (b…) before its predecessor (a…)?
        # No — force the trap by presenting the replacement first.
        plan = {"as_of": "2026-08-01", "updates": [], "queue": [], "evidence": [replacement, predecessor]}
        sql = render_feedback_sql(plan)
        self.assertLess(sql.index(BUNDLE_A), sql.index(BUNDLE_B))
        connection.executescript(sql)
        count = connection.execute("SELECT COUNT(*) FROM evidence_bundle").fetchone()[0]
        self.assertEqual(count, 2)

    @unittest.skipUnless(sys.platform == "linux", "requires Linux Actions runner tools")
    def test_storage_preflight_rejects_missing_and_misrouted_roots(self) -> None:
        import hashlib
        import os
        import subprocess

        root = "gs://fixture-output/nightly"
        digest = hashlib.sha256(root.encode()).hexdigest()
        with tempfile.TemporaryDirectory() as directory:
            receipt = Path(directory) / "github-env"
            for value in (None, "", "gs://fixture-output/other", root + "/", root + "\n", root):
                with self.subTest(value=value):
                    receipt.write_text("")
                    env = {**os.environ, "GITHUB_ENV": str(receipt)}
                    env.pop("EVIDENCE_CYCLE_ROOT", None)
                    if value is not None:
                        env["EVIDENCE_CYCLE_ROOT"] = value
                    result = subprocess.run(
                        ["bash", str(ROOT / "tools/validate_evidence_cycle_root.sh"), digest],
                        env=env, capture_output=True, text=True,
                    )
                    if value == root:
                        self.assertEqual(result.returncode, 0, result.stderr)
                        self.assertEqual(receipt.read_text(), f"EVIDENCE_CYCLE_ROOT={root}\n")
                    else:
                        self.assertNotEqual(result.returncode, 0)
                        self.assertEqual(receipt.read_text(), "")
                        self.assertIn("::error::EVIDENCE_CYCLE_ROOT", result.stdout)

    @unittest.skipUnless(sys.platform == "linux", "requires Linux Actions runner tools")
    def test_storage_commands_use_the_reviewed_root(self) -> None:
        for event, manual_publish, day in (
            ("schedule", False, "2026-08-01"),
            ("workflow_dispatch", True, "2026-08-02"),
            ("workflow_dispatch", False, "2026-08-01"),
        ):
            with self.subTest(event=event, manual_publish=manual_publish):
                self._assert_storage_commands(event, manual_publish, day)
        self._assert_storage_commands("workflow_dispatch", False, "2026-08-01", staging=True)

    def _assert_storage_commands(
        self, event: str, manual_publish: bool, day: str, *, staging: bool = False,
    ) -> None:
        import hashlib
        import os
        import subprocess

        import yaml

        # Set only for local cutover verification, never in CI. The tracked
        # test uses a synthetic root and a recorder, not cloud credentials.
        actual = os.environ.get("RHIZO_TEST_REVIEWED_ROOT")
        root = actual or "gs://fixture-output/nightly"
        workflow = yaml.load(
            (ROOT / ".github/workflows/evidence-nightly.yml").read_text(),
            Loader=yaml.BaseLoader,
        )
        jobs = workflow["jobs"]
        preflight = "Validate evidence cycle storage configuration"
        publish, feedback = (
            {step["name"]: step for step in jobs[job]["steps"]}
            for job in ("publish-production-cycle", "ontology-feedback")
        )
        self.assertNotIn("EVIDENCE_CYCLE_ROOT", workflow["env"])
        self.assertEqual(workflow["env"]["EVIDENCE_CYCLE_ROOT_SHA256"],
                         "bf93af382ce1d2ffc828a590ddb09644c19957dacab2c7e920a624abf9a04cbb")
        self.assertNotIn("if", publish[preflight])
        self.assertEqual(jobs["publish-production-cycle"]["if"],
                         "${{ github.event_name == 'schedule' || inputs.publish_production_cycle }}")
        online = "${{ github.event_name != 'workflow_dispatch' || !inputs.staging_fixture }}"
        self.assertEqual(feedback[preflight]["if"], online)
        for step in ("Google Auth for daily campaign rows", "Set up Cloud SDK",
                     "Restore dated cycle and durable corpus", "Persist durable ontology corpus"):
            self.assertEqual(feedback[step]["if"], online)
        self.assertEqual(feedback["Select staging campaign rows"]["if"],
                         "${{ github.event_name == 'workflow_dispatch' && inputs.staging_fixture }}")
        for steps, storage_steps in (
            (publish, ("Publish dated evidence cycle",)),
            (feedback, ("Restore dated cycle and durable corpus", "Persist durable ontology corpus")),
        ):
            auth = next(name for name in steps if name.startswith("Google Auth"))
            order = list(steps)
            for downstream in (auth, "Set up Cloud SDK", *storage_steps):
                self.assertLess(order.index(preflight), order.index(downstream), downstream)
            self.assertEqual(steps[preflight]["env"], {"EVIDENCE_CYCLE_ROOT": "${{ vars.EVIDENCE_CYCLE_ROOT }}"})

        def action_commands(call):
            self.assertTrue(call["uses"].startswith("./.github/actions/"))
            config = yaml.safe_load((ROOT / call["uses"] / "action.yml").read_text())
            binding = call.get("with", {}).get("publish_production_cycle", "false")
            publish_input = (str(manual_publish).lower()
                             if binding == "${{ inputs.publish_production_cycle }}" else binding)
            return [step["run"].replace("${{ inputs.publish_production_cycle }}", publish_input)
                    for step in config["runs"]["steps"]]

        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            env_file = work / "github-env"
            receipt = work / "commands.jsonl"
            (work / "tools").symlink_to(ROOT / "tools", target_is_directory=True)
            for path in ("nightly-input", "nightly-output", "registry/claims", "evidence/v1/examples"):
                (work / path).mkdir(parents=True)
            (work / "nightly-input/cycle.json").touch()
            # No real gcloud or producer can run: replace both commands, with
            # an exact argv recorder for gcloud and an inert producer.
            for name, script in {
                "gcloud": f"#!{sys.executable}\nimport json, os, sys\n"
                "with open(os.environ['COMMAND_RECEIPT'], 'a') as f:\n"
                "    f.write(json.dumps(sys.argv[1:]) + '\\n')\n"
                "if sys.argv[1:3] == ['storage', 'ls'] and len(sys.argv) == 4:\n"
                "    print(os.environ['ARCHIVE_URI'])\n",
                "python": "#!/bin/bash\nexit 0\n",
                "date": "#!/bin/bash\ncase \"$*\" in\n'-u -d yesterday +%F') echo 2026-08-01;;\n"
                "'-u +%F') echo 2026-08-02;;\n*) exit 1;;\nesac\n",
                "tar": "#!/bin/bash\nif [[ $1 == -xzf ]]; then\n"
                "  mkdir -p \"$4/registry/claims\" \"$4/evidence/v1/examples\"\nfi\n",
                "rsync": "#!/bin/bash\nexit 0\n",
            }.items():
                (work / name).write_text(script)
                (work / name).chmod(0o700)
            env = {
                "PATH": f"{work}:/usr/bin:/bin",
                "GITHUB_ENV": str(env_file),
                "EVIDENCE_CYCLE_ROOT_SHA256": (
                    workflow["env"]["EVIDENCE_CYCLE_ROOT_SHA256"] if actual
                    else hashlib.sha256(root.encode()).hexdigest()
                ),
                "COMMAND_RECEIPT": str(receipt),
                "ARCHIVE_URI": f"{root}/ontology-state/2026-07-31/corpus-fixture.tar.gz",
                "GITHUB_RUN_ID": "123",
                "GITHUB_RUN_ATTEMPT": "2",
            }

            def run(script, step_env):
                subprocess.run(["bash", "-eo", "pipefail", "-c", script],
                               cwd=work, env=step_env, check=True)

            produces = event == "schedule" or manual_publish
            job_commands = [(feedback, [
                (online, feedback[preflight]["run"]),
                (online, 'printf "auth\\n" >> "$COMMAND_RECEIPT"'),
                (feedback["Select staging campaign rows"]["if"],
                 feedback["Select staging campaign rows"]["run"]),
                *((feedback["Restore dated cycle and durable corpus"]["if"], command)
                  for command in action_commands(feedback["Restore dated cycle and durable corpus"])),
                (feedback["Persist durable ontology corpus"]["if"],
                 feedback["Persist durable ontology corpus"]["run"]),
            ])]
            if produces:
                job_commands.insert(0, (publish, [
                    (None, publish[preflight]["run"]),
                    (None, 'printf "auth\\n" >> "$COMMAND_RECEIPT"'),
                    *((None, command) for command in action_commands(publish["Publish dated evidence cycle"])),
                ]))
            conditions = {None: True, online: not staging,
                          "${{ github.event_name == 'workflow_dispatch' && inputs.staging_fixture }}": staging}

            def replay(steps, commands, value):
                env_file.write_text("")
                receipt.unlink(missing_ok=True)
                step_env = env.copy()
                for condition, command in commands:
                    if not conditions[condition]:
                        continue
                    for line in env_file.read_text().splitlines():
                        key, exported = line.split("=", 1)
                        step_env[key] = exported
                    if command == steps[preflight]["run"]:
                        preflight_env = step_env if value is None else {**step_env, "EVIDENCE_CYCLE_ROOT": value}
                        result = subprocess.run(["bash", "-eo", "pipefail", "-c", command],
                                                cwd=work, env=preflight_env, capture_output=True)
                        if result.returncode and steps[preflight].get("continue-on-error", "false") == "false":
                            return result.returncode
                    else:
                        run(command.replace("${{ github.event_name }}", event)
                            .replace("${{ inputs.publish_production_cycle }}", str(manual_publish).lower()), step_env)
                return 0

            if staging:
                for steps, commands in job_commands:
                    self.assertEqual(replay(steps, commands, None), 0)
                self.assertEqual(env_file.read_text(), "CYCLE_FILE=python/tests/fixtures/nightly_cycle/cycle.json\n")
                self.assertFalse(receipt.exists())
                return

            recorded = []
            for steps, commands in job_commands:
                self.assertNotIn("continue-on-error", steps[preflight])
                for bad in (None, "gs://fixture-output/other"):
                    self.assertNotEqual(replay(steps, commands, bad), 0)
                    self.assertFalse(receipt.exists())  # Neither auth nor GCS was reached.
                self.assertEqual(replay(steps, commands, root), 0)
                auth, *calls = receipt.read_text().splitlines()
                self.assertEqual(auth, "auth")
                recorded.extend(json.loads(line) for line in calls)

            local = f"production-cycle/{day}"
            dated = f"{root}/{day}"
            writes = [
                ["storage", "cp", f"{local}/cycle.json", f"{dated}/cycle.json"],
                ["storage", "cp", "--recursive", f"{local}/campaigns", f"{local}/rows", f"{dated}/"],
                ["storage", "cp", f"{local}/producer-report.json", f"{dated}/producer-report.json"],
                ["storage", "ls", "--recursive", f"{dated}/**"],
            ] if produces else []
            self.assertEqual(recorded, writes + [
                ["storage", "cp", "--recursive", dated, "nightly-input/"],
                ["storage", "ls", f"{root}/ontology-state/*/corpus-*.tar.gz"],
                ["storage", "cp", env["ARCHIVE_URI"], "nightly-state/corpus.tar.gz"],
                ["storage", "cp", "nightly-output/ontology-corpus.tar.gz",
                 f"{root}/ontology-state/{day}/corpus-00000000000000000123-0002.tar.gz"],
            ])

    def _expanded_nightly_workflow(self) -> str:
        import yaml

        workflow = (ROOT / ".github" / "workflows" / "evidence-nightly.yml").read_text()

        def fields(node):
            return {key.value: value for key, value in node.value}

        # Locate calls structurally while preserving text for the assertions.
        insertions = []
        jobs = fields(yaml.compose(workflow))["jobs"]
        for _, job in jobs.value:
            for step in fields(job)["steps"].value:
                uses = fields(step).get("uses")
                if uses is None or not uses.value.startswith("./.github/actions/"):
                    continue
                action = (ROOT / uses.value / "action.yml").read_text()
                runs = fields(fields(yaml.compose(action))["runs"])
                self.assertEqual(runs["using"].value, "composite")
                steps = runs["steps"]
                start = action.rfind("\n", 0, steps.start_mark.index) + 1
                insertions.append((step.start_mark.index, action[start:steps.end_mark.index]))
        for index, steps in reversed(insertions):
            index = workflow.rfind("\n", 0, index) + 1
            workflow = workflow[:index] + steps.rstrip() + "\n" + workflow[index:]
        return workflow

    def test_workflow_rehydrates_and_persists_the_complete_nightly_corpus(self) -> None:
        workflow = self._expanded_nightly_workflow()

        restore = workflow.index("Rehydrate durable ontology corpus")
        ingest = workflow.index("Ingest rows and regenerate assumptions plus runtime gate")
        apply_feedback = workflow.index("Apply feedback to production D1")
        persist = workflow.index("Persist durable ontology corpus")
        self.assertLess(restore, ingest)
        self.assertLess(persist, apply_feedback)
        self.assertIn("--new-bundle-ids nightly-output/sync-candidates.json", workflow)
        self.assertIn("registry/claims", workflow)
        self.assertIn("evidence/v1/examples", workflow)
        self.assertIn("ontology-state/$CYCLE_DATE/corpus-", workflow)
        self.assertIn("printf '%020d' \"$GITHUB_RUN_ID\"", workflow)
        self.assertIn("tar -xzf nightly-state/corpus.tar.gz -C nightly-state/restored", workflow)
        self.assertNotIn("rm -rf registry/claims evidence/v1/examples", workflow)
        self.assertIn("rsync -a --ignore-existing nightly-state/restored/registry/claims/ registry/claims/", workflow)
        self.assertIn("rsync -a --ignore-existing nightly-state/restored/evidence/v1/examples/ evidence/v1/examples/", workflow)

    def test_workflow_produces_cycle_before_consuming_it(self) -> None:
        workflow = self._expanded_nightly_workflow()

        producer = workflow.index("publish-production-cycle:")
        consumer = workflow.index("ontology-feedback:")
        self.assertLess(producer, consumer)
        self.assertIn("needs: publish-production-cycle", workflow)
        self.assertIn(
            '"$EVIDENCE_CYCLE_ROOT/$cycle_date/cycle.json"',
            workflow,
        )
        # The cycle is produced by the registry-driven producer, never by
        # hand-written workflow content, and it is validated through the
        # consumer's own ingest before it is uploaded.
        self.assertIn("python tools/publish_nightly_cycle.py", workflow)
        self.assertIn("--validate", workflow)
        self.assertIn('cycle_dir="production-cycle/$cycle_date"', workflow)
        # No campaign may be hard-coded into the workflow: the producer
        # derives tonight's campaigns from registry/campaigns.v1.json.
        self.assertNotIn('"../../campaigns/v1/', workflow)
        self.assertNotIn('"../../data/candidates/', workflow)

    def test_workflow_can_manually_publish_a_cycle_for_the_current_utc_date(self) -> None:
        workflow = self._expanded_nightly_workflow()

        self.assertIn("publish_production_cycle:", workflow)
        self.assertIn(
            "if: ${{ github.event_name == 'schedule' || inputs.publish_production_cycle }}",
            workflow,
        )
        self.assertIn('cycle_date="$(date -u -d yesterday +%F)"', workflow)
        self.assertIn('cycle_date="$(date -u +%F)"', workflow)

    def test_workflow_pins_caches_and_offline_verifies_embedding_model(self) -> None:
        workflow = self._expanded_nightly_workflow()

        self.assertIn(
            "EVIDENCE_EMBED_REVISION: 5c38ec7c405ec4b44b94cc5a9bb96e735b38267a",
            workflow,
        )
        self.assertIn("uses: actions/cache@v4", workflow)
        self.assertIn("EVIDENCE_EMBED_REPO: BAAI/bge-small-en-v1.5", workflow)
        self.assertIn("EVIDENCE_REQUIRE_REAL_EMBEDDINGS: '1'", workflow)
        self.assertIn('repo_id=os.environ["EVIDENCE_EMBED_REPO"]', workflow)
        self.assertIn("revision=os.environ[\"EVIDENCE_EMBED_REVISION\"]", workflow)
        self.assertIn("HF_HUB_OFFLINE=1", workflow)
        self.assertIn("local_files_only=True", workflow)
        self.assertIn("Path(model_path).name != revision", workflow)
        self.assertIn("EVIDENCE_EMBED_MODEL={model_path}", workflow)

    def test_scheduled_nightly_skips_remote_d1_for_placeholder_token(self) -> None:
        workflow = self._expanded_nightly_workflow()
        nightly = workflow.split("  ontology-feedback:", 1)[1].split(
            "  production-d1-maintenance:", 1
        )[0]
        maintenance = workflow.split("  production-d1-maintenance:", 1)[1]

        self.assertIn(
            "CLOUDFLARE_API_TOKEN is a repository placeholder; skipping remote D1 steps",
            nightly,
        )
        self.assertIn('echo "present=false" >> "$GITHUB_OUTPUT"', nightly)
        self.assertIn(
            "CLOUDFLARE_API_TOKEN is still the repository placeholder",
            maintenance,
        )
        self.assertIn("Seed local D1 fallback hypotheses", nightly)
        self.assertIn(
            "steps.cf_token.outputs.present != 'true'",
            nightly,
        )

    def test_workflow_has_fail_closed_production_d1_maintenance(self) -> None:
        workflow = self._expanded_nightly_workflow()

        self.assertIn("production_d1_maintenance:", workflow)
        self.assertIn("production-d1-maintenance:", workflow)
        self.assertIn("npx wrangler d1 migrations apply glim-ledger --remote", workflow)
        self.assertEqual(workflow.count("Validate Cloudflare token secret"), 2)
        self.assertIn("refusing to rewrite credential bytes", workflow)
        self.assertIn("CLOUDFLARE_API_TOKEN is still the repository placeholder", workflow)
        self.assertIn("0015_literature_hypotheses_sign_skew_predicate.sql", " ".join(
            path.name for path in MIGRATIONS.glob("*.sql")
        ))
        self.assertIn("0016_literature_hypotheses_metric_predicate_coupling.sql", " ".join(
            path.name for path in MIGRATIONS.glob("*.sql")
        ))
        self.assertIn("lit-hypothesis.protocol-offset-sign-skew.v1", workflow)
        self.assertIn("ON CONFLICT(literature_hypothesis_id) DO UPDATE", workflow)
        self.assertIn("observed_contract != expected_contract", workflow)
        self.assertIn("generated predicate does not match contract", workflow)
        self.assertIn("production D1 read-back failed", workflow)

    def test_d1_status_change_fails_closed_without_fresh_bundle_event(self) -> None:
        connection = sqlite3.connect(":memory:")
        self.addCleanup(connection.close)
        apply_migrations(connection)
        original = hypothesis("C1", "Z1")
        connection.execute(
            "INSERT INTO literature_hypotheses (literature_hypothesis_id, contract_json) VALUES (?, ?)",
            ("hyp.one", json.dumps(original, separators=(",", ":"), sort_keys=True)),
        )
        changed = {**original, "status": "superseded"}

        with self.assertRaisesRegex(sqlite3.IntegrityError, "new EvidenceBundle"):
            connection.execute(
                "UPDATE literature_hypotheses SET contract_json = ? WHERE literature_hypothesis_id = ?",
                (json.dumps(changed, separators=(",", ":"), sort_keys=True), "hyp.one"),
            )

        evidence = bundle(BUNDLE_A, outcome="fail", campaign="one", status="negative")
        plan = {
            "as_of": "2026-08-01",
            "updates": [
                {
                    "hypothesis_id": "hyp.one",
                    "from_status": "proposed",
                    "to_status": "superseded",
                    "from_readiness": "L",
                    "to_readiness": "L",
                    "evidence_bundle_id": BUNDLE_A,
                    "contract_json": changed,
                }
            ],
            "queue": [],
            "evidence": [evidence],
        }
        connection.executescript(render_feedback_sql(plan))
        self.assertEqual(
            connection.execute("SELECT status FROM literature_hypotheses WHERE literature_hypothesis_id = 'hyp.one'").fetchone(),
            ("superseded",),
        )
        event = connection.execute(
            "SELECT evidence_bundle_id FROM status_event WHERE entity_type = 'literature_hypothesis'"
        ).fetchone()
        self.assertEqual(event, (BUNDLE_A,))

        changed_readiness = {**changed, "readiness": "H"}
        with self.assertRaisesRegex(sqlite3.IntegrityError, "new EvidenceBundle"):
            connection.execute(
                "UPDATE literature_hypotheses SET contract_json = ? WHERE literature_hypothesis_id = ?",
                (
                    json.dumps(changed_readiness, separators=(",", ":"), sort_keys=True),
                    "hyp.one",
                ),
            )

    def test_d1_guard_cannot_reuse_an_old_event_when_a_transition_repeats(self) -> None:
        connection = sqlite3.connect(":memory:")
        self.addCleanup(connection.close)
        apply_migrations(connection)
        proposed = hypothesis("C1", "Z1")
        accepted = {**proposed, "status": "accepted"}
        connection.execute(
            "INSERT INTO literature_hypotheses (literature_hypothesis_id, contract_json) VALUES (?, ?)",
            ("hyp.replay", json.dumps(proposed, separators=(",", ":"), sort_keys=True)),
        )

        def transition(
            *,
            from_contract: dict,
            to_contract: dict,
            evidence: dict,
            as_of: str,
        ) -> None:
            connection.executescript(
                render_feedback_sql(
                    {
                        "as_of": as_of,
                        "updates": [
                            {
                                "hypothesis_id": "hyp.replay",
                                "from_status": from_contract["status"],
                                "to_status": to_contract["status"],
                                "from_readiness": from_contract["readiness"],
                                "to_readiness": to_contract["readiness"],
                                "evidence_bundle_id": evidence["bundle_id"],
                                "contract_json": to_contract,
                            }
                        ],
                        "queue": [],
                        "evidence": [evidence],
                    }
                )
            )

        transition(
            from_contract=proposed,
            to_contract=accepted,
            evidence=bundle(BUNDLE_A, outcome="pass", campaign="one", status="confirmatory"),
            as_of="2026-08-01",
        )
        transition(
            from_contract=accepted,
            to_contract=proposed,
            evidence=bundle(BUNDLE_B, outcome="fail", campaign="two", status="negative"),
            as_of="2026-08-02",
        )

        with self.assertRaisesRegex(sqlite3.IntegrityError, "new EvidenceBundle"):
            connection.execute(
                "UPDATE literature_hypotheses SET contract_json = ? WHERE literature_hypothesis_id = ?",
                (
                    json.dumps(accepted, separators=(",", ":"), sort_keys=True),
                    "hyp.replay",
                ),
            )

    def test_0014_replaces_the_trigger_on_an_already_migrated_database(self) -> None:
        connection = sqlite3.connect(":memory:")
        self.addCleanup(connection.close)
        connection.execute("PRAGMA foreign_keys = ON")
        for path in sorted(MIGRATIONS.glob("*.sql")):
            if path.name >= "0014_":
                continue
            connection.executescript(path.read_text(encoding="utf-8"))
        before = connection.execute(
            "SELECT sql FROM sqlite_master WHERE type = 'trigger' AND name = ?",
            ("literature_hypothesis_evidence_guard",),
        ).fetchone()[0]
        self.assertNotIn("max(latest.rowid)", before)

        migration = MIGRATIONS / "0014_nightly_ontology_event_freshness.sql"
        connection.executescript(migration.read_text(encoding="utf-8"))
        after = connection.execute(
            "SELECT sql FROM sqlite_master WHERE type = 'trigger' AND name = ?",
            ("literature_hypothesis_evidence_guard",),
        ).fetchone()[0]
        self.assertIn("max(latest.rowid)", after)

    def test_latest_state_schema_keeps_evidence_and_status_history_immutable(self) -> None:
        connection = sqlite3.connect(":memory:")
        self.addCleanup(connection.close)
        connection.executescript(
            (ROOT / "glim-think" / "schema.sql").read_text(encoding="utf-8")
        )
        bundle_id = "sha256:" + "a" * 64
        connection.execute(
            """
            INSERT INTO evidence_bundle (
              bundle_id, claim_predicate, epistemic_status, scope_json, provenance_json
            ) VALUES (?, 'barrier_mae_mev<=40', 'confirmatory', '{}', '{}')
            """,
            (bundle_id,),
        )
        connection.execute(
            """
            INSERT INTO status_event (
              status_event_id, entity_type, entity_id, from_status, to_status,
              evidence_bundle_id, occurred_at
            ) VALUES ('event.latest-state', 'literature_hypothesis', 'hyp.one',
                      'proposed', 'accepted', ?, '2026-08-01T08:00:00Z')
            """,
            (bundle_id,),
        )

        with self.assertRaisesRegex(sqlite3.IntegrityError, "evidence_bundle is immutable"):
            connection.execute(
                "UPDATE evidence_bundle SET epistemic_status = 'negative' WHERE bundle_id = ?",
                (bundle_id,),
            )
        with self.assertRaisesRegex(sqlite3.IntegrityError, "evidence_bundle is immutable"):
            connection.execute("DELETE FROM evidence_bundle WHERE bundle_id = ?", (bundle_id,))
        with self.assertRaisesRegex(sqlite3.IntegrityError, "status_event is append-only"):
            connection.execute(
                "UPDATE status_event SET to_status = 'rejected' WHERE status_event_id = 'event.latest-state'"
            )
        with self.assertRaisesRegex(sqlite3.IntegrityError, "status_event is append-only"):
            connection.execute(
                "DELETE FROM status_event WHERE status_event_id = 'event.latest-state'"
            )

    def test_feedback_sql_renders_a_d1_compatible_variant(self) -> None:
        from tools.nightly_ontology_feedback import render_feedback_sql

        plan = {
            "as_of": "2026-09-09",
            "evidence": [],
            "updates": [],
            "queue": [],
        }
        local_sql = render_feedback_sql(plan)
        d1_sql = render_feedback_sql(plan, d1_transactional=True)
        self.assertIn("BEGIN TRANSACTION;", local_sql)
        self.assertIn("COMMIT;", local_sql)
        self.assertNotIn("BEGIN TRANSACTION;", d1_sql)
        self.assertNotIn("COMMIT;", d1_sql)
        # The mutation body is identical apart from the wrapper: comparing
        # non-blank lines, the local variant carries exactly the two extra
        # transaction statements.
        local_body = [s for s in local_sql.splitlines() if s.strip()]
        d1_body = [s for s in d1_sql.splitlines() if s.strip()]
        self.assertEqual(
            [s for s in local_body if s.strip() not in {"BEGIN TRANSACTION;", "COMMIT;"}],
            d1_body,
        )

    def test_producer_selects_only_campaigns_replayable_against_the_committed_corpus(self) -> None:
        from tools.publish_nightly_cycle import select_campaigns

        selected, skipped = select_campaigns(ROOT)

        selection = {row["campaign_id"]: row for row in selected}
        # The two campaigns whose row files are hash-bound to their registered
        # manifests and fully represented in the committed evidence corpus.
        self.assertEqual(
            sorted(selection),
            ["discovery.round-4.z1-barriers.v1", "discovery.round-4.z3-adsorption.v1"],
        )
        z1 = selection["discovery.round-4.z1-barriers.v1"]
        self.assertEqual(z1["manifest"], "campaigns/v1/z1.campaign-manifest.v1.json")
        self.assertEqual(z1["measurements"], "data/candidates/z1/measurements.jsonl")
        # Every skip carries a reason a human can act on.
        for reason in skipped.values():
            self.assertRegex(reason, r"^(no measurement row file|rows not yet ingested|row file)")
        # Rows never ingested into the registry must not enter the cycle.
        self.assertIn("correction.round-4.available-models.v1", skipped)
        self.assertIn("not yet ingested", skipped["correction.round-4.available-models.v1"])
        # A row file bound to the manifest but missing row_id is refused.
        self.assertIn("discovery.round-4.z2-magnetic-anisotropy.v1", skipped)
        self.assertIn("row_id contract", skipped["discovery.round-4.z2-magnetic-anisotropy.v1"])
        # Campaigns with no row file at all are skipped, not guessed.
        self.assertIn("literature.protocol-offset-sign-skew.v1", skipped)

    def test_producer_writes_a_dated_self_describing_cycle(self) -> None:
        from tools.publish_nightly_cycle import write_cycle

        # Stage inside the repository, exactly where the consumer stages its
        # dated download (nightly-input/<date>/): the ../../ paths in
        # cycle.json only resolve from there.
        # Mirror the consumer's staging exactly: cycle.json lives directly
        # in nightly-input/<date>/, so its ../../ refs resolve to the root.
        output = ROOT / "nightly-input" / "2026-09-09"
        staging = output
        if staging.exists():
            shutil.rmtree(staging)
        try:
            report = write_cycle(root=ROOT, output_dir=output, cycle_date="2026-09-09")

            self.assertTrue(report["campaign_count"] >= 1)
            self.assertFalse(report["validated"])
            cycle = json.loads((output / "cycle.json").read_text(encoding="utf-8"))
            self.assertEqual(cycle["cycle_date"], "2026-09-09")
            for entry in cycle["campaigns"]:
                # cycle.json paths must resolve to the checked-out files from
                # the producer's staging location (../../ escapes the dated
                # directory back to the repository root).
                manifest_ref = (output / entry["manifest"]).resolve()
                rows_ref = (output / entry["measurements"]).resolve()
                self.assertTrue(manifest_ref.is_file(), manifest_ref)
                self.assertTrue(rows_ref.is_file(), rows_ref)
                # The archived copies are byte-identical to what was bound.
                staged_copy = output / "campaigns" / Path(entry["manifest"]).name
                self.assertEqual(
                    staged_copy.read_bytes(),
                    (ROOT / entry["manifest"].removeprefix("../../")).read_bytes(),
                )
            for name in report["written"]:
                self.assertTrue((output / name).is_file() or (output / name).is_dir(), name)
            saved = json.loads((output / "producer-report.json").read_text(encoding="utf-8"))
            self.assertEqual(saved["cycle_date"], "2026-09-09")
        finally:
            shutil.rmtree(staging, ignore_errors=True)


    def test_cli_uses_ontology_keyword_and_limits_legacy_option_to_parsing(self) -> None:
        import sys
        from unittest.mock import patch
        from tools import nightly_ontology_feedback as feedback

        required = [
            "--assumptions", "unused-assumptions.json",
            "--evidence-dir", "unused-evidence-directory",
            "--hypotheses", "unused-hypotheses.json",
            "--new-bundle-ids", "unused-new.json",
            "--known-bundle-ids", "unused-known.json",
            "--as-of", "2026-11-04",
            "--out-sql", "unused.sql", "--out-queue", "unused-queue.json",
            "--out-digest", "unused-digest.md", "--out-card", "unused-card.json",
        ]
        for option in ("--ontology", "--atlas"):
            with self.subTest(option=option), patch.object(
                sys, "argv", ["feedback", option, "retained.json", *required]
            ), patch.object(feedback, "_load", return_value=[]), patch.object(
                feedback, "build_feedback_plan", side_effect=RuntimeError("stop before writes")
            ) as build:
                with self.assertRaisesRegex(RuntimeError, "stop before writes"):
                    feedback.main()
                self.assertIn("ontology", build.call_args.kwargs)
                self.assertNotIn("atlas", build.call_args.kwargs)
        with patch.object(
            sys, "argv", ["feedback", "--ontology", "a.json", "--atlas", "b.json", *required]
        ), self.assertRaises(SystemExit):
            feedback.main()


if __name__ == "__main__":
    unittest.main()
