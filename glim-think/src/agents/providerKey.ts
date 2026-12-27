/** Accept raw direct-provider credentials and common dotenv/header paste formats.
 * Reject embedded whitespace instead of sending a malformed header. */
export function providerKey(raw?: string): string {
  const trimmed = raw?.trim() ?? "";
  const value = trimmed.replace(/^(['"])(.*)\1$/, "$2").trim().replace(/^Bearer +(?=sk-)/i, "");
  return /[\s"'\x00-\x1f\x7f]/.test(value) ? "" : value;
}
