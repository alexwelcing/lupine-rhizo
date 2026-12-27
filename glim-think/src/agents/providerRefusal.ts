/** Only definitive pre-generation denials can safely leave work pending.
 * Never classify a timeout, an ordinary rate limit or arbitrary provider
 * prose as a billing rejection. Never return request or response content. */
export function providerRefusal(error: unknown): "access" | "billing" | null {
  const e = error as {
    statusCode?: number;
    message?: unknown;
    data?: { error?: { code?: string; type?: string } };
  } | null;
  if (e?.statusCode === 401 || e?.statusCode === 403) return "access";
  if (e?.statusCode === 402) return "billing";
  if (e?.statusCode !== 400 && e?.statusCode !== 429) return null;
  const detail = e.data?.error;
  const code = detail?.code ?? detail?.type;
  if (code === "insufficient_quota" || code === "billing_hard_limit_reached"
      || code === "billing_not_active" || code === "credit_balance_too_low") return "billing";
  // Anthropic reports a 400 invalid_request_error with no billing-specific code.
  return e.statusCode === 400 && typeof e.message === "string"
    && /^Your credit balance is too low\b/i.test(e.message) ? "billing" : null;
}
