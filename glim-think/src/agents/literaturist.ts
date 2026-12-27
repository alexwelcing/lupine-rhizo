/**
 * Literaturist (λ): literature search, summarization, and citation.
 *
 * Think-based agent. Mirrors the pattern used by Theorist / Manifold / Causal:
 * - Workers AI default model (Llama 4 Scout 17B)
 * - SQLite-backed session memory (Think provides this)
 * - D1 ledger access via this.queryLedger / this.env.LEDGER
 * - Tool registration pattern using `tool({ description, inputSchema, execute })`
 *
 * Behavior on a critique question:
 *   1. Extract keywords from the prompt
 *   2. `search_papers` across requested sources (or all)
 *   3. `summarize_paper` on the top 3-5
 *   4. Synthesize a paragraph
 *   5. Cite via `cite_in_response`
 */

import { GlimThinkAgent } from "./base";
import { createWorkersAI } from "workers-ai-provider";
import { tool } from "ai";
import { z } from "zod";
import type { ToolSet } from "ai";
import { ALL_SOURCES, searchLiterature, rowToPaper } from "../literature";
import { respondToCritique } from "../critiques/dispatcher";

interface ClaimRow {
  claim_id: string;
  description: string | null;
  claim_type: string | null;
}

const STOPWORDS = new Set([
  "the", "a", "an", "and", "or", "of", "to", "in", "on", "for", "with", "by",
  "is", "are", "was", "were", "be", "been", "being", "this", "that", "these",
  "those", "it", "its", "as", "at", "from", "into", "via", "we", "our", "their",
  "they", "but", "if", "then", "than", "so", "do", "does", "did", "have", "has",
  "had", "not", "no", "yes", "what", "which", "who", "whom", "whose", "how",
  "search", "papers", "paper", "find", "related", "claim", "about",
]);

function extractKeywords(text: string, max = 8): string[] {
  const tokens = text
    .toLowerCase()
    .replace(/[^a-z0-9\s\-]/g, " ")
    .split(/\s+/)
    .filter((t) => t.length >= 3 && !STOPWORDS.has(t));
  // Dedup preserving order
  const seen = new Set<string>();
  const out: string[] = [];
  for (const t of tokens) {
    if (!seen.has(t)) {
      seen.add(t);
      out.push(t);
    }
    if (out.length >= max) break;
  }
  return out;
}

export class Literaturist extends GlimThinkAgent {
  /**
   * Llama 4 Scout 17B (Workers AI) for richer summarization. Literaturist
   * stays on the fast tier by design — it is NOT deepTier, so synthesize()
   * does not escalate it to the eval-aware multi-provider deep route.
   */
  getModel() {
    return createWorkersAI({ binding: this.env.AI })(
      "@cf/meta/llama-4-scout-17b-16e-instruct",
    );
  }

  // System prompt resolved via the prompt registry (getPrompt by class name)
  // inherited from GlimThinkAgent → enables Evolver-driven prompt evolution.

