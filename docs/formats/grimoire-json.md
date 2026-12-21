# Grimoire deck file (`.json`, schema 1)

Grimoire's own deck format (IO-07). It keeps everything about a deck: the description, each card's tags (categories), note and chosen printing. Use it for backups and for moving decks between Grimoire installs.

## Example

```json
{
  "grimoire": "deck",
  "schema": 1,
  "exported_at": "2026-12-21T10:00:00Z",
  "card_data": "2026-12-19",
  "deck": {
    "name": "Bant Partners",
    "format": "commander",
    "description": "Ramp into **Thrasios** activations.",
    "entries": [
      {
        "zone": "commander",
        "quantity": 1,
        "name": "Thrasios, Triton Hero",
        "oracle_id": "…",
        "printing": { "scryfall_id": "…", "set": "c16", "collector_number": "46" },
        "tags": ["Draw", "Win-con"],
        "note": "Pay attention to mana."
      }
    ]
  }
}
```

## Fields

| Field | Required | Meaning |
|---|---|---|
| `grimoire` | yes | `"deck"` for a deck file (this table), `"library"` for a library file (below). Files without it are refused. |
| `schema` | yes | Whole number. This page describes schema `1`. Grimoire refuses files with a schema newer than it knows and says to update. |
| `exported_at` | no | RFC 3339 time the file was written. Informational. |
| `card_data` | no | Date of the Scryfall card data the exporter had (`YYYY-MM-DD`). Informational. |
| `deck.name` | yes | Deck name. |
| `deck.format` | yes | One of `commander`, `brawl`, `standardbrawl`, `standard`, `pioneer`, `modern`, `legacy`, `vintage`, `pauper`, `limited`, `casual`. An unknown value is imported as a guess the user can change. |
| `deck.description` | no | Markdown. |
| `deck.entries` | no | The cards, in display order. |
| `entries[].zone` | yes | `commander`, `companion`, `main`, `side` or `maybe`. Unknown values go to `main`. |
| `entries[].quantity` | yes | 1 to 999. |
| `entries[].name` | yes | The card's name. Used to find the card when `oracle_id` is missing or unknown. |
| `entries[].oracle_id` | no | Scryfall Oracle ID. Tried first. |
| `entries[].printing` | no | The chosen printing: `scryfall_id`, else `set` + `collector_number`. Left out when the entry uses the default printing. A printing that isn't one of the card's printings is ignored and shown on the import review. |
| `entries[].tags` | no | Categories, in order. |
| `entries[].note` | no | Markdown. |

## Rules for readers

- Unknown fields anywhere are ignored, so later schema-1 writers may add optional fields.
- A change that older readers would misread raises `schema`.
- Folder, view settings and undo history are not part of the file: they belong to one library.

## Library file (LIB-08)

The same format holds the library (the cards you own) with `"grimoire": "library"` and a `library` list instead of `deck`. Library → Export → Grimoire JSON writes it; importing it (Library → Add a list…) adds the lines to the library. Schema `1`, with the same reader rules as deck files.

```json
{
  "grimoire": "library",
  "schema": 1,
  "exported_at": "2026-12-20T18:00:00Z",
  "card_data": "2026-12-19",
  "library": [
    {
      "quantity": 4,
      "name": "Lightning Bolt",
      "oracle_id": "4457ed35-7c10-48c8-9776-456485fdf070",
      "printing": { "scryfall_id": "0852f9f3-d7ef-4d31-93e3-93bc7c5a4ec9", "set": "fdc", "collector_number": "163" },
      "kind": "real",
      "finish": "nonfoil",
      "language": "en",
      "condition": "NM"
    },
    { "quantity": 1, "name": "Sol Ring", "kind": "proxy", "finish": "nonfoil", "language": "en", "note": "Printed at home" }
  ]
}
```

| Field | Required | Meaning |
|---|---|---|
| `grimoire` | yes | `"library"`. |
| `library` | no | The lines, by name. |
| `library[].quantity` | yes | 1 or more. |
| `library[].name` | yes | The card's name. Used to find the card when `oracle_id` is missing or unknown. |
| `library[].oracle_id` | no | Scryfall Oracle ID. Tried first. |
| `library[].printing` | no | The printing owned: `scryfall_id`, else `set` + `collector_number`. Left out for "any printing". |
| `library[].kind` | no | `real` (default) or `proxy`. |
| `library[].finish` | no | `nonfoil` (default), `foil` or `etched`. |
| `library[].language` | no | Scryfall language code; default `en`. |
| `library[].condition` | no | `NM`, `LP`, `MP`, `HP` or `DMG`. Left out when not recorded. |
| `library[].note` | no | Plain text. |

Ownership is counted per Oracle card, so the printing, finish, condition and language describe the copies without changing which decks they cover.
