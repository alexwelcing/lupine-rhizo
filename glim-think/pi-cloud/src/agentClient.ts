import type { Command } from "./agentNotebook";

export const notebookEndpoint = "https://rhizo.internal/notebook";

// For trusted Worker tools. Build a new service request, never forward an
// incoming Request, caller identity, model transcript, Access cookie or token.
// The caller retains the command for exact retries and handles 409 explicitly.
export function agentRequest(binding: Pick<Fetcher, "fetch">, capability: string, command: Command) {
  if (!/^[0-9a-f]{64}$/.test(capability)) throw Error("Missing review capability");
  return binding.fetch(notebookEndpoint, {
    method: "POST", headers: { "Content-Type": "application/json", Authorization: "Bearer " + capability },
    body: JSON.stringify(command), redirect: "manual",
  });
}
