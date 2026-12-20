#!/usr/bin/env python3
"""Build the checked-in test fixtures from real Scryfall bulk files (NFR-08).

Usage:
    python3 -I fixtures/tools/make_sample.py CARDS.jsonl.gz RULINGS.jsonl.gz SETS.json

Writes fixtures/bulk-sample.json, fixtures/rulings-sample.json and
fixtures/sets-sample.json. Standard library only. See fixtures/README.md.
"""

import gzip
import json
import os
import sys
from collections import defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.dirname(HERE)

# Per-layout examples kept (every layout in the file gets at least this many).
PER_LAYOUT = 6
# Battles are `transform` cards whose front face is a Battle.
BATTLES = 3
# Printings kept per named card (more than one exercises the printings table).
MAX_PRINTINGS = {"Sol Ring": 8, "Lightning Bolt": 8, "Forest": 3, "Island": 3,
                 "Swamp": 3, "Mountain": 3, "Plains": 3, "Command Tower": 3,
                 "Counterspell": 4, "Llanowar Elves": 4}
DEFAULT_MAX_PRINTINGS = 1
NON_ENGLISH = 3
ALCHEMY = 3

# Commander staples, partners/backgrounds/companions, banned and restricted
# cards, and rules-text oddities that search and legality code must handle.
NAMED = """
Sol Ring|Command Tower|Arcane Signet|Cultivate|Kodama's Reach|Swords to Plowshares|Path to Exile
Counterspell|Cyclonic Rift|Rhystic Study|Smothering Tithe|Lightning Greaves|Swiftfoot Boots
Beast Within|Chaos Warp|Eternal Witness|Demonic Tutor|Toxic Deluge|Wrath of God|Blasphemous Act
Thrasios, Triton Hero|Tymna the Weaver|Kraum, Ludevic's Opus|Ishai, Ojutai Dragonspeaker
Kenrith, the Returned King|Atraxa, Praetors' Voice|Edgar Markov|The Ur-Dragon|Krenko, Mob Boss
Meren of Clan Nel Toth|Korvold, Fae-Cursed King|Chulane, Teller of Tales|Yuriko, the Tiger's Shadow
Wilson, Refined Grizzly|Raised by Giants|Candlekeep Sage|Lurrus of the Dream-Den|Jegantha, the Wellspring
Pir, Imaginative Rascal|Toothy, Imaginary Friend|Forest|Island|Swamp|Mountain|Plains|Wastes
Snow-Covered Forest|Lightning Bolt|Llanowar Elves|Birds of Paradise|Black Lotus|Ancestral Recall
Mana Crypt|Jeweled Lotus|Brainstorm|Ponder|Dark Ritual|Doubling Season|Parallel Lives
Anointed Procession|Blood Artist|Zulaport Cutthroat|Viscera Seer|Ashnod's Altar|Phyrexian Altar
Skullclamp|Soul Warden|Rampant Growth|Farseek|Nature's Lore|Three Visits
Avenger of Zendikar|Craterhoof Behemoth|Fact or Fiction|Necropotence|Sylvan Library
Commander's Sphere|Mind Stone|Evolving Wilds|Exotic Orchard|Reliquary Tower|Bojuka Bog|Strip Mine
Life from the Loam|Reanimate|Animate Dead|Entomb|Hedron Crab|Little Girl|Gleemax|Tarmogoyf
Dryad Arbor|Ancestral Vision|Kozilek, Butcher of Truth|Nissa, Who Shakes the World|Hydroid Krasis
Fireball|Kitchen Finks|Gitaxian Probe|Dismember|Birthing Pod|Bonecrusher Giant // Stomp|Brazen Borrower // Petty Theft
Valakut Awakening // Valakut Stoneforge|Delver of Secrets // Insectile Aberration
Huntmaster of the Fells // Ravager of the Fells|Akki Lavarunner // Tok-Tok, Volcano Born
Fire // Ice|Wear // Tear|Commit // Memory|Expansion // Explosion|History of Benalia
The Eldest Reborn|Wizard Class|Student of Warfare|Arcane Proxy|Gemrazer|Relentless Rats
Shadowborn Apostle|Seven Dwarves|Persistent Petitioners|Hullbreacher|Golos, Tireless Pilgrim
Bruna, the Fading Light|Gisela, the Broken Blade|Brisela, Voice of Nightmares|Treasure
Esika's Chariot|Dockside Extortionist|Gaea's Cradle|Grim Monolith|Mox Diamond|Force of Will
""".replace("\n", "|").split("|")
NAMED = {n.strip() for n in NAMED if n.strip()}


