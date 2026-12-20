// URLs for the gimg:// protocol, which serves card images and symbols from the
// local cache and downloads them through the app's Scryfall client on a miss
// (IMG-01..03, IMG-07). Never point an <img> at Scryfall directly.
import { convertFileSrc } from "@tauri-apps/api/core";

export type ImageSize = "small" | "normal" | "large" | "png" | "art_crop";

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
