# Test fixtures

Small, real Scryfall data checked in so tests never touch the network (NFR-08).

| File | Contents |
|---|---|
| `bulk-sample.json` | 316 printings / 229 Oracle cards from the **Default Cards** bulk file, as a JSON array with one record per line. |
| `rulings-sample.json` | Every ruling for those Oracle IDs, from the **Rulings** bulk file. |
| `sets-sample.json` | The `/sets` response, filtered to the sets those printings belong to. |
| `symbology-sample.json` | The full `/symbology` response (84 symbols), one symbol per line. |

## What is covered

- **Every layout present in the bulk file**, at least 6 printings each: adventure, art_series, augment, case, class, double_faced_token, emblem, flip, front_card, host, leveler, meld (all three parts of Bruna + Gisela → Brisela), modal_dfc, mutate, normal, planar, prepare, prototype, reversible_card, saga, scheme, split (incl. aftermath and fuse), token, transform, vanguard.
- **Battles** (transform cards with a Battle front face), which have no layout of their own.
- **Commander staples**, partners (Thrasios/Tymna/Kraum/Ishai, Pir/Toothy), backgrounds (Wilson + Raised by Giants, Candlekeep Sage), companions (Lurrus, Jegantha), and banned/restricted cards (Mana Crypt, Jeweled Lotus, Black Lotus, Ancestral Recall…).
- **Data edge cases**: reversible cards whose `oracle_id` is only on the faces, non-English-only printings, Alchemy `A-` names, color indicators without mana cost (Ancestral Vision, Dryad Arbor), fractional and huge mana values (Little Girl, Gleemax), `*` power (Tarmogoyf), X/hybrid/Phyrexian costs, cards with several printings (Sol Ring, Lightning Bolt, basics) for printing-level tests.

## Regenerating

The generator is deterministic for a given set of input files and uses only the Python standard library.

```bash
mkdir -p fixtures/.cache && cd fixtures/.cache
UA="Grimoire/dev (fixture generation)"
# 1. Read the current file URLs from the bulk-data index (never hard-code them; DATA-02).
curl -sS -H "User-Agent: $UA" -H "Accept: application/json" https://api.scryfall.com/bulk-data -o bulk-data.json
# 2. Download Default Cards and Rulings using the `jsonl_download_uri` of the
#    `default_cards` and `rulings` entries, plus the sets list.
curl -sS -H "User-Agent: $UA" -O "<default_cards jsonl_download_uri>"
curl -sS -H "User-Agent: $UA" -O "<rulings jsonl_download_uri>"
curl -sS -H "User-Agent: $UA" -H "Accept: application/json" https://api.scryfall.com/sets -o sets.json
curl -sS -H "User-Agent: $UA" -H "Accept: application/json" https://api.scryfall.com/symbology -o symbology.json
cd ../..
python3 -I fixtures/tools/make_sample.py fixtures/.cache/default-cards-*.jsonl.gz fixtures/.cache/rulings-*.jsonl.gz fixtures/.cache/sets.json
```

`symbology-sample.json` is `symbology.json` rewritten with one symbol per line (not filtered).

`fixtures/.cache/` is git-ignored. The current fixture was generated from the bulk files dated 2026-12-19 (`default-cards-20261219220640.jsonl.gz`, `rulings-20261219220032.jsonl.gz`).

To pick different cards, edit `NAMED`, `PER_LAYOUT` or `MAX_PRINTINGS` at the top of `tools/make_sample.py`. Tests assert on specific cards in the sample, so run `cargo test` after regenerating.

Card data © Wizards of the Coast; provided by Scryfall under its [data guidelines](https://scryfall.com/docs/api).
