"""Synthetic CLI checks. Every HTTP request is intercepted before transport."""
import json
import os
import unittest
from unittest.mock import patch

import httpx
from click.testing import CliRunner

import glim


H = "h_orthogonal_mlip_errors_mace_chgnet"
ATTEMPT = {
    "claim_id": "auto_eval_v1_" + H + "_00000000-0000-4000-8000-000000000001",
    "created_at": "2026-01-01T00:00:00.000Z",
    "verdict": "insufficient_data", "reason": "conflicting measurements: Ag/C11/chgnet",
}
DETAIL = {"id": H, "test_name": "error_orthogonality", "latest_test": ATTEMPT,
          "agent_id": "private-marker", "evidence_ids": ["private-marker"]}
SKIP = {"status": "skipped", "reason": "preview", "narrative": None}
PREVIEW = {"diary": SKIP, "element": "Cu", "extra": "private-marker",
           "causal": {"pooledN": 3, "pooledCorrelation": 1, "descriptiveOnly": True, "agent": "private-marker",
                      "selection": {"inputRecords": 4, "invalidRecords": 1, "extra": "private-marker"}},
           "manifold": {"vectorCount": 1, "error": "insufficient_complete_observations", "descriptiveOnly": True}}


class GlimReview(unittest.TestCase):
    def invoke(self, args, response, status=200, expect=True):
        with patch.dict(os.environ, {"INTERNAL_TASK_TOKEN": "synthetic"}, clear=True), \
                patch.object(httpx.Client, "request", return_value=httpx.Response(status, text=json.dumps(response))) as http:
            result = CliRunner().invoke(glim.cli, ["--api-url", "https://fixture.invalid", *args])
        self.assertNotIn("private-marker", result.output)
        self.assertNotIn("synthetic", result.output)
        if expect:
            self.assertEqual(result.exit_code, 0, result.output or repr(result.exception))
        else:
            self.assertNotEqual(result.exit_code, 0)
        self.assertLessEqual(http.call_count, 1)
        return json.loads(result.output) if expect else result.output, http

    def test_preview_disables_old_worker_diary_and_keeps_filters(self):
        data, http = self.invoke(["run", "--preview", "--element", "Cu", "--only-styles", "eam,meam"],
                                 PREVIEW)
        self.assertEqual(data["diary"], SKIP)
        self.assertEqual(data["scope"], {"element": "Cu", "only_styles": ["eam", "meam"]})
        self.assertIsNone(data["causal"]["paradoxDetected"])
        self.assertEqual(data["causal"]["coverage"], {"inputRecords": 4, "invalidRecords": 1})
        http.assert_called_once_with("POST", "https://fixture.invalid/run", json={
            "analysis_types": [], "preview_analysis_types": ["manifold", "causal"],
            "element": "Cu", "only_styles": ["eam", "meam"],
        }, headers={"X-Internal-Token": "synthetic"})

    def test_false_reversal_is_distinct_from_unavailable(self):
        reply = dict(PREVIEW, element=None, causal=dict(PREVIEW["causal"], pooledN=6, paradoxDetected=False))
        result, _ = self.invoke(["run", "--preview"], reply)
        self.assertIs(result["causal"]["paradoxDetected"], False)

    def test_legacy_run_remains_explicit_and_distinct(self):
        _, http = self.invoke(["run", "--analysis", "causal"], {"causal": {}})
        self.assertEqual(http.call_args.kwargs["json"], {"analysis_types": ["causal"]})

    def test_unknown_analysis_and_path_escape_do_not_send(self):
        for args in (["run", "--analysis", "bad"], ["run", "--analysis", "manifold,"],
                     ["run", "--preview", "--only-styles", ", "], ["run", "--exclude-styles", "eam,"],
                     ["run", "--element", ""],
                     ["hypothesis", "review", "h_a/../../jobs"]):
            _, http = self.invoke(args, None, expect=False)
            http.assert_not_called()

    def test_old_server_partial_and_errors_never_trigger_a_fallback(self):
        for reply, status in (({"recordCounts": []}, 200), ({"diary": SKIP}, 200),
                              ({"diary": SKIP, "causal": {}, "manifold": {}, "extra": "private-marker"}, 200),
                              (dict(PREVIEW, causal=dict(PREVIEW["causal"], pooledCorrelation=float("inf"))), 200),
                              ({"secret": "private-marker"}, 403), ({"secret": "private-marker"}, 503)):
            output, http = self.invoke(["run", "--preview", "--element", "Cu"], reply, status, False)
            self.assertIn("No retry", output)
            http.assert_called_once()
            self.assertEqual(http.call_args.kwargs["json"]["analysis_types"], [])

    def test_one_public_read_preserves_attempt_and_labels_proposal(self):
        packet, http = self.invoke(["hypothesis", "review", H], DETAIL)
        http.assert_called_once_with("GET", "https://fixture.invalid/hypotheses/" + H)
        self.assertEqual(packet["state"], "abstained")
        self.assertEqual(packet["claim_id"], ATTEMPT["claim_id"])
        self.assertEqual(packet["first_gap"], dict(kind="conflicting_measurements", element="Ag",
                                                   component="C11", model="chgnet"))
        self.assertEqual(packet["proposed_review"]["status"], "not_run")
        self.assertIn("b043c50b8a2b50a7244752d7b0edcfac9b107aa5", packet["proposed_review"]["archive"])

    def test_unknown_reasons_and_untrusted_context_are_never_exported(self):
        for reason, kind in (("private-marker", "other"), ("inconsistent references: Nb/C12", "inconsistent_references"),
                             ("missing: Pd/chgnet/C11", "missing"), ("invalid observation: Ag/chgnet/C44", "invalid_observation")):
            data = dict(DETAIL, latest_test=dict(ATTEMPT, reason=reason, narrative="private-marker"))
            packet, _ = self.invoke(["hypothesis", "review", H], data)
            self.assertEqual(packet["first_gap"]["kind"], kind)

    def test_stale_unregistered_and_descriptive_are_distinct(self):
        measured = dict(ATTEMPT, verdict="measured", descriptive_only=True, n_records=18,
                        metrics={"Ag_cosine": 0.1, "Pd_cosine": -0.2, "Nb_cosine": 0.3})
        measured.pop("reason")
        for data, state in ((dict(DETAIL, latest_test=None), "no_reproducible_attempt"),
                            (dict(DETAIL, latest_test=None, test_name=None), "unregistered"),
                            (dict(DETAIL, latest_test=measured), "descriptive_measurement")):
            packet, _ = self.invoke(["hypothesis", "review", H], data)
            self.assertEqual(packet["state"], state)
            self.assertNotIn("proposed_review", packet)

    def test_wrong_identity_malformed_or_unavailable_fails_closed(self):
        for body in (dict(DETAIL, id="h_wrong"), dict(DETAIL, latest_test=dict(ATTEMPT, claim_id="private-marker")),
                     dict(DETAIL, test_name="axis_sensitivity"),
                     dict(DETAIL, latest_test=dict(ATTEMPT, verdict="measured", descriptive_only=True)),
                     dict(DETAIL, latest_test=dict(ATTEMPT, metrics={"private-marker": 3})),
                     dict(DETAIL, latest_test=dict(ATTEMPT, reason="conflicting measurements: Cu/C11/orb-v3")),
                     dict(DETAIL, latest_test=dict(ATTEMPT, reason="missing: Nb/orb-v3/C11")),
                     dict(DETAIL, latest_test=dict(ATTEMPT, created_at="2026-13-01T00:00:00.000Z")),
                     dict(DETAIL, latest_test=dict(ATTEMPT, verdict="confirmed")), {"id": H}):
            self.invoke(["hypothesis", "review", H], body, expect=False)
        self.invoke(["hypothesis", "review", H], "private-marker", 503, False)
