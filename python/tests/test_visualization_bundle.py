"""Tests for the Phase-0 visualization bundle contract (plan: golden bundles).

Covers, per docs/plans/2026-07-24-visualization-pipeline-plan.md:

- schema validation of the four golden bundles (paths 16, 0, 14, 27);
- determinism: two independent clean builds are byte-identical;
- fail-closed rejection: corrupted energy, off-by-one profile length,
  reordered atoms, wrong/undeclared units, changed source hash;
- missingness encoding (status + null, never NaN/Infinity);
- path-14 all-guides-failed representation;
- separate same-engine and T1 verdicts for both campaign vocabularies.

Pinned v1 manifests stay immutable. Current builds run against verified
anchor receipts and single-path model excerpts from those same bundles.
Set LUPINE_Z1_SOURCES to exercise full local model outputs as well.
"""

from __future__ import annotations

import json
import math
import os
import shutil
import subprocess
import sys
from pathlib import Path

import jsonschema
import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
TOOLS_DIR = REPO_ROOT / "tools" / "analysis"
sys.path.insert(0, str(TOOLS_DIR))
sys.path.insert(0, str(REPO_ROOT / "gcp" / "sparse-dft-pilot"))

import build_visualization_bundle as bvb  # noqa: E402
import union_pilot as producer  # noqa: E402

BUNDLE_SCHEMA = json.loads(
    (REPO_ROOT / "schemas" / "visualization" / "lupine.visualization-bundle.v1.schema.json").read_text()
)
RECIPE_SCHEMA = json.loads(
    (REPO_ROOT / "schemas" / "visualization" / "lupine.figure-recipe.v1.schema.json").read_text()
)
BUNDLES_ROOT = REPO_ROOT / "data" / "visualization" / "bundles"

GOLDEN_PATHS = [16, 0, 14, 27]
# Reviewed v1 inputs. A missing fixture must fail its tests.
GOLDEN_DIGESTS = {
    16: "d11294f7fc58804b512a1a288d2000680276051ae17af9a200da389d451ad9ac",
    0: "820f8270a46adb77a0689423ff3e6b364f2c82c05fa9363cd233b4b68d634c6d",
    14: "0f47bbba72d00785ff81bac5af6f21205dedd6ec0103cf4770e02a639ee226d0",
    27: "54aa4fcf05937b83b9a532a11be9dc2ce286f1fd80374af770e5428898e83a81",
}


def golden_dir(path_index: int) -> Path:
    digest = GOLDEN_DIGESTS[path_index]
    directory = BUNDLES_ROOT / "sha256" / digest[:2] / digest
    if not (directory / "manifest.json").is_file():
        pytest.fail(f"missing reviewed bundle for path {path_index}")
    return directory


def golden_manifest(path_index: int) -> dict:
    return json.loads((golden_dir(path_index) / "manifest.json").read_text())


pytestmark = pytest.mark.unit


# --- Golden bundle contract --------------------------------------------------------


@pytest.mark.parametrize("path_index", GOLDEN_PATHS)
def test_golden_bundle_schema_valid(path_index):
    manifest = golden_manifest(path_index)
    jsonschema.validate(manifest, BUNDLE_SCHEMA)


@pytest.mark.parametrize("path_index", GOLDEN_PATHS)
def test_golden_bundle_verify_green(path_index):
    """--verify recomputes every derived scalar from stored arrays."""
    assert bvb.verify_bundle(golden_dir(path_index)) == []


@pytest.mark.parametrize("path_index", GOLDEN_PATHS)
def test_golden_bundle_id_and_canonical(path_index):
    directory = golden_dir(path_index)
    raw = (directory / "manifest.json").read_bytes()
    manifest = json.loads(raw)
    assert bvb.canonical_json(manifest) == raw, "manifest is not canonical JSON"
    identity = {k: v for k, v in manifest.items() if k != "bundle_id"}
    assert manifest["bundle_id"] == bvb.digest_id(
        bvb.sha256_bytes(bvb.canonical_json(identity))
    )
    digest = manifest["bundle_id"].removeprefix("sha256:")
    assert digest == GOLDEN_DIGESTS[path_index], (
        f"golden bundle digest for path {path_index} drifted: {digest}; "
        "rebuild the goldens deliberately and re-pin GOLDEN_DIGESTS in the same commit"
    )
    assert directory.name == digest and directory.parent.name == digest[:2]


@pytest.mark.parametrize("path_index", GOLDEN_PATHS)
def test_missingness_encoding(path_index):
    """Missing = status + null; no NaN/Infinity anywhere in the manifest."""
    raw = (golden_dir(path_index) / "manifest.json").read_text()
    for token in ("NaN", "Infinity"):
        assert token not in raw
    manifest = json.loads(raw)

    def walk(node):
        if isinstance(node, dict):
            if set(node) >= {"status", "value"} and node.get("value") is None:
                assert isinstance(node["status"], str) and node["status"]
            for value in node.values():
                walk(value)
        elif isinstance(node, list):
            for item in node:
                walk(item)
        elif isinstance(node, float):
            assert math.isfinite(node)

    walk(manifest)
    # Representative absent values are status+null, not empty strings.
    assert manifest["method"]["spin"]["status"] == "not_recorded"
    assert manifest["method"]["spin"]["value"] is None
    assert manifest["coordinates"]["migrating_atom_ids"]["value"] is None


