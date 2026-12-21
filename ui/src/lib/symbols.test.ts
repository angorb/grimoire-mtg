// Run with `npm test` (node --test; Node strips the types itself).
import { test } from "node:test";
import assert from "node:assert/strict";
import { costWords, manaParts, symbolWords, textParts, textWords } from "./symbols.ts";

test("text with symbols splits into text and symbols", () => {
  assert.deepEqual(textParts("{T}: Add {G}."), [
    { symbol: "{T}" },
    { text: ": Add " },
    { symbol: "{G}" },
    { text: "." },
  ]);
});

test("plain text stays one part, empty text has none", () => {
  assert.deepEqual(textParts("Flying"), [{ text: "Flying" }]);
  assert.deepEqual(textParts(""), []);
});

test("hybrid, Phyrexian, numbers and special symbols are symbols", () => {
  for (const s of [
    "{W/U}",
    "{2/W}",
    "{G/P}",
    "{W/U/P}",
    "{C/W}",
    "{10}",
    "{1000000}",
    "{½}",
    "{∞}",
    "{S}",
    "{E}",
    "{Q}",
    "{X}",
    "{CHAOS}",
    "{PW}",
    "{TK}",
    "{HW}",
  ]) {
    assert.deepEqual(textParts(`Pay ${s}.`), [{ text: "Pay " }, { symbol: s }, { text: "." }], s);
  }
});

test("braces that are not symbols stay text", () => {
  for (const s of ["{tap}", "{}", "{ W }", "{W", "W}", "{ABCDEFGHIJKLM}", "{W//U}", "{/W}"]) {
    assert.deepEqual(textParts(`a ${s} b`), [{ text: `a ${s} b` }], s);
  }
});

test("adjacent symbols and line breaks", () => {
  assert.deepEqual(textParts("{2}{W}{W}\n{T}"), [
    { symbol: "{2}" },
    { symbol: "{W}" },
    { symbol: "{W}" },
    { text: "\n" },
    { symbol: "{T}" },
  ]);
});

test("symbols in words", () => {
  assert.equal(symbolWords("{T}"), "tap");
  assert.equal(symbolWords("{Q}"), "untap");
  assert.equal(symbolWords("{3}"), "3 generic");
  assert.equal(symbolWords("{W/U}"), "white or blue");
  assert.equal(symbolWords("{2/W}"), "2 generic or white");
  assert.equal(symbolWords("{G/P}"), "Phyrexian green");
  assert.equal(symbolWords("{W/U/P}"), "Phyrexian white or blue");
  assert.equal(symbolWords("{½}"), "half generic");
  assert.equal(symbolWords("{HW}"), "half white");
  assert.equal(symbolWords("{∞}"), "infinity");
  assert.equal(symbolWords("{CHAOS}"), "chaos");
});

test("mana costs keep working", () => {
  assert.deepEqual(manaParts("{1}{G} // {U}"), [
    { symbol: "{1}" },
    { symbol: "{G}" },
    { text: " // " },
    { symbol: "{U}" },
  ]);
  assert.equal(costWords("{2}{B}{G}"), "2 generic, black, green");
  assert.equal(costWords("{1}{G} // {U}"), "1 generic, green; back face: blue");
});

test("text with symbols in words, for labels", () => {
  assert.equal(textWords("{T}: Add {G}."), "tap: Add green.");
  assert.equal(textWords("Ward {2}"), "Ward 2 generic");
  assert.equal(textWords("no symbols {here}"), "no symbols {here}");
});
