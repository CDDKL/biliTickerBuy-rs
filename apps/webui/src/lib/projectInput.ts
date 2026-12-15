/** Matches a numeric project id input and returns the id, or null when not a valid id. */
export function extractProjectId(input: string): number | null {
  const t = input.trim();
  if (!t) return null;
  if (/^\d+$/.test(t)) {
    const n = Number(t);
    return Number.isSafeInteger(n) && n > 0 ? n : null;
  }
  const qIndex = t.indexOf("?");
  if (qIndex < 0) return null;
  const query = t.slice(qIndex + 1).split("#")[0] ?? "";
  for (const pair of query.split("&")) {
    const [key, value] = pair.split("=", 2);
    if ((key === "id" || key === "project_id") && value && /^\d+$/.test(value)) {
      const n = Number(value);
      if (Number.isSafeInteger(n) && n > 0) return n;
    }
  }
  return null;
}

/** Returns whether the input is a complete activity id or supported activity link. */
export function isProjectInputQueryable(input: string): boolean {
  return extractProjectId(input) !== null;
}