@pytest.mark.parametrize("path_index", GOLDEN_PATHS)
def test_neb_wording_never_time(path_index):
    """The non-negotiable rule: image index is a reaction-path sequence."""
    manifest = golden_manifest(path_index)
    reaction = manifest["coordinates"]["reaction_coordinate"]
    assert reaction["unit"] == "image_index"
    assert "reaction-path sequence" in reaction["definition"]
    assert "NOT time" in reaction["definition"]
    for series in manifest["series"]:
        assert series["unit"] == "eV"
    # No frame/coordinate field may be named as time or temperature.
    for frame in manifest["coordinates"]["frames"]:
        assert not any("time" in key.lower() or "temp" in key.lower() for key in frame)


def test_path16_contaminated_success():
    """Seemingly good cross-engine result that is T1-contaminated: the verdict
    must be same-engine strong_win AND T1 contaminated, not a plain win."""
    manifest = golden_manifest(16)
    gates = manifest["quality_gates"]
    verdict = gates["verdict"]
    assert verdict["same_engine"] == "strong_win"
    assert verdict["t1"] == "contaminated"
    assert verdict["cross_engine_contaminated"] is True
    assert verdict["label"] == "strong_win_t1_contaminated"
    assert verdict["label"] != "win"
    # Cross-engine error passes the 40 meV gate numerically ...
    cross = gates["cross_engine"]
    assert cross["dense_vs_reference_abs_error_mev"] == pytest.approx(32.72969285660565)
    assert cross["dense_vs_reference_abs_error_mev"] <= gates["thresholds_mev"]["win"]
    # ... but the T1 wander (117.27 meV > 40) marks it contaminated.
    assert gates["t1"]["wander_mev"] == pytest.approx(117.27167851484046)
    assert gates["t1"]["wander_mev"] > gates["thresholds_mev"]["t1_gate"]
    assert gates["t1"]["driver_pair"] == [1, 3]
    assert cross["primary"] is False
    assert gates["same_engine"]["primary"] is True


def test_path14_all_guides_failed():
    """All four guides failed; the dense extension supplied the profile."""
    manifest = golden_manifest(14)
    provenance = {m["model"]: m for m in manifest["model_provenance"]}
    assert set(provenance) == {"chgnet", "mace-mp-small", "mace-mp-medium", "mace-mpa-0-medium"}
    for model in provenance.values():
        assert model["status"] == "failed"
        assert model["failure_reason"]
    # No model series may exist; the profile is GPAW dense-extension only.
    kinds = {s["kind"] for s in manifest["series"]}
    assert "model" not in kinds
    selection = manifest["selection"]
    assert selection["per_model"] == {}
    assert selection["nominated_union"] == []
    assert selection["dense_extension"]["applied"] is True
    assert selection["dense_extension"]["supplied_indices"] == [0, 1, 2, 3, 4, 5, 6]
    assert selection["evaluated"] == [0, 1, 2, 3, 4, 5, 6]
    verdict = manifest["quality_gates"]["verdict"]
    assert verdict["same_engine"] == "no_guidance"
    assert verdict["label"] == "no_guidance_t1_contaminated"


def test_path27_only_t1_clean():
    manifest = golden_manifest(27)
    verdict = manifest["quality_gates"]["verdict"]
    assert verdict["t1"] == "clean"
    assert verdict["cross_engine_contaminated"] is False
    assert verdict["label"] == "strong_win_t1_clean"
    assert manifest["quality_gates"]["t1"]["wander_mev"] <= 40.0


def test_path0_diagnostics_are_absent_and_not_implied():
    """The reviewed mechanism document contradicts the old path-0 receipts.

    Until a new reviewed source contract resolves that contradiction, the
    canonical manifest must neither bind nor imply electronic diagnostics.
    """
    manifest = golden_manifest(0)
    diagnostics = manifest["diagnostics"]
    assert diagnostics["status"] == "absent"
    assert diagnostics["value"] is None
    assert not any(asset["role"] == "electronic_diagnostic" for asset in manifest["assets"])
    assert not any(source["role"] == "electronic_diagnostic" for source in manifest["source_artifacts"])
    assert not any("diagnostic" in warning.lower() for warning in manifest["quality"]["warnings"])
    assert manifest["quality_gates"]["t1"]["driver_pair"] == [0, 3]
    assert manifest["quality_gates"]["t1"]["wander_mev"] == pytest.approx(4212.3309263396295)
    assert golden_manifest(16)["diagnostics"]["status"] == "absent"


