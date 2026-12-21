# Library (collection) fixtures

Collection exports in each format Grimoire reads and writes (LIB-07), used by `crates/grimoire-formats/tests/collection.rs`. Every card is in `../bulk-sample.json`, so the tests run offline.

**These files are hand-made** from each tool's documented export headers and value spellings; they are not exports from the tools themselves. Replace any of them with a real export (same file name, cards from the fixture card data) when one is available; the tests describe what each file should contain.

All four describe the same library, so far as each tool can say it:

| Card | Copies | Printing | Finish | Condition | Language | Kind |
|---|---|---|---|---|---|---|
| Lightning Bolt | 4 | FDC 163 | nonfoil | NM | en | real |
| Llanowar Elves | 1 | M12 182 | foil | LP | ja | real |
| Sol Ring | 1 | any | nonfoil | — | en | proxy (Moxfield and generic only) |
| Counterspell | 2 | DMR 45 | nonfoil | MP | en | real |

| File | Shape | What it exercises |
|---|---|---|
| `moxfield.csv` | Moxfield collection | Every field quoted, `Edition` as set code, spelled-out conditions, language names, `Proxy` column, blank set for "any printing" |
| `archidekt.csv` | Archidekt collection | `Finish` (Normal/Foil), short conditions, `EN`/`JA` codes, `Edition Name` + `Edition Code` |
| `manabox.csv` | ManaBox | Uppercase set codes, `normal`/`foil`, `near_mint`/`light_played`/`played`, extra columns |
| `generic.csv` | Spreadsheet | Semicolons, short headers (`Qty`, `Cond`, `Lang`), yes/no columns, loose names and a typo |
