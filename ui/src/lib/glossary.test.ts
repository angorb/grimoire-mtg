import { test } from "node:test";
import assert from "node:assert/strict";
import { findTerms } from "./glossary.ts";

const TERMS = [
  { term: "Scry", also: ["scries"], text: "Look at the top cards of your library." },
  { term: "Mill", also: ["milled"], text: "Put cards from the top of a library into a graveyard." },
  { term: "First strike", also: [], text: "Deals combat damage first." },
  { term: "Double strike", also: [], text: "Deals first-strike and regular damage." },
];
const names = (q: string) => findTerms(TERMS, q).map((t) => t.term);

test("a blank search lists every term by name", () => {
  assert.deepEqual(names("  "), ["Double strike", "First strike", "Mill", "Scry"]);
});

test("other forms and any case match", () => {
  assert.deepEqual(names("SCRIES"), ["Scry"]);
  assert.deepEqual(names("milled"), ["Mill"]);
});

test("names come before definitions", () => {
  assert.deepEqual(names("first"), ["First strike", "Double strike"]);
  assert.deepEqual(names("strike"), ["Double strike", "First strike"]);
  assert.deepEqual(names("library"), ["Mill", "Scry"]);
});

test("nothing matches nonsense", () => {
  assert.deepEqual(names("zzz"), []);
});
