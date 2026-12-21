# How Grimoire finds synergies

Grimoire works out what each card does from its rules text, then matches cards that set something up with cards that reward it. The matching runs on your computer from fixed, readable rules. There is no AI model, no user data and no deck statistics from other players, apart from one popularity number used to break ties.

In short:

1. **Tag:** patterns read each card's text and give it tags, such as *Makes tokens* or *Sacrifice outlet*.
2. **Pair:** a short list says which tags feed which: *Makes tokens* feeds *Sacrifice outlet*.
3. **Compare:** a card's or deck's tags are looked up in those pairs to find partners and themes.
4. **Rank:** cards that connect with more of your deck come first.

The tags and pairs are data, not code: [`tags.toml`](../crates/grimoire-synergy/data/tags.toml).

## 1. Tagging cards

Every card is tagged once, when card data is installed, and the tags are stored with it. If a new version of Grimoire has different rules, the card data is rebuilt from the files already downloaded.

### Cleaning up the text

Two changes are made before the rules read a card:

- **Reminder text is removed.** Otherwise the explanation in parentheses would count as something the card does.
- **The card's own name becomes `~`,** as do phrases like "this creature". One pattern, "when ~ enters", then covers every card.

The text of all faces is read together, so a double-faced card gets the tags of both.

### Matching the rules

A rule matches on wording, on a keyword, or on the type line. It can also list exceptions. For example, a mana ability means *Ramp* unless the card is a land, and "exile target creature" means *Removal* unless the card then returns it, which is *Blink*.

A card can have any number of tags:

| Kind | Tags | Used for |
|---|---|---|
| Staples | Ramp, Card draw, Removal, Board wipe, Counterspell | Deck hints and category suggestions. They are in no pair, so they never create a synergy |
| Mechanics | Makes tokens, Makes artifact tokens, Sacrifice outlet, Cares about creatures dying, ETB trigger, Blink, +1/+1 counters, Proliferate, Graveyard recursion, Self-mill, Lifegain, Cares about lifegain, Artifacts matter, Spells matter | Synergies |
| Card types | Artifact, Instant or sorcery | Synergies; not shown on the card |
| Creature types | Elf, Zombie… | Tribal synergies; not shown on the card |
| Tribal payoffs | Elf payoff, Zombie payoff… | Tribal synergies |

A tribal payoff is a card whose text rewards a creature type, as in "Elves you control" or "other Goblins get". The list of creature types comes from the card data, so new types are picked up without a rule change.

You can see a card's tags in its details on the Search screen, and search for them with `tag:`, for example `tag:sacrifice_outlet`.

## 2. Pairing tags

Each pair has **enablers**, which set something up, and **payoffs**, which reward it. A pair with several enabler tags needs only one of them.

| Theme | Enablers | Payoffs |
|---|---|---|
| Tokens + sacrifice | Makes tokens | Sacrifice outlet |
| Aristocrats | Makes tokens, Sacrifice outlet | Cares about creatures dying |
| Lifegain | Lifegain | Cares about lifegain |
| Graveyard | Self-mill | Graveyard recursion |
| Blink | ETB trigger | Blink |
| +1/+1 counters | +1/+1 counters | Proliferate |
| Artifacts | Artifact, Makes artifact tokens | Artifacts matter |
| Spells | Instant or sorcery | Spells matter |
| Tribal, one per creature type | Creatures of that type | Payoffs for that type |

This list is the whole of what Grimoire recognizes as synergy.

## 3. Synergies for one card

The **Synergy** section of a card's details takes each pair the card belongs to and lists cards from the *other* side. Viscera Seer is a sacrifice outlet, for example, so it gets token makers (Tokens + sacrifice) and cards that care about creatures dying (Aristocrats). As a Vampire and a Wizard, it also gets payoffs for those types.

Each group shows six cards. **Show all** runs a `tag:` search for the rest.

With a deck open in the editor, results are limited to cards that:

- are legal in the deck's format
- fit the commander's color identity, in formats with a commander, once one is chosen
- aren't already in the deck, in any zone

The counts can differ slightly, because **Show all** is an ordinary search and includes cards you already have. Formats without a commander have no color filter, so suggestions can be in any color.

## 4. Themes and suggestions for a deck

The deck's **Synergy** tab uses the commander, companion and main deck. The sideboard and maybeboard don't count.

**Themes.** A pair is a theme when the deck has at least one enabler and one payoff for it. Its size is the number of different cards on either side: four copies count once, and a card on both sides counts once. The five largest are shown. Ties go to the theme whose smaller side is larger.

