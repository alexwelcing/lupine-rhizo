interface ElasticRow {
  element: string | null;
  pair_style: string | null;
  reference: number;
  predicted: number | null;
}

function pearson(data: ElasticRow[]) {
  const n = data.length;
  if (n < 3) return NaN;
  const mx = data.reduce((s, r) => s + r.reference, 0) / n;
  // Preserve the original arithmetic's treatment of null predictions.
  const my = data.reduce((s, r) => s + (r.predicted ?? 0), 0) / n;
  let num = 0, dx = 0, dy = 0;
  for (const r of data) {
    const x = r.reference - mx;
    const y = (r.predicted ?? 0) - my;
    num += x * y;
    dx += x ** 2;
    dy += y ** 2;
  }
  return dx > 0 && dy > 0 ? num / Math.sqrt(dx * dy) : NaN;
}

/** Screen the same observations for pooled and within-group correlations. */
export async function analyzeRunCausal(db: D1Database, {
  element, excludeStyles = [], onlyStyles = [],
}: { element?: string | null; excludeStyles?: string[]; onlyStyles?: string[] } = {}) {
  const conditions = ["property IN ('C11', 'C12', 'C44')", "reference != 0"];
  const bindings: string[] = [];
  if (element) {
    conditions.push("element = ?");
    bindings.push(element);
  }
  // Bind each list as one value so long style lists fit D1's parameter limit.
  if (excludeStyles.length) {
    conditions.push("pair_style NOT IN (SELECT value FROM json_each(?))");
    bindings.push(JSON.stringify(excludeStyles.map(String)));
  }
  if (onlyStyles.length) {
    conditions.push("pair_style IN (SELECT value FROM json_each(?))");
    bindings.push(JSON.stringify(onlyStyles.map(String)));
  }

  const { results: rows } = await db.prepare(
    `SELECT element, pair_style, reference, predicted FROM records WHERE ${conditions.join(" AND ")}`,
  ).bind(...bindings).all<ElasticRow>();

  const pooledR = pearson(rows);
  const byElement: Record<string, ElasticRow[]> = Object.create(null);
  const byStyle: Record<string, ElasticRow[]> = Object.create(null);
  for (const row of rows) {
    (byElement[String(row.element)] ??= []).push(row);
    (byStyle[String(row.pair_style)] ??= []).push(row);
  }
  const withinElement = Object.entries(byElement).map(([element, data]) => ({
    element, n: data.length, r: +pearson(data).toFixed(4),
  }));
  const withinPairStyle = Object.entries(byStyle).map(([pair_style, data]) => ({
    pair_style, n: data.length, r: +pearson(data).toFixed(4),
  }));
  const pooledCorrelation = +pooledR.toFixed(4);
  const simpsonsParadoxes = withinElement
    .filter(w => !isNaN(w.r) && !isNaN(pooledR) && Math.sign(w.r) !== Math.sign(pooledR))
    .map(w => ({ element: w.element, withinR: w.r, pooledR: pooledCorrelation }));
  return {
    pooledCorrelation, pooledN: rows.length, withinElement, withinPairStyle,
    simpsonsParadoxes, paradoxDetected: simpsonsParadoxes.length > 0,
  };
}