def test_figure_recipe_schema():
    recipe = {
        "schema": "lupine.figure-recipe.v1",
        "recipe_id": "sha256:" + "a" * 64,
        "created_at": "2026-07-25T00:00:00+00:00",
        "source": {
            "bundle_id": "sha256:" + "b" * 64,
            "manifest_sha256": "sha256:" + "c" * 64,
            "trajectory_sha256": None,
            "profile_sha256": "sha256:" + "d" * 64,
            "catalog_record_version": "z1-union-pilot@1",
        },
        "viewer": {
            "name": "lupi",
            "git_commit": "80997f80071859c30bf191795eb035b6c12142bf",
            "build_id": "lupi-80997f8",
            "canonical_view_schema_version": 2,
        },
        "frame": {"image_index": 3, "decoded_frame_digest_v3": "sha256:" + "e" * 64},
        "science_overlay": {
            "visible_series_ids": ["gpaw_total_energy", "vasp_reference_total_energy"],
            "annotation_ids": ["t1_driver_pair"],
            "profile_digest": "sha256:" + "f" * 64,
        },
        "view": {
            "camera": {
                "position": [0.0, 0.0, 30.0],
                "target": [0.0, 0.0, 0.0],
                "up": [0.0, 1.0, 0.0],
                "projection": "perspective",
                "fov_degrees": 45.0,
            },
            "cell": {"visible": True},
            "bonds": {"visible": True, "mode": "inferred"},
            "filter": {"hidden_species": [], "hidden_atom_ids": []},
            "color": {"scheme": "cpk", "background": "#ffffff"},
            "layers": ["atoms", "cell", "profile-panel"],
            "dimensions": {"width": 1920, "height": 1080},
        },
    }
    jsonschema.validate(recipe, RECIPE_SCHEMA)
    bad = json.loads(json.dumps(recipe))
    bad["recipe_id"] = "not-a-digest"
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.validate(bad, RECIPE_SCHEMA)
    bad = json.loads(json.dumps(recipe))
    del bad["frame"]["image_index"]
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.validate(bad, RECIPE_SCHEMA)
    bad = json.loads(json.dumps(recipe))
    bad["frame"]["time_seconds"] = 1.5  # NEB images are never time
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.validate(bad, RECIPE_SCHEMA)


# --- Verify-side fail-closed rejections (tampered copies of golden bundles) ---------


def rebundle(tmp_path: Path, path_index: int, mutate) -> Path:
    """Copy a golden bundle, mutate its manifest, and re-seal it canonically.

    Re-sealing (recomputed bundle_id, directory layout, sidecars) means the
    semantic verify checks — not the packaging checks — are what must fail.
    """
    source = golden_dir(path_index)
    work = tmp_path / "bundle"
    shutil.copytree(source, work)
    manifest = json.loads((work / "manifest.json").read_text())
    mutate(manifest)
    return reseal(tmp_path, work, manifest)


def reseal(tmp_path, work, manifest):
    identity = {k: v for k, v in manifest.items() if k != "bundle_id"}
    manifest["bundle_id"] = bvb.digest_id(bvb.sha256_bytes(bvb.canonical_json(identity)))
    raw = bvb.canonical_json(manifest)
    hex_digest = manifest["bundle_id"].removeprefix("sha256:")
    target = tmp_path / "bundles" / "sha256" / hex_digest[:2] / hex_digest
    target.parent.mkdir(parents=True)
    work.rename(target)
    (target / "manifest.json").write_bytes(raw)
    (target / "manifest.json.sha256").write_text(
        f"{bvb.sha256_bytes(raw)}  manifest.json\n", encoding="utf-8"
    )
    return target


def test_verify_rejects_corrupted_energy(tmp_path):
    def mutate(manifest):
        series = next(s for s in manifest["series"] if s["series_id"] == "gpaw_total_energy")
        series["values"][2] += 1.5

    failures = bvb.verify_bundle(rebundle(tmp_path, 16, mutate))
    assert any("barrier" in f or "wander" in f or "recompute" in f for f in failures), failures


def test_verify_rejects_series_detached_from_source(tmp_path):
    """Codex P1-1: a resealed manifest whose displayed series no longer matches
    its frozen source bytes is rejected. The constant offset preserves model
    extrema (and therefore every recomputed anchor set), so only dereferencing
    the series' source pointers catches it."""

    def mutate(manifest):
        series = next(
            s for s in manifest["series"] if s["series_id"] == "model_total_energy/chgnet"
        )
        series["values"] = [value + 0.5 for value in series["values"]]

    failures = bvb.verify_bundle(rebundle(tmp_path, 16, mutate))
    assert any("does not match its declared source" in f for f in failures), failures


def test_verify_rejects_resealed_verdict_strings(tmp_path):
    """Codex P1-2: per-model verdict strings and the aggregate label changed
    together are re-derived from the stored numeric errors, not trusted."""

    def mutate(manifest):
        gates = manifest["quality_gates"]
        for same in gates["same_engine"]["per_model"].values():
            same["verdict"] = "loss"
        gates["verdict"]["same_engine"] = "loss"
        gates["verdict"]["label"] = "loss_t1_contaminated"

    failures = bvb.verify_bundle(rebundle(tmp_path, 16, mutate))
    assert any("verdict" in f for f in failures), failures


def test_verify_rejects_contradictory_path0_diagnostics(tmp_path):
    """A resealed path-0 manifest may not revive the contradicted h=0.18 claim."""

    def mutate(manifest):
        manifest["diagnostics"] = {
            "status": "bound",
            "image_index": 3,
            "note": "legacy diagnostic claim",
            "runs": [{
                "label": "sensitivity_h0.18",
                "params": {"h": "0.18"},
                "energy_ev": -471.0107246641591,
                "gpaw_version": "26.7.0",
                "scf": {
                    "converged": True,
                    "steps": 37,
                    "max_iterations": 333,
                    "density_criterion_electrons": 0.0001,
                    "eigenstate_criterion_ev2": 4e-08,
                },
                "gap_ev": 0.018,
                "fermi_level_ev": 0.676,
                "spin": {"components": 1, "degeneracy": 2, "policy": "legacy"},
                "occupations": {"type": "Fermi-Dirac", "width_ev": 0.1},
                "charge_e": 0.0,
                "source_assets": [{
                    "filename": "img3-h018.txt",
                    "media_type": "text/plain",
                    "sha256": "sha256:" + "0" * 64,
                }],
            }],
        }

    failures = bvb.verify_bundle(rebundle(tmp_path, 0, mutate))
    assert any("reviewed path-0 evidence policy" in failure for failure in failures), failures


