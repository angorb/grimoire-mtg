# Search syntax

The app shows a short version of this page under **Syntax help** beside the search box (`Mod+/`), from `ui/src/lib/searchHelp.json`. A test in `grimoire-search` checks it against the parser.

Grimoire's search box accepts plain words and a subset of Scryfall's syntax (SRCH-01, SRCH-02). Clicking a filter in the side panel adds the same syntax to the query, so the panel shows how it works.

Plain words match card names first, then type lines and rules text. The last word also matches as a prefix (`sol ri` finds Sol Ring). Put a phrase in quotes: `"draw a card"`.

| Key | Aliases | Example | Meaning |
|---|---|---|---|
| `t:` | `type:` | `t:legendary t:creature` | Type line contains the word |
| `o:` | `oracle:`, `text:` | `o:"draw a card"`, `o:"~ deals"` | Rules text contains the text; `~` stands for the card's name |
| `c:` | `color:`, `colors:` | `c:ug`, `c=r`, `c<=wb`, `c:m`, `c:c` | Colors. `:` means "includes"; `m` is multicolor, `c` colorless |
| `id:` | `identity:`, `ci:` | `id:simic`, `id<=bg`, `id>=wu` | Color identity. `:` means "fits in", the Commander deck question |
| `m:` | `mana:` | `m:{G}{G}`, `m:2WW`, `m={W/U}` | Mana cost contains (`:`), equals (`=`) or fits in (`<=`) these symbols |
| `mv:` | `cmc:`, `manavalue:` | `mv<=2`, `mv>=7` | Mana value |
| `pow:` `tou:` `loy:` | `power:` `toughness:` `loyalty:` | `pow>=5`, `pow>tou` | Power, toughness, loyalty; compare with a number or another stat |
| `r:` | `rarity:` | `r:mythic`, `r>=rare` | Rarity of a printing |
| `s:` | `e:`, `set:`, `edition:` | `s:mh3` | Set code of a printing |
| `f:` | `format:`, `legal:` | `f:commander`, `f:edh`, `f:brawl` | Legal (or restricted) in the format |
| `banned:` | | `banned:commander` | Banned in the format |
| `kw:` | `keyword:` | `kw:flying`, `kw:"first strike"` | Has the keyword |
| `tag:` | | `tag:ramp`, `tag:"card draw"` | What the card does, from the synergy tagger |
| `a:` | `artist:` | `a:guay` | Artist name contains |
| `is:` | | `is:commander`, `is:partner`, `is:gamechanger` | See below |
| `usd` | | `usd<1`, `usd>=20` | Price in US dollars (nonfoil, else foil) |
| `own` | `owned` | `own>=4`, `own=0` | Copies in your library, real and proxy |

Comparisons: `:` `=` `!=` `<` `<=` `>` `>=`. Text keys take `:`, `=` or `!=` (not).

`is:` values: `commander`, `partner`, `background`, `companion`, `gamechanger` (`gc`), `reserved`, `dfc`, `mdfc`, `transform`, `split`, `flip`, `meld`, `adventure`, `leveler`, `token`, `permanent`, `spell`, `promo`, `digital`, `reprint`, `fullart`, `foil`, `nonfoil`, `owned`, `proxy`, `missing` (cards the open deck still needs).

Combining: terms next to each other must all match. `or` matches either side, `-` excludes, and parentheses group: `(t:elf or t:goblin) -c:g`. AND binds tighter than OR.

Terms about printings (`s:`, `r:`, `a:`, `usd`, `is:promo`…) must all hold for the same printing: `s:mh3 r:mythic` finds cards with a mythic printing in MH3.

Tokens, emblems, art cards and other non-game objects are hidden unless the query names them (`is:token`, `t:emblem`…).

A mistake (unknown key, bad value, unclosed quote or parenthesis, unknown set) is underlined in the search box with a message, rather than returning no results.