def card_name(c):
    return c["name"]


def main(cards_path, rulings_path, sets_path):
    picked = {}  # id -> record line
    per_layout = defaultdict(int)
    per_name = defaultdict(int)
    battles = non_english = alchemy = 0

    with gzip.open(cards_path, "rt", encoding="utf-8") as f:
        for line in f:
            c = json.loads(line)
            name, layout = card_name(c), c["layout"]
            take = False
            if name in NAMED and c["lang"] == "en":
                if per_name[name] < MAX_PRINTINGS.get(name, DEFAULT_MAX_PRINTINGS):
                    per_name[name] += 1
                    take = True
            elif per_layout[layout] < PER_LAYOUT and layout != "normal":
                per_layout[layout] += 1
                take = True
            elif battles < BATTLES and "Battle" in c.get("type_line", ""):
                battles += 1
                take = True
            elif non_english < NON_ENGLISH and c["lang"] != "en":
                non_english += 1
                take = True
            elif alchemy < ALCHEMY and name.startswith("A-"):
                alchemy += 1
                take = True
            if take:
                picked[c["id"]] = c

    missing = sorted(n for n in NAMED if per_name[n] == 0)
    if missing:
        print("warning: named cards not found:", ", ".join(missing), file=sys.stderr)

    cards = sorted(picked.values(), key=lambda c: (c["name"], c["set"], c["collector_number"], c["id"]))

    oracle_ids = set()
    for c in cards:
        if "oracle_id" in c:
            oracle_ids.add(c["oracle_id"])
        for face in c.get("card_faces", []):
            if "oracle_id" in face:
                oracle_ids.add(face["oracle_id"])

    rulings = []
    with gzip.open(rulings_path, "rt", encoding="utf-8") as f:
        for line in f:
            r = json.loads(line)
            if r["oracle_id"] in oracle_ids:
                rulings.append(r)
    rulings.sort(key=lambda r: (r["oracle_id"], r["published_at"], r["comment"]))

    with open(sets_path, encoding="utf-8") as f:
        all_sets = json.load(f)["data"]
    codes = {c["set"] for c in cards}
    sets = sorted((s for s in all_sets if s["code"] in codes), key=lambda s: s["code"])

    write_array(os.path.join(OUT, "bulk-sample.json"), cards)
    write_array(os.path.join(OUT, "rulings-sample.json"), rulings)
    with open(os.path.join(OUT, "sets-sample.json"), "w", encoding="utf-8") as f:
        f.write('{"object":"list","has_more":false,"data":')
        write_items(f, sets)
        f.write("}\n")

    layouts = defaultdict(int)
    for c in cards:
        layouts[c["layout"]] += 1
    print(f"{len(cards)} printings, {len(oracle_ids)} oracle ids, {len(rulings)} rulings, {len(sets)} sets")
    print("layouts:", dict(sorted(layouts.items())))


def write_items(f, items):
    """One compact record per line: valid JSON, and diffs stay readable."""
    f.write("[\n")
    for i, item in enumerate(items):
        f.write(json.dumps(item, ensure_ascii=False, separators=(",", ":")))
        f.write(",\n" if i + 1 < len(items) else "\n")
    f.write("]")


def write_array(path, items):
    with open(path, "w", encoding="utf-8") as f:
        write_items(f, items)
        f.write("\n")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*sys.argv[1:])