@pytest.mark.parametrize(
    "stale_uri",
    [
        "/tmp/stale/z1-union-campaign.json",
        "https://example.invalid/source.json",
        "file:///etc/passwd",
        r"C:\old-checkout\source.json",
        "../other-checkout/source.json",
        "data/%2e%2e/other-checkout/source.json",
        "data/./source.json",
        "data//source.json",
        "C|/outside.json",
    ],
)
def test_verify_rejects_pre_checkout_independent_source_uris(tmp_path, stale_uri):
    """Pre-#102 and active source locators remain stale even after resealing."""

    def mutate(manifest):
        manifest["source_artifacts"][0]["uri"] = stale_uri

    failures = bvb.verify_bundle(rebundle(tmp_path, 16, mutate))
    assert any("checkout-independent" in failure for failure in failures), failures


def test_verify_rejects_path0_scf_warning_implication(tmp_path):
    def mutate(manifest):
        manifest["quality"]["warnings"].append("Electronic SCF not converged at h=0.18")

    failures = bvb.verify_bundle(rebundle(tmp_path, 0, mutate))
    assert any("must not imply electronic diagnostics" in failure for failure in failures), failures


def test_verify_rejects_semantically_disguised_path0_diagnostic_warning(tmp_path):
    def mutate(manifest):
        manifest["quality"]["warnings"].append(
            "Wavefunctions remain unconverged at the selected grid spacing."
        )

    failures = bvb.verify_bundle(rebundle(tmp_path, 0, mutate))
    assert any("reviewed warning set" in failure for failure in failures), failures


def test_verify_rejects_relabelled_path0_diagnostic_source(tmp_path):
    def mutate(manifest):
        disguised = dict(manifest["source_artifacts"][0])
        disguised["uri"] = "adopted-h018/results.json"
        manifest["source_artifacts"].append(disguised)

    failures = bvb.verify_bundle(rebundle(tmp_path, 0, mutate))
    assert any("reviewed source set" in failure for failure in failures), failures


def test_verify_rejects_relabelled_path0_diagnostic_asset(tmp_path):
    def mutate(manifest):
        disguised = dict(manifest["assets"][0])
        disguised["role"] = "campaign_record"
        manifest["assets"].append(disguised)

    failures = bvb.verify_bundle(rebundle(tmp_path, 0, mutate))
    assert any("reviewed asset-role inventory" in failure for failure in failures), failures


@pytest.mark.parametrize("surface", ["diagnostics_note", "asset_media", "source_revision"])
def test_verify_pins_complete_reviewed_path0_manifest(tmp_path, surface):
    def mutate(manifest):
        if surface == "diagnostics_note":
            manifest["diagnostics"]["note"] = "Wavefunctions remain unconverged."
        elif surface == "asset_media":
            manifest["assets"][0]["media_type"] = "application/x-electronic-diagnostic"
        else:
            manifest["source_artifacts"][0]["git_commit"] = "electronic-grid-review"

    failures = bvb.verify_bundle(rebundle(tmp_path, 0, mutate))
    expected = "git revision" if surface == "source_revision" else "reviewed manifest identity"
    assert any(expected in failure for failure in failures), failures


def test_verify_rejects_relabelled_path0_manifest(tmp_path):
    def mutate(manifest):
        manifest["path_index"] = 14
        manifest["path_id"] = golden_manifest(14)["path_id"]
        for source in manifest["source_artifacts"]:
            source["uri"] = source["uri"].replace("path-0/", "path-14/")
        for asset in manifest["assets"]:
            if asset["role"] == "panel_path_excerpt":
                asset["sha256"] = "sha256:" + "0" * 64
        manifest["quality"]["warnings"].append("Wavefunctions remain unconverged.")

    failures = bvb.verify_bundle(rebundle(tmp_path, 0, mutate))
    assert any("reviewed path-0 evidence" in failure for failure in failures), failures


def test_verify_rejects_off_by_one_profile(tmp_path):
    def mutate(manifest):
        series = next(s for s in manifest["series"] if s["series_id"] == "gpaw_total_energy")
        series["values"] = series["values"][:-1]
        series["value_status"] = series["value_status"][:-1]

    failures = bvb.verify_bundle(rebundle(tmp_path, 16, mutate))
    assert any("cardinality" in f for f in failures), failures


def test_verify_rejects_wrong_units(tmp_path):
    def mutate(manifest):
        manifest["coordinates"]["units"] = "nm"

    failures = bvb.verify_bundle(rebundle(tmp_path, 16, mutate))
    assert any("schema" in f or "units" in f for f in failures), failures


