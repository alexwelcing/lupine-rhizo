/** Project AI SDK attributes into the OpenInference fields used by Rhizo's
 * private evaluation window. This module never opens a network connection. */

import type { ReadableSpan } from "@opentelemetry/sdk-trace-base";
import { resourceFromAttributes } from "@opentelemetry/resources";
import {
  addOpenInferenceAttributesToSpan,
  isOpenInferenceSpan,
} from "@arizeai/openinference-vercel/utils";

/** Keep the project label compatible with local trace consumers. */
const OI_PROJECT_NAME = "openinference.project.name";

export function makeOpenInferencePostProcessor(projectName: string) {
  return function openInferencePostProcessor(
    spans: ReadableSpan[],
  ): ReadableSpan[] {
    for (const span of spans) {
      try {
        // Resource attributes are immutable. Replace the resource to tag it.
        if (span.resource?.attributes?.[OI_PROJECT_NAME] !== projectName) {
          const merged = span.resource.merge(
            resourceFromAttributes({ [OI_PROJECT_NAME]: projectName }),
          );
          (span as unknown as { resource: typeof span.resource }).resource =
            merged;
        }
        // Idempotent: skip spans already carrying OpenInference attributes
        // (defensive against double application across batch retries).
        if (!isOpenInferenceSpan(span)) {
          addOpenInferenceAttributesToSpan(span);
        }
      } catch (err) {
        // Keep the un-projected span rather than losing the trace entirely.
        console.warn("OpenInference projection skipped a malformed span");
      }
    }
    return spans;
  };
}
