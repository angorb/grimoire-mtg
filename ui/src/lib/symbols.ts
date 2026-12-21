// Mana and card symbols as text: splitting text into symbols and the
// symbols in words for screen readers (NFR-05, IMG-07). No imports, so
// `node --test` can run the tests without a bundler.

/** Text and symbols, in order. A part has either `text` or `symbol`. */
export type SymbolPart = { symbol?: string; text?: string };

// A symbol is one to three parts joined by "/": a number, ½, ∞ or up to five
// capital letters, e.g. {T}, {10}, {W/U}, {2/W}, {W/U/P}, {CHAOS}, {HW}.
const PART = "(?:[0-9]+|½|∞|[A-Z]{1,5})";
const SYMBOL = new RegExp(`\\{${PART}(?:/${PART}){0,2}\\}`, "g");

/** Splits card text into plain text and symbols; braces that aren't a symbol stay text. */
export function textParts(text: string): SymbolPart[] {
  const parts: SymbolPart[] = [];
  let at = 0;
  for (const m of text.matchAll(SYMBOL)) {
    if (m[0].length > 14) continue;
    if (m.index > at) parts.push({ text: text.slice(at, m.index) });
    parts.push({ symbol: m[0] });
    at = m.index + m[0].length;
  }
  if (at < text.length) parts.push({ text: text.slice(at) });
  return parts;
}

/** Card text with each symbol in words, for labels: "{T}: Add {G}." → "tap: Add green." */
export function textWords(text: string): string {
  return textParts(text)
    .map((p) => (p.symbol ? symbolWords(p.symbol) : p.text))
    .join("");
}

/** Splits "{2}{W}{W} // {U}" into symbols and plain separators. */
export function manaParts(cost: string): { symbol?: string; text?: string }[] {
  const parts: { symbol?: string; text?: string }[] = [];
  const re = /\{[^}]+\}|[^{]+/g;
  for (const m of cost.matchAll(re)) {
    const s = m[0];
    if (s.startsWith("{")) parts.push({ symbol: s });
    else parts.push({ text: s });
  }
  return parts;
}

const SYMBOL_WORDS: Record<string, string> = {
  W: "white",
  U: "blue",
  B: "black",
  R: "red",
  G: "green",
  C: "colorless",
  S: "snow",
  X: "X",
  Y: "Y",
  Z: "Z",
  T: "tap",
  Q: "untap",
  E: "energy",
  P: "Phyrexian",
  H: "half",
  "∞": "infinity",
  CHAOS: "chaos",
  PW: "planeswalker",
  TK: "ticket",
};

/** A mana symbol in words for screen readers, e.g. "{W/U}" → "white or blue" (NFR-05). */
export function symbolWords(symbol: string): string {
  const inner = symbol.replace(/^\{|\}$/g, "").toUpperCase();
  if (/^\d+$/.test(inner)) return `${inner} generic`;
  if (inner === "½") return "half generic";
  if (/^H[WUBRG]$/.test(inner)) return `half ${symbolWords(`{${inner[1]}}`)}`;
  const halves = inner.split("/");
  if (halves.length === 2 && halves[1] === "P") return `Phyrexian ${symbolWords(`{${halves[0]}}`)}`;
  if (halves.length === 3 && halves[2] === "P")
    return `Phyrexian ${symbolWords(`{${halves[0]}}`)} or ${symbolWords(`{${halves[1]}}`)}`;
  if (halves.length === 2)
    return `${symbolWords(`{${halves[0]}}`)} or ${symbolWords(`{${halves[1]}}`)}`;
  return SYMBOL_WORDS[inner] ?? inner;
}

/** A whole mana cost in words, e.g. "{2}{B}{G}" → "2 generic, black, green". */
export function costWords(cost: string): string {
  return cost
    .split("//")
    .map((face) =>
      manaParts(face)
        .filter((p) => p.symbol)
        .map((p) => symbolWords(p.symbol!))
        .join(", "),
    )
    .join("; back face: ");
}
