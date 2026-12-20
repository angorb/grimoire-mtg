# Decklist fixtures

Lists in each format Grimoire imports (IO-01..07), used by `crates/grimoire-formats/tests/import_export.rs`. Every card is in `../bulk-sample.json`, so the tests run offline.

**These files are hand-made** to follow each tool's export format as published or commonly seen; they are not exports from the tools themselves. Replace any of them with a real export (same file name, cards from the fixture card data) when one is available; the tests describe what each file should contain.

| File | Shape | What it exercises |
|---|---|---|
| `arena-companion.txt` | MTG Arena | `About`/`Name`, `Companion`, `Deck`, `Sideboard`; Arena names (adventure front face, `Fire // Ice`); set codes like `PLST` with `BLC-147` numbers |
| `mtgo-commander.txt` | MTGO `.txt` | No headers; commanders after the blank line, as MTGO stores them |
| `mtgo-modern.dek` | MTGO `.dek` | CatIDs, `Sideboard="true"`, `Fire/Ice` names, a card known only by CatID |
| `moxfield-commander.txt` | Moxfield text | Commanders in the first group, `(SET) 123` printings, `*F*`, `SIDEBOARD:` |
| `moxfield.csv` | Moxfield CSV | Quoted columns, `Edition`, `Foil`, `Tags`, ignored columns |
| `archidekt-commander.txt` | Archidekt text | `1x`, lowercase sets, `[Category]` with `{top}`/`{noDeck}` flags, `^labels^` |
| `archidekt.csv` | Archidekt CSV | `Edition Name` + `Edition Code`, `Category` as zone or tag, `MTGO ID` |
| `generic.csv` | Spreadsheet CSV | Semicolons, unusual headers, loose names, a typo |
| `grimoire.json` | Grimoire JSON | Oracle IDs, printings by ID or set/number, tags, notes, maybeboard |