def test_verify_rejects_changed_source_hash(tmp_path):
    target = rebundle(tmp_path, 16, lambda manifest: None)
    asset = next((target / "assets").rglob("*.json"))
    payload = bytearray(asset.read_bytes())
    payload[-5] ^= 0x01
    asset.write_bytes(bytes(payload))
    failures = bvb.verify_bundle(target)
    assert any("hash changed" in f for f in failures), failures


def test_verify_rejects_reordered_atoms_in_source(tmp_path):
    """Atom identity/order lives in the frozen panel excerpt; reordering it
    breaks the content address and verify must fail closed."""
    target = rebundle(tmp_path, 16, lambda manifest: None)
    panel_asset = next(
        a for a in json.loads((target / "manifest.json").read_text())["assets"]
        if a["role"] == "panel_path_excerpt"
    )
    asset_path = target / panel_asset["uri"]
    excerpt = json.loads(asset_path.read_text())
    symbols = excerpt["input_images"][2]["symbols"]
    assert symbols[0] != symbols[7]
    symbols[0], symbols[7] = symbols[7], symbols[0]
    asset_path.write_bytes(bvb.canonical_json(excerpt))
    failures = bvb.verify_bundle(target)
    assert any("hash changed" in f for f in failures), failures


# --- Build-side checks against the current producer and pinned excerpts -------------


def excerpt_sources(index: int, anchors: Path, models: Path) -> None:
    """Make a disposable test input. Excerpts contain exactly one path per model."""
    folder = golden_dir(index)
    assert bvb.verify_bundle(folder) == []
    manifest = golden_manifest(index)
    receipts = anchors / f"path-{index}"
    receipts.mkdir(parents=True)
    for entry in manifest["assets"]:
        source = folder / entry["uri"]
        role = entry["role"]
        if role == "anchor_receipt":
            number = json.loads(source.read_bytes())["anchor_index"]
            shutil.copyfile(source, receipts / f"anchor-{number}.json")
        elif role.startswith("model_cell_excerpt/"):
            model = role.split("/", 1)[1]
            excerpt = json.loads(source.read_bytes())
            prediction = excerpt["prediction"]
            assert prediction["path_id"] == manifest["path_id"]
            # Preserve the actual prediction and provenance. We never supply
            # or claim to reproduce the other paths of the original cell.
            cell = {**excerpt["provenance"], "predictions": [prediction]}
            directory = models / model
            directory.mkdir(parents=True)
            (directory / "cell_result.json").write_bytes(bvb.canonical_json(cell))
    assert {d.name for d in models.iterdir()} == set(bvb.MODELS)


def stage_sources(root: Path, index: int, full_sources: Path | None = None):
    candidates = root / "candidates"
    candidates.mkdir()
    for name in ("z1-union-campaign.json", "z1_nebdft2k_barriers.lock.json"):
        for suffix in ("", ".sha256"):
            shutil.copy(REPO_ROOT / "data" / "candidates" / f"{name}{suffix}", candidates)
    anchors, models = root / "anchors", root / "models"
    if full_sources is None:
        excerpt_sources(index, anchors, models)
    else:
        shutil.copytree(full_sources / "anchors" / f"path-{index}", anchors / f"path-{index}")
        for model in bvb.MODELS:
            (models / model).mkdir(parents=True)
            shutil.copy(full_sources / "inputs" / model / "cell_result.json", models / model)
    return {
        "panel": candidates / "z1_nebdft2k_barriers.lock.json",
        "campaign": candidates / "z1-union-campaign.json",
        "anchors": anchors,
        "models": models,
    }


FULL_SOURCES = os.environ.get("LUPINE_Z1_SOURCES")


@pytest.fixture(params=[None, Path(FULL_SOURCES)] if FULL_SOURCES else [None])
def source_tree(tmp_path, request):
    return stage_sources(tmp_path, 16, request.param)


def build_path(tree, index):
    return bvb.build_bundle(
        index, tree["panel"], tree["campaign"], tree["anchors"], tree["models"], None
    )


def build16(tree):
    return build_path(tree, 16)


def resign(path: Path) -> None:
    """Re-sign a tampered source's .sha256 sidecar so the semantic check — not
    the sidecar hash gate — is what fires."""
    sidecar = path.with_name(path.name + ".sha256")
    if sidecar.is_file():
        sidecar.write_text(f"{bvb.sha256_file(path)}  {path.name}\n")


