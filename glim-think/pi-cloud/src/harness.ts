import { BACKGROUND_CONTEXT as context } from "@earendil-works/chord/context";
import type { ProviderStreams } from "@earendil-works/pi-ai";
import { openAICompletionsApi } from "@earendil-works/pi-ai/api/openai-completions.lazy";
import { createModels, createProvider } from "@earendil-works/pi-ai/models";
import { AssistantEntry, createRegistry, Harness, type EntryRecord } from "@earendil-works/pi-durable";
import { openDurableObjectSqliteStorage } from "@earendil-works/pi-durable/storage/sqlite/cloudflare";

const provider = "rhizo";
const baseUrl = "https://binding.invalid/v1";

function answer(entry: EntryRecord | undefined) {
  const message = entry?.model?.[0];
  if (!entry || !AssistantEntry.is(entry) || message?.role !== "assistant" || message.stopReason !== "stop")
    throw new Error("Incomplete Pi turn");
  const text = message.content.map(part => {
    if (part.type !== "text") throw new Error("Expected a text response");
    return part.text;
  }).join("").trim();
  if (!text) throw new Error("Empty Pi response");
  return text;
}

/** One serialized, already authorized and metered turn in this object's single conversation. */
export async function turn(
  storage: DurableObjectStorage, model: string, id: string, text: string,
  complete: (input: unknown) => Promise<Response>, prefix = "pi_",
): Promise<string> {
  // Pi's OpenAI adapter needs a URL and a nonempty key. Neither represents a
  // service. Both dispatch paths consume only the JSON body in this isolate.
  let permitted = false;
  const local: typeof fetch = async (input, init) => {
    const request = new Request(input, init);
    if (!permitted || request.method !== "POST" || request.url !== baseUrl + "/chat/completions")
      throw new Error("Unexpected Pi dispatch");
    permitted = false;
    const body = await request.json<Record<string, unknown>>();
    if (body.model !== model || body.stream !== true || body.tools || body.tool_choice)
      throw new Error("Unexpected Pi request");
    const response = await complete(body);
    if (!response.ok) throw new Error("Model unavailable");
    return response;
  };
  const adapter = openAICompletionsApi();
  const api: ProviderStreams = {
    stream: (m, c, options) => adapter.stream(m, c, { ...options, fetch: local, maxRetries: 0 }),
    streamSimple: (m, c, options) => adapter.streamSimple(m, c, { ...options, fetch: local, maxRetries: 0 }),
  };
  const models = createModels();
  models.setProvider(createProvider({
    id: provider, name: "Rhizo", baseUrl, api,
    auth: { apiKey: { name: "Workers AI", resolve: async () => ({ auth: { apiKey: "unused" } }) } },
    models: [{
      id: model, name: model, provider, baseUrl, api: "openai-completions",
      reasoning: false, input: ["text"], contextWindow: 65536, maxTokens: 4096,
      cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
    }],
  }));
  const store = await openDurableObjectSqliteStorage(storage, { prefix });
  const harness = await Harness.open(store, {
    models, registry: createRegistry(),
    settings: {
      retry: { enabled: false, maxRetries: 0 }, compaction: { enabled: false },
      stream: { transport: "sse", cacheRetention: "none", maxRetries: 0, timeoutMs: 45_000 },
      restartLimit: 1, afterFailedRun: "withdraw",
    },
  }, context);
  try {
    // submit() enables scheduling. Keep it paused if a crash left earlier
    // work, or if the last input has no completed answer to carry forward.
    const state = await harness.inspect(context);
    if (state.tasks.length || state.submissions.length) throw new Error("Interrupted Pi turn");
    const root = await harness.root(context, {
      agent: { model: { provider, modelId: model }, tools: [], thinkingLevel: "off", maxTurns: 1 },
    });
    const last = (await root.entries({}, 1, undefined, context)).items[0];
    if (last) answer(last);
    permitted = true;
    const submission = await root.submit({ type: "input", content: text, requestId: id, whenBusy: "reject" }, context);
    const result = await submission.wait(context);
    if (result.status !== "done" || result.type !== "input") throw new Error("Pi turn failed");
    return answer(await root.commit(tx => tx.entry(AssistantEntry, result.answer), context));
  } finally {
    permitted = false;
    await harness.close(context);
  }
}