  getTools(): ToolSet {
    return {
      search_papers: tool({
        description:
          "Search the literature corpus for papers matching a query. Sources default to arxiv+semantic_scholar+openalex; pass an explicit list to restrict.",
        inputSchema: z.object({
          query: z.string().describe("Search query — keywords or natural language"),
          sources: z
            .array(z.enum(ALL_SOURCES))
            .optional()
            .describe("Restrict to these sources (e.g. ['arxiv', 'semantic_scholar'])"),
          max: z
            .number()
            .int()
            .positive()
            .max(50)
            .optional()
            .describe("Maximum papers per source (default 10)"),
        }),
        execute: async ({ query, sources, max }) => {
          return searchLiterature(this.env, query, { sources, max });
        },
      }),

      summarize_paper: tool({
        description:
          "Summarize a paper from the literature_papers D1 table by arXiv id or DOI in 3–5 bullet points.",
        inputSchema: z.object({
          arxivIdOrDoi: z
            .string()
            .describe("arXiv id (e.g. '2401.12345') or DOI (e.g. '10.1038/...')"),
        }),
        execute: async ({ arxivIdOrDoi }) => {
          const id = arxivIdOrDoi.trim();
          const rows = await this.queryLedger<Record<string, unknown>>(
            `SELECT doi, arxiv_id, title, authors_json, year, abstract, source, venue, fetched_at, raw_artifact_key
               FROM literature_papers WHERE doi = ?1 OR arxiv_id = ?1 LIMIT 1`,
            id,
          );

          if (rows.length === 0) {
            return {
              ok: false,
              message: "paper not found, run search_papers first",
              query: id,
            };
          }

          const paper = rowToPaper(rows[0]);
          const abstract = paper.abstract?.trim();
          if (!abstract) {
            return {
              ok: true,
              paper,
              summary:
                "No abstract available in the local cache; metadata only.",
            };
          }

          // Use the agent's Think model to produce a structured bullet summary.
          // We avoid re-implementing the chat loop here — caller (the LLM) can
          // re-invoke summarize_paper or just synthesize from the raw abstract.
          // Returning the raw abstract plus structured fields lets the model
          // do the bullet extraction in the next reasoning step.
          return {
            ok: true,
            paper: { doi: paper.doi, arxiv_id: paper.arxivId, title: paper.title,
              authors: paper.authors, year: paper.year, source: paper.source },
            abstract,
            instruction:
              "Summarize the abstract above in 3–5 bullet points covering: (1) problem, (2) method, (3) key result, (4) limitation, (5) relevance to interatomic potentials.",
          };
        },
      }),

      find_related_to_claim: tool({
        description:
          "Find literature related to a claim in the D1 claims table. Extracts keywords from the claim description, searches, and returns top 5.",
        inputSchema: z.object({
          claimId: z.string().describe("claim_id from the claims table"),
          max: z.number().int().positive().max(20).optional(),
        }),
        execute: async ({ claimId, max }) => {
          let rows: ClaimRow[] = [];
          try {
            rows = await this.queryLedger<ClaimRow>(
              `SELECT claim_id, description, claim_type
               FROM claims WHERE claim_id = ?1 LIMIT 1`,
              claimId,
            );
          } catch (e) {
            return {
              ok: false,
              message: `claims table unavailable: ${String(e)}`,
            };
          }

          if (rows.length === 0) {
            return { ok: false, message: "claim not found", claimId };
          }

          const claim = rows[0];
          const text = `${claim.claim_type ?? ""} ${claim.description ?? ""}`.trim();
          if (!text) {
            return { ok: false, message: "claim has no text to extract from", claim };
          }

          const keywords = extractKeywords(text);
          const query = keywords.join(" ");

          const response = await searchLiterature(this.env, query, { max: max ?? 5 });
          const cap = max ?? 5;
          const related = Object.values(response.results).flat().slice(0, cap);

          return {
            ok: Object.keys(response.errors).length < ALL_SOURCES.length,
            errors: response.errors,
            claimId,
            keywords,
            query,
            related,
          };
        },
      }),

      cite_in_response: tool({
        description:
          "Append a formatted citation block (DOIs/arXiv ids) to a completed critique response in the ledger and artifact store.",
        inputSchema: z.object({
          critiqueId: z.string().describe("critique_id from the critiques table"),
          paperDois: z
            .array(z.string())
            .min(1)
            .describe("DOIs or arXiv ids to cite"),
        }),
        execute: async ({ critiqueId, paperDois }) => {
          const critique = await this.env.LEDGER.prepare(
            "SELECT response_md FROM critiques WHERE id=?1 AND status='completed'",
          ).bind(critiqueId).first<{ response_md: string }>();
          if (!critique?.response_md) return { ok: false, message: "No completed response found" };
          const saved = await respondToCritique(this.env, critiqueId,
            critique.response_md + this.formatCitationBlock(paperDois), "literaturist");
          return { ok: Boolean(saved.critique), critiqueId, appended: paperDois.length };
        },
      }),
    };
  }

  /**
   * Initialize agent-local SQLite state.
   *
   * The agent only needs a small history of search queries for its own
   * memory — actual papers live in the D1 `literature_papers` table.
   */
  async onStart() {
    this.sql`
      CREATE TABLE IF NOT EXISTS literaturist_searches (
        search_id TEXT PRIMARY KEY,
        query TEXT,
        sources TEXT,
        result_count INTEGER,
        timestamp TEXT DEFAULT (datetime('now'))
      )
    `;
  }

  async getStorageStats(): Promise<Record<string, number>> {
    try {
      const rows = await this.sql`SELECT COUNT(*) AS n FROM literaturist_searches`;
      return { literaturist_searches: Number(rows[0]?.n ?? 0) };
    } catch {
      return { literaturist_searches: 0 };
    }
  }

  private formatCitationBlock(ids: string[]): string {
    const lines = ids.map((id) => {
      const isArxiv = /^\d{4}\.\d{4,5}(v\d+)?$/.test(id) || id.toLowerCase().startsWith("arxiv:");
      if (isArxiv) {
        const bare = id.toLowerCase().replace(/^arxiv:/, "");
        return `- arXiv:${bare} — https://arxiv.org/abs/${bare}`;
      }
      return `- doi:${id} — https://doi.org/${id}`;
    });
    return `\n\n## References\n${lines.join("\n")}\n`;
  }
}
