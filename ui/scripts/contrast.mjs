// WCAG contrast check for the theme colors in src/app.css (NFR-05).
// Text needs 4.5:1; focus rings and form-control edges need 3:1 (WCAG 2.2
// 1.4.3 and 1.4.11). Run with `npm run contrast`; exits 1 on any failure.

import { readFileSync } from "node:fs";
import process from "node:process";

const css = readFileSync(new URL("../src/app.css", import.meta.url), "utf8");

/** The custom properties declared directly inside the first block that starts with `selector {`. */
function block(selector) {
  const start = css.indexOf(`${selector} {`);
  if (start < 0) throw new Error(`no ${selector} block in app.css`);
  const body = css.slice(start + selector.length + 2, css.indexOf("}", start));
  return Object.fromEntries(
    [...body.matchAll(/(--[\w-]+):\s*(#[0-9a-fA-F]{6})/g)].map((m) => [m[1], m[2]]),
  );
}

const light = block(":root");
const darkMedia = block("@media (prefers-color-scheme: dark)");
const darkExplicit = block(':root[data-theme="dark"]');
const themes = { light, dark: { ...light, ...darkExplicit } };

function luminance(hex) {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function ratio(a, b) {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

// [foreground, background, minimum, what it is]
const PAIRS = [
  ["--text", "--bg", 4.5, "body text"],
  ["--text", "--surface", 4.5, "text on panels"],
  ["--muted", "--bg", 4.5, "secondary text"],
  ["--muted", "--surface", 4.5, "secondary text on panels"],
  ["--accent", "--bg", 4.5, "links and accent text"],
  ["--accent", "--surface", 4.5, "links and accent text on panels"],
  ["--accent-text", "--accent", 4.5, "text on accent buttons"],
  ["--danger", "--bg", 4.5, "problem text"],
  ["--danger", "--surface", 4.5, "problem text on panels"],
  ["--ok", "--surface", 4.5, "legal / OK text"],
  ["--focus", "--bg", 3, "focus ring"],
  ["--focus", "--surface", 3, "focus ring on panels"],
  ["--control-border", "--bg", 3, "form control edges"],
  ["--control-border", "--surface", 3, "form control edges on panels"],
];

let failed = 0;
// The "match system" dark colors must be the same as the chosen dark theme.
for (const key of new Set([...Object.keys(darkMedia), ...Object.keys(darkExplicit)])) {
  if (darkMedia[key] !== darkExplicit[key]) {
    console.log(`FAIL dark: ${key} differs between the system-dark and dark-theme blocks`);
    failed++;
  }
}
for (const [name, colors] of Object.entries(themes)) {
  for (const [fg, bg, min, what] of PAIRS) {
    if (!colors[fg] || !colors[bg]) {
      console.log(`FAIL ${name}: ${fg} or ${bg} is not defined`);
      failed++;
      continue;
    }
    const r = ratio(colors[fg], colors[bg]);
    const ok = r >= min;
    if (!ok) failed++;
    console.log(
      `${ok ? "ok  " : "FAIL"} ${name.padEnd(5)} ${r.toFixed(2).padStart(5)}:1 (needs ${min}) ${what}: ${fg} ${colors[fg]} on ${bg} ${colors[bg]}`,
    );
  }
}
process.exit(failed ? 1 : 0);
