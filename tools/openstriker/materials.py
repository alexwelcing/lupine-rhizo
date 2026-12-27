"""Validate Rhizo inputs before freezing or checking an offline research question."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
import check_ontology_links as links
import generate_assumptions as assumptions


def campaign_context(test):
    """Only the Round 4 Z1–Z3 manifests have reviewed links here."""
    if test not in {"Z1", "Z2", "Z3"}:
        return ["No Round 4 campaign mapped by this tool. Infer no empirical verdict."]
    source = f"campaigns/v1/{test.lower()}.campaign-manifest.v1.json"
    manifest = assumptions.load_json(ROOT / source)
    if not manifest["campaign_id"].startswith(f"discovery.round-4.{test.lower()}-"):
        raise ValueError(f"Unexpected campaign for {test}")
    (target,) = manifest["target_premises"]
    registry = assumptions.load_json(ROOT / "registry/assumptions.v1.json")
    (claim,) = [a for a in registry["assumptions"] if a["claim_id"] == target["claim_id"]]
    if not claim["claim_id"].startswith(f"discovery.{test.lower()}."):
        raise ValueError(f"Wrong claim for {test}")
    contract = assumptions.load_json(ROOT / "registry/claims" / f"{claim['claim_id']}.json")
    if [p["premise_id"] for p in contract["premises"]] != [target["premise_id"]]:
        raise ValueError("Review the evidence scope before using this premise")
    ledger = "docs/conjectures/ledger.md"
    (row,) = [s for s in (ROOT / ledger).read_text(encoding="utf-8").splitlines()
              if s.startswith(f"| Round 4 {test}:")]
    return [
        f"Controlling Round 4 protocol in {source} ({manifest['content_hash']})",
        f"Test {json.dumps(manifest['acceptance_test'])}",
        "Declared models " + ", ".join(m["model_id"] for m in manifest["available_models"]),
        f"Kill conditions {json.dumps(manifest['kill_conditions'])}",
        "Excluded " + ", ".join(e["subject"] for e in manifest["exclusions"]),
        f"Target {claim['claim_id']} / {target['premise_id']} ({claim['claim_content_hash']})",
        f"Derived assumption in registry/assumptions.v1.json is {claim['status']}.",
        f"Linked evidence bundles ({len(claim['evidence'])})",
        *(f"{e['bundle_id']} ({e['epistemic_status']})" for e in claim["evidence"]),
        f"Public outcome from {ledger}", row,
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["freeze", "verify"])
    parser.add_argument("material", choices=links.EXPECTED_CLASS_CHAINS)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    destination = args.destination.absolute()
    if destination.resolve().is_relative_to(ROOT) or destination.is_symlink():
        parser.error("Use a separate directory outside the checkout")

    source = ROOT / links.ONTOLOGY_ARTIFACT
    links.validate_versioned_ontology_inventory(source.parent)
    links.check_files(source, ROOT / links.ONTOLOGY_LOCK_PATH)
    if not assumptions.materialize(ROOT, ROOT, check=True):
        raise ValueError("Stale assumption registry")
    ontology = assumptions.load_json(source)
    (material,) = [m for m in ontology["materialClasses"] if m["id"] == args.material]
    tests = {t["chain"]: t for t in ontology["acceptanceTests"]}
    chains = links.EXPECTED_CLASS_CHAINS[args.material]
    lock = assumptions.load_json(ROOT / links.ONTOLOGY_LOCK_PATH)
    lines = [
        f"{args.material} — {material['name']}?",
        f"Historical targets only, from {links.ONTOLOGY_ARTIFACT} ({lock['sha256']}).",
    ]
    for chain in chains:
        test = tests[chain]
        lines += ["", f"{chain} → {test['id']} — {test['test']}", *campaign_context(test["id"])]
    command = [os.environ.get("FTLC", "ftlc"), "run", Path(__file__).resolve().with_name("question.cpp"),
               args.mode, destination, *chains]
    return subprocess.run(command, cwd=ROOT, input="\n".join(lines).encode()).returncode


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError) as error:
        sys.exit(str(error))
