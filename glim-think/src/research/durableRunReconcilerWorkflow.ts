/**
 * Cloudflare Workflow automatic lease-deadline reconciler for durable experiment runs.
 *
 * Wakes up immediately after an attempt's `lease_expires_at` deadline. If the
 * worker renewed its lease via heartbeat, sleeps until the extended deadline;
 * if the lease expired without commit, deterministically moves the attempt to
 * `expired_hold` and the run to `on_hold` with zero automatic paid retries.
 */
import {
  WorkflowEntrypoint,
  type WorkflowEvent,
  type WorkflowStep,
  type WorkflowStepConfig,
} from "cloudflare:workers";
import type { Env } from "../types";
import { createDurableObjectD1Adapter } from "../stagingDurableWorker";
import {
  reconcileDurableExperimentRun,
  type DurableRunReconcilerWorkflowParams,
} from "./durableSessionControl";

const STEP_RETRY: WorkflowStepConfig["retries"] = {
  limit: 2,
  delay: "3 seconds",
  backoff: "exponential",
};

interface EnvWithOptionalStagingLedger extends Env {
  DURABLE_LEDGER?: DurableObjectNamespace;
}

function resolveWorkflowLedgerEnv(rawEnv: EnvWithOptionalStagingLedger): Pick<Env, "LEDGER"> {
  if (rawEnv.LEDGER) {
    return { LEDGER: rawEnv.LEDGER };
  }
  if (rawEnv.DURABLE_LEDGER) {
    const doId = rawEnv.DURABLE_LEDGER.idFromName("staging-primary-v1");
    const stub = rawEnv.DURABLE_LEDGER.get(doId);
    return { LEDGER: createDurableObjectD1Adapter(stub) };
  }
  throw new Error("Neither LEDGER (D1) nor DURABLE_LEDGER (DO) is bound on DurableRunReconcilerWorkflow");
}

export class DurableRunReconcilerWorkflow extends WorkflowEntrypoint<
  Env,
  DurableRunReconcilerWorkflowParams
> {
  async run(
    event: Readonly<WorkflowEvent<DurableRunReconcilerWorkflowParams>>,
    step: WorkflowStep,
  ): Promise<unknown> {
    const { run_id: runId, attempt_id: attemptId } = event.payload;
    let nextDeadlineIso = event.payload.initial_lease_expires_at;
    const maxWaves = 48;

    for (let wave = 0; wave < maxWaves; wave += 1) {
      const parsedDeadline = Date.parse(nextDeadlineIso);
      const wakeMs = Number.isFinite(parsedDeadline)
        ? Math.max(Date.now() + 500, parsedDeadline + 1000)
        : Date.now() + 1000;

      await step.sleepUntil(`wait-lease-deadline-${wave}`, new Date(wakeMs));

      const check = await step.do(
        `inspect-or-reconcile-${wave}`,
        { retries: STEP_RETRY, timeout: "20 seconds" },
        async () => {
          const ledgerEnv = resolveWorkflowLedgerEnv(this.env as EnvWithOptionalStagingLedger);
          const attempt = await ledgerEnv.LEDGER.prepare(
            `SELECT status, lease_expires_at FROM durable_experiment_attempts WHERE attempt_id = ?1 AND run_id = ?2`,
          )
            .bind(attemptId, runId)
            .first<{ status: string; lease_expires_at: string }>();

          if (!attempt) {
            return { done: true as const, outcome: "attempt_not_found", next_deadline_iso: null };
          }
          if (attempt.status !== "active") {
            return { done: true as const, outcome: `terminal_${attempt.status}`, next_deadline_iso: null };
          }

          const nowMs = Date.now();
          const currentExpiryMs = Date.parse(attempt.lease_expires_at);
          if (Number.isFinite(currentExpiryMs) && currentExpiryMs > nowMs) {
            return {
              done: false as const,
              outcome: "heartbeat_extended",
              next_deadline_iso: attempt.lease_expires_at,
            };
          }

          const reconciled = await reconcileDurableExperimentRun(ledgerEnv, runId);
          return {
            done: true as const,
            outcome: "reconciled_to_hold",
            next_deadline_iso: null,
            reconciled,
          };
        },
      );

      if (check.done) {
        return {
          run_id: runId,
          attempt_id: attemptId,
          waves: wave + 1,
          ...check,
        };
      }
      if (check.next_deadline_iso) {
        nextDeadlineIso = check.next_deadline_iso;
      }
    }

    // Final safety reconcile if max heartbeat waves exhausted and lease is expired
    const finalResult = await step.do(
      "final-safety-reconcile",
      { retries: STEP_RETRY, timeout: "20 seconds" },
      async () => {
        const ledgerEnv = resolveWorkflowLedgerEnv(this.env as EnvWithOptionalStagingLedger);
        return reconcileDurableExperimentRun(ledgerEnv, runId);
      },
    );
    return {
      run_id: runId,
      attempt_id: attemptId,
      waves: maxWaves,
      outcome: "max_waves_reconciled",
      reconciled: finalResult,
    };
  }
}