**Suggestions.** The top three themes get suggestions for whichever side has *fewer* cards, since that is what holds the theme back. If the sides are equal, payoffs are suggested.

## 5. Ranking

Candidates are sorted by:

1. **Fit:** how many of the card's tags pair with a tag somewhere in your deck. It counts connections, not strength: a tag that ten of your cards pair with counts the same as one that a single card pairs with.
2. **Popularity:** Scryfall's EDHREC rank, which comes with the card data. Unranked cards go last.
3. **Name,** if still tied.

With no deck open there is nothing to fit, so popularity decides.

The line under each card says which tag matched and how many of your cards are on the other side: "Sacrifices at will. Your deck has 2 cards tagged Makes tokens."

## Worked example

This is real output for a deck of four cards, with suggestions limited to black-green cards legal in Commander (card data of December 2026):

| Card | Its tags that matter here |
|---|---|
| Viscera Seer | Sacrifice outlet, Vampire |
| Bitterblossom | Makes tokens |
| Avenger of Zendikar | Makes tokens |
| Blood Artist | Cares about creatures dying, Vampire |

Two themes appear:

- **Aristocrats, 4 cards:** three enablers (Viscera Seer, Bitterblossom, Avenger of Zendikar) and one payoff (Blood Artist).
- **Tokens + sacrifice, 3 cards:** two enablers and one payoff.

Aristocrats has fewer payoffs, so Grimoire suggests cards that care about creatures dying. The first is **Bastion of Remembrance** (EDHREC rank 323), ahead of the more popular **Zulaport Cutthroat** (rank 233). Bastion connects twice, because it cares about creatures dying *and* makes tokens, which Viscera Seer can sacrifice. Cutthroat connects once. Its lifegain doesn't count, because nothing in the deck cares about lifegain.

## How accurate it is

The tags are tested against cards labeled by hand. *Precision* is how often a tag that was given is right; *recall* is how many of the tags that should be there were found.

| Test set | Cards | Precision | Recall |
|---|---|---|---|
| Corpus the rules were written against | 339 | over 99% | 99% |
| Holdout: popular Commander cards the rules were never tuned on | 110 | 95% | 90% |

The holdout is the fairer number. Keep in mind:

- It measures **tags**, not whether a suggestion is good for your deck. The quality of suggestions isn't measured yet.
- The labels were written by Claude, the AI that also wrote the rules, and haven't been independently reviewed. For both sets, the labels were fixed before they could be influenced by results: the corpus before the rules were written, the holdout before it was scored. One holdout label was corrected afterward (Elspeth, Storm Slayer), because it had been set from cut-off card text.
- The holdout is small. Several tags appear on it only a few times, or not at all.

The tests fail if precision on the corpus drops below 85%, overall or for any tag given at least three times. To print the full report, with every mistake by name:

```bash
cargo run -p grimoire-synergy --example tag_report
```

## What it misses

- **Synergies outside the nine pairs.** Landfall, Auras, Equipment, discard, extra turns, Energy and so on have no tags. Combos aren't detected either.
- **Unusual wording.** Rules look for known phrasings, so a card that says it differently is missed. Blasphemous Edict isn't tagged as a board wipe, for example.
- **Details within a tag.** *Sacrifice outlet* doesn't say what can be sacrificed, so a card that only sacrifices artifacts can be suggested for creature tokens.
- **Changelings.** They count only as Shapeshifters, not as every creature type.
- **Token types.** A card that makes Elf tokens isn't an Elf enabler unless it is an Elf itself.
- **Your commander.** It counts like any other card, and suggestions aren't weighted toward it (planned as SYN-06).
- **Power, cost and curve.** Ranking ignores mana value, price and how strong a card is.
- **Small themes.** One enabler and one payoff are enough, so a deck with few themes can show weak ones.

## Changing the rules

1. Edit `crates/grimoire-synergy/data/tags.toml`. The notes at the top explain the format.
2. If a card was tagged wrongly, add it to `crates/grimoire-synergy/tests/corpus.toml` with the right labels. Leave `holdout.toml` alone: it's only a fair test while the rules aren't tuned to it.
3. Run the report above, then `cargo test -p grimoire-synergy`.

A build with changed rules rebuilds the card data the next time it starts.

A new pair is one `[[pair]]` entry if its tags exist. The code is in [`crates/grimoire-synergy`](../crates/grimoire-synergy): `tagger.rs` makes the tags, and `themes.rs` does the pairing, themes and ranking.