@pytest.mark.parametrize(
    "index, verdict",
    [
        (16, "self_consistency_check_t1_contaminated"),
        (14, "no_guidance_t1_contaminated"),
        (27, "self_consistency_check_t1_clean"),
    ],
)
def test_build_clean(tmp_path, index, verdict):
    manifest, payloads = build_path(stage_sources(tmp_path, index), index)
    assert manifest["schema"] == "lupine.visualization-bundle.v2"
    old = golden_manifest(index)
    assert manifest["campaign_reported_sha256"] == old["campaign_sha256"]
    assert manifest["campaign_sha256"] != old["campaign_sha256"]
    assert bvb.MIGRATION_WARNING in manifest["quality"]["warnings"]
    assert manifest["coordinates"] == old["coordinates"]
    # A shallow checkout may report a different commit for the frozen rule.
    selector = old["selection"]["rule_source"]
    revision = subprocess.check_output(
        ["git", "log", "-1", "--format=%H", "--", selector["path"]], cwd=REPO_ROOT, text=True
    ).strip()
    assert revision
    assert manifest["selection"] == {
        **old["selection"], "rule_source": {**selector, "git_commit": revision}
    }
    assert manifest["series"] == old["series"]
    gates = manifest["quality_gates"]
    assert gates["verdict"]["label"] == verdict
    assert gates["cross_engine"] == old["quality_gates"]["cross_engine"]
    assert gates["t1"] == old["quality_gates"]["t1"]
    # Publication metadata changes. Every measured excerpt must still match.
    expected = {a["sha256"] for a in old["assets"] if a["role"] != "campaign_record"}
    assert {a["sha256"] for a, _, _ in payloads if a["role"] != "campaign_record"} == expected
    work = tmp_path / "new"
    bvb.freeze_assets(work, payloads)
    target = reseal(tmp_path, work, manifest)
    assert bvb.verify_bundle(target) == []
    print(f"\npath {index:2d}  {verdict:42}  T1 wander {gates['t1']['wander_mev']:8.3f} meV")


def test_path0_does_not_inherit_a_new_unreviewed_identity(tmp_path):
    with pytest.raises(bvb.BundleError, match="reviewed manifest identity"):
        build_path(stage_sources(tmp_path, 0), 0)


def test_legacy_build_uses_explicit_archived_campaign(source_tree):
    old = golden_manifest(16)
    asset = next(a for a in old["assets"] if a["role"] == "campaign_record")
    shutil.copyfile(golden_dir(16) / asset["uri"], source_tree["campaign"])
    resign(source_tree["campaign"])
    manifest, _ = build16(source_tree)
    assert manifest["schema"] == old["schema"]
    assert manifest["quality_gates"] == old["quality_gates"]
    assert manifest["campaign_sha256"] == old["campaign_sha256"]
    assert "campaign_reported_sha256" not in manifest


@pytest.mark.parametrize(
    "change, message",
    [
        (lambda t: t.update(strong_win_mev=15), "unambiguous"),
        (lambda t: t.pop("self_consistency_check_mev"), "unambiguous"),
        (lambda t: t.update(t1_gate_mev=41), "unambiguous"),
        (lambda t: t.update(win_mev=39), "unambiguous"),
        (lambda t: t.update(self_consistency_check_mev=14), "unambiguous"),
    ],
)
def test_rejects_mixed_or_changed_thresholds(source_tree, change, message):
    path = source_tree["campaign"]
    campaign = json.loads(path.read_bytes())
    change(campaign["thresholds"])
    path.write_bytes(bvb.canonical_json(campaign))
    resign(path)
    with pytest.raises(bvb.BundleError, match=message):
        build16(source_tree)


@pytest.mark.parametrize(
    "change, message",
    [
        (lambda c: c["per_model_summary"].pop("chgnet"), "model summaries"),
        (lambda c: c["per_model_summary"]["chgnet"].update(strong_win=True), "policy labels"),
        (lambda c: c["per_model_summary"]["chgnet"].update(verdict="strong_win"), "verdict"),
        (lambda c: c["per_model_summary"]["chgnet"].update(win=False), "verdict"),
        (lambda c: c["per_model_summary"]["chgnet"].update(paths_guided=1), "denominator"),
        (lambda c: c.update(recorded_at="2020-01-01T00:00:00Z"), "payload hash"),
    ],
)
def test_rejects_resealed_campaign_contradictions(source_tree, change, message):
    path = source_tree["campaign"]
    campaign = json.loads(path.read_bytes())
    change(campaign)
    path.write_bytes(bvb.canonical_json(campaign))
    resign(path)
    with pytest.raises(bvb.BundleError, match=message):
        build16(source_tree)


def test_fresh_cli_assembly_passes_straight_to_converter(tmp_path, source_tree):
    """No model download, legacy imports, GPAW runs or fabricated source sidecar."""
    shutil.copyfile(source_tree["panel"], source_tree["models"] / "panel.lock.json")
    campaign_path = tmp_path / "campaign.json"
    process = subprocess.run(
        [
            sys.executable, str(Path(producer.__file__)), "--assemble-only", "--no-import",
            "--local", str(source_tree["models"]), "--workdir", str(tmp_path),
            "--paths", "16", "--kpts", "1,1,1", "--h", "0.2", "--out", str(campaign_path),
        ],
        capture_output=True, text=True,
    )
    assert process.returncode == 0, process.stderr
    actual = json.loads(campaign_path.read_bytes())
    archived = json.loads(source_tree["campaign"].read_bytes())
    assert actual["per_path"] == [r for r in archived["per_path"] if r["path_index"] == 16]
    assert actual["cost"]["anchors_evaluated"] == 5
    source_tree["campaign"] = campaign_path
    manifest = run_cli(source_tree, tmp_path / "current")
    assert manifest["campaign_sha256"] == manifest["campaign_reported_sha256"]
    assert manifest["quality_gates"]["verdict"]["label"] == "self_consistency_check_t1_contaminated"
    assert bvb.MIGRATION_WARNING not in manifest["quality"]["warnings"]
    if not campaign_path.with_name("campaign.json.sha256").exists():
        assert any("sidecars incomplete" in row for row in manifest["quality"]["warnings"])


