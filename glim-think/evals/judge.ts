/** Low-cost Responses model with structured outputs. Keep separate from deep routing. */
export function judgeModel(): string {
  const id = process.env.OPENAI_EVAL_MODEL?.trim() || "gpt-6-luna";
  if (!id.startsWith("gpt-")) throw new Error("OPENAI_EVAL_MODEL must be a GPT model id");
  return id;
}
