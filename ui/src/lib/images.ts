// URLs for the gimg:// protocol, which serves card images and symbols from the
// local cache and downloads them through the app's Scryfall client on a miss
// (IMG-01..03, IMG-07). Never point an <img> at Scryfall directly.
import { convertFileSrc } from "@tauri-apps/api/core";

export type ImageSize = "small" | "normal" | "large" | "png" | "art_crop" | "thumb";

/** What a card image (and its text placeholder) needs. */
export type CardLike = {
  printing_id: string;
  name: string;
  mana_cost: string | null;
  type_line: string;
  oracle_text: string | null;
  power: string | null;
  toughness: string | null;
  loyalty: string | null;
  image_faces: number;
};

function gimg(path: string): string {
  return convertFileSrc(path, "gimg");
}

export function cardImageUrl(printingId: string, size: ImageSize, face = 0): string {
  return gimg(`card/${printingId}/${size}/${face}`);
}

export function symbolUrl(symbol: string): string {
  return gimg(`symbol/${symbol}`);
}

export function setIconUrl(code: string): string {
  return gimg(`set/${code.toLowerCase()}`);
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
  CHAOS: "chaos",
  PW: "planeswalker",
  TK: "ticket",
};

/** A mana symbol in words for screen readers, e.g. "{W/U}" → "white or blue" (NFR-05). */
export function symbolWords(symbol: string): string {
  const inner = symbol.replace(/^\{|\}$/g, "").toUpperCase();
  if (/^\d+$/.test(inner)) return `${inner} generic`;
  if (inner === "½") return "half generic";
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