@pytest.mark.parametrize(
    "change, message",
    [
        (lambda m: m["quality"]["warnings"].remove(bvb.MIGRATION_WARNING), "migration warning"),
        (lambda m: m.update(campaign_sha256=m["campaign_reported_sha256"]), "identity"),
        (lambda m: m["quality_gates"]["same_engine"]["per_model"].pop("chgnet"), "cover"),
        (lambda m: m["quality_gates"]["verdict"].update(interpretation="Accurate"), "quality gates"),
        (lambda m: m["quality_gates"]["thresholds_mev"].update(win=500), "schema"),
        (lambda m: m["producer"]["normalized_parameters"].update(t1_gate_mev=500), "T1 gate"),
        (lambda m: m["producer"]["normalized_parameters"].update(
            campaign_sha256=m["campaign_sha256"]), "frozen campaign"),
    ],
)
def test_verify_rejects_resealed_current_bundle(tmp_path, source_tree, change, message):
    manifest, payloads = build16(source_tree)
    change(manifest)
    work = tmp_path / "work"
    bvb.freeze_assets(work, payloads)
    failures = bvb.verify_bundle(reseal(tmp_path, work, manifest))
    assert any(message in reason for reason in failures), failures


def test_schema_valid_relabel_does_not_change_frozen_evidence(tmp_path, source_tree):
    modern, _ = build16(source_tree)

    def relabel(old):
        for key in ("schema", "quality_gates", "campaign_reported_sha256", "campaign_sha256"):
            old[key] = modern[key]
        old["producer"]["normalized_parameters"]["schema"] = modern["schema"]

    target = rebundle(tmp_path, 16, relabel)
    jsonschema.validate(json.loads((target / "manifest.json").read_bytes()), bvb.bundle_schema(modern["schema"]))
    failures = bvb.verify_bundle(target)
    assert any("frozen campaign policy" in reason for reason in failures), failures


@pytest.mark.parametrize("source", ["panel", "campaign"])
def test_absent_source_sidecar_never_receives_a_hash_check_pass(source_tree, source):
    path = source_tree[source]
    path.with_name(path.name + ".sha256").unlink()
    manifest, _ = build16(source_tree)
    assert all(item["name"] != "source_sidecar_hash" for item in manifest["quality"]["checks"])
    assert any("sidecars incomplete" in row for row in manifest["quality"]["warnings"])


@pytest.mark.parametrize("bad_json", ["[]", '{"schema":[]}', '{"x":1e9999}'])
def test_verify_malformed_manifest_returns_failure(tmp_path, bad_json):
    (tmp_path / "manifest.json").write_text(bad_json)
    assert bvb.verify_bundle(tmp_path)


def test_verify_rejects_empty_sidecar(tmp_path):
    target = rebundle(tmp_path, 16, lambda m: None)
    (target / "manifest.json.sha256").write_text("")
    assert any("sidecar" in reason for reason in bvb.verify_bundle(target))


@pytest.mark.parametrize(
    "error, complete, expected",
    [
        (0, True, "self_consistency_check"),
        (15, True, "self_consistency_check"),
        (math.nextafter(15, math.inf), True, "win"),
        (40, True, "win"),
        (math.nextafter(40, math.inf), True, "loss"),
        (0, False, "incomplete"),
        (None, True, "incomplete"),
    ],
)
def test_verdict_matches_active_producer_at_boundaries(error, complete, expected):
    assert bvb.path_verdict(error, complete) == producer.verdict_of(error, complete) == expected


@pytest.mark.parametrize(
    "full, good_guide, flat, same_engine, t1, error",
    [
        (False, False, False, "incomplete", "clean", None),
        (True, False, False, "loss", "clean", 2000),
        (True, True, False, "self_consistency_check", "clean", 0),
        (True, False, True, "self_consistency_check", "contaminated", 0),
    ],
)
def test_seven_image_producer_handoff(tmp_path, monkeypatch, full, good_guide, flat, same_engine, t1, error):
    """Exercise the four documented missing-data witnesses using the real planner and assembler."""
    reference = [0.0, 0.0, 0.0, 1.0, 2.0, 1.0, 0.0]
    path = {
        "path_id": "synthetic",
        "input_images": [{} for _ in reference],
        "reference": {"energies_ev": reference},
        "reference_barrier_ev": 2.0,
    }
    guide = {
        "path_id": path["path_id"],
        "status": "completed",
        "predicted_image_energies_ev": reference if good_guide else [2.0] + [0.0] * 6,
    }
    plan = producer.plan_path(1, path, {"chgnet": {"predictions": [guide]}})
    anchors = plan["union_model_anchor_indices"]
    assert anchors == ([0, 3, 4, 5, 6] if good_guide else [0, 1, 6])
    energies = [0.0] * 7 if flat else reference
    pool = {i: {"gpaw_energy_ev": energies[i]} for i in (range(7) if full else anchors)}
    monkeypatch.setattr(producer, "pool_for_plan", lambda plan, workdir: pool)
    campaign = producer.assemble_campaign([plan], tmp_path, [])
    assert bvb.campaign_policy(campaign) == bvb.SCHEMA_ID
    selection = bvb.build_selection(7, {"chgnet": guide}, pool, energies if full else None)
    gates = bvb.build_quality_gates(campaign["thresholds"], 7, pool, reference, 2.0, selection)
    row = campaign["per_path"][0]
    bvb.crosscheck_campaign(row, 1, 7, pool, {}, selection, gates, 2.0)
    assert gates["verdict"]["same_engine"] == campaign["per_model_summary"]["chgnet"]["verdict"] == same_engine
    assert gates["verdict"]["t1"] == row["t1_gate"]["verdict"] == t1
    assert gates["same_engine"]["per_model"]["chgnet"].get("same_engine_abs_error_mev") == error
    assert gates["same_engine"]["dense_complete"] == full


