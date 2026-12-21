// Searching the glossary (HELP-08).

export type Term = { term: string; also: string[]; text: string };

/** Best match first: 0 a name starts with it, 1 a name contains it, 2 the definition does. */
function rank(t: Term, q: string): number | null {
  const names = [t.term, ...t.also].map((n) => n.toLowerCase());
  if (names.some((n) => n.startsWith(q))) return 0;
  if (names.some((n) => n.includes(q))) return 1;
  return t.text.toLowerCase().includes(q) ? 2 : null;
}

/** Terms matching a search, best first and then by name; all of them when it is blank. */
export function findTerms<T extends Term>(terms: T[], query: string): T[] {
  const q = query.trim().toLowerCase();
  return terms
    .map((t) => ({ t, r: q ? rank(t, q) : 0 }))
    .filter((x): x is { t: T; r: number } => x.r !== null)
    .sort((a, b) => a.r - b.r || a.t.term.localeCompare(b.t.term))
    .map((x) => x.t);
}