def test_build_rejects_corrupted_energy(source_tree):
    receipt = source_tree["anchors"] / "path-16" / "anchor-2.json"
    record = json.loads(receipt.read_text())
    record["gpaw_energy_ev"] += 1.5
    receipt.write_text(json.dumps(record, indent=1, sort_keys=True) + "\n")
    with pytest.raises(bvb.BundleError, match="cross-check"):
        build16(source_tree)


def test_build_rejects_nonfinite_energy(source_tree):
    receipt = source_tree["anchors"] / "path-16" / "anchor-1.json"
    receipt.write_text('{"gpaw_energy_ev": NaN}\n')
    with pytest.raises(bvb.BundleError):
        build16(source_tree)


def test_build_rejects_off_by_one_profile(source_tree):
    panel = json.loads(source_tree["panel"].read_text())
    panel["paths"][16]["reference"]["energies_ev"] = panel["paths"][16]["reference"][
        "energies_ev"
    ][:-1]
    source_tree["panel"].write_text(json.dumps(panel))
    resign(source_tree["panel"])
    with pytest.raises(bvb.BundleError, match="frame mismatch"):
        build16(source_tree)


def test_build_rejects_model_profile_length_mismatch(source_tree):
    artifact = source_tree["models"] / "chgnet" / "cell_result.json"
    record = json.loads(artifact.read_text())
    prediction = next(p for p in record["predictions"] if p["path_id"] == "mp-760344_10_4_0_1_0")
    prediction["predicted_image_energies_ev"] = prediction["predicted_image_energies_ev"][:-1]
    artifact.write_text(json.dumps(record))
    with pytest.raises(bvb.BundleError, match="cross-check"):
        build16(source_tree)


def test_build_rejects_reordered_atoms(source_tree):
    panel = json.loads(source_tree["panel"].read_text())
    symbols = panel["paths"][16]["input_images"][2]["symbols"]
    assert symbols[0] != symbols[7]
    symbols[0], symbols[7] = symbols[7], symbols[0]
    source_tree["panel"].write_text(json.dumps(panel))
    resign(source_tree["panel"])
    with pytest.raises(bvb.BundleError, match="atom identity"):
        build16(source_tree)


def test_build_rejects_undeclared_units(source_tree):
    panel = json.loads(source_tree["panel"].read_text())
    image = panel["paths"][16]["input_images"][0]
    image["positions_nm"] = image.pop("positions_angstrom")
    source_tree["panel"].write_text(json.dumps(panel))
    resign(source_tree["panel"])
    with pytest.raises(bvb.BundleError, match="units"):
        build16(source_tree)


def test_build_rejects_changed_source_hash(source_tree):
    campaign = source_tree["campaign"]
    payload = bytearray(campaign.read_bytes())
    payload[100] ^= 0x01
    campaign.write_bytes(bytes(payload))
    with pytest.raises(bvb.BundleError, match="hash changed"):
        build16(source_tree)


# --- The Phase-0 gate: two independent clean builds are byte-identical ---------------


def run_cli(source_tree, outdir):
    tool = [sys.executable, str(TOOLS_DIR / "build_visualization_bundle.py")]
    result = subprocess.run(
        [
            *tool, "--path-index", "16", "--outdir", str(outdir),
            "--panel", str(source_tree["panel"]),
            "--campaign", str(source_tree["campaign"]),
            "--anchors-root", str(source_tree["anchors"]),
            "--models-root", str(source_tree["models"]),
        ],
        capture_output=True, text=True,
    )
    assert result.returncode == 0, result.stderr
    summary = json.loads(result.stdout)
    verify = subprocess.run(
        [*tool, "--verify", summary["bundle_dir"]], capture_output=True, text=True
    )
    assert verify.returncode == 0, verify.stderr
    assert json.loads(verify.stdout)["verified"] is True
    manifest = json.loads((Path(summary["bundle_dir"]) / "manifest.json").read_bytes())
    assert summary["schema"] == manifest["schema"]
    assert summary["verdict"] == manifest["quality_gates"]["verdict"]["label"]
    assert summary["warnings"] == manifest["quality"]["warnings"]
    assert summary["bundle_id"] == manifest["bundle_id"]
    return manifest


def test_determinism_two_clean_builds(tmp_path, source_tree):
    outputs = [(tmp_path / name, run_cli(source_tree, tmp_path / name)) for name in ("build-a", "build-b")]
    (dir_a, summary_a), (dir_b, summary_b) = outputs
    assert summary_a["bundle_id"] == summary_b["bundle_id"]

    def files(root):
        return {p.relative_to(root): p.read_bytes() for p in root.rglob("*") if p.is_file()}

    assert files(dir_a) == files(dir_b), "two clean builds must be byte-identical"
