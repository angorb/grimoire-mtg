// Grouping and sorting of deck entries for the deck view (DECK-09).
import type { EntryView_Serialize as EntryView, PrimaryType, Zone } from "./bindings";
import type { EntrySort, Grouping } from "./deck.svelte";

export type Group = { key: string; label: string; entries: EntryView[]; count: number };

const TYPE_ORDER: PrimaryType[] = [
  "creature",
  "planeswalker",
  "battle",
  "instant",
  "sorcery",
  "artifact",
  "enchantment",
  "land",
  "other",
];

const TYPE_LABELS: Record<PrimaryType, string> = {
  creature: "Creatures",
  planeswalker: "Planeswalkers",
  battle: "Battles",
  instant: "Instants",
  sorcery: "Sorceries",
  artifact: "Artifacts",
  enchantment: "Enchantments",
  land: "Lands",
  other: "Other",
};

const COLOR_NAMES: Record<string, string> = {
  W: "White",
  U: "Blue",
  B: "Black",
  R: "Red",
  G: "Green",
};

function groupOf(e: EntryView, by: Grouping): { key: string; label: string; order: number } {
  if (!e.known) return { key: "unknown", label: "Unknown cards", order: 1000 };
  switch (by) {
    case "type": {
      const i = TYPE_ORDER.indexOf(e.primary_type);
      return { key: e.primary_type, label: TYPE_LABELS[e.primary_type], order: i };
    }
    case "category": {
      const tag = e.tags[0];
      return tag
        ? { key: `t:${tag.toLowerCase()}`, label: tag, order: 0 }
        : { key: "none", label: "No category", order: 999 };
    }
    case "mana_value": {
      if (e.primary_type === "land") return { key: "land", label: "Lands", order: 100 };
      const mv = Math.floor(e.cmc ?? 0);
      return mv >= 7
        ? { key: "7", label: "7+ mana", order: 7 }
        : { key: String(mv), label: `${mv} mana`, order: mv };
    }
    case "color": {
      if (e.primary_type === "land") return { key: "land", label: "Lands", order: 100 };
      const c = e.colors;
      if (c.length === 0) return { key: "c", label: "Colorless", order: 6 };
      if (c.length > 1) return { key: "m", label: "Multicolor", order: 5 };
      return { key: c, label: COLOR_NAMES[c] ?? c, order: "WUBRG".indexOf(c) };
    }
  }
}

function compare(a: EntryView, b: EntryView, sort: EntrySort): number {
  if (sort === "mana_value" && a.cmc !== b.cmc) return (a.cmc ?? 0) - (b.cmc ?? 0);
  return a.name.localeCompare(b.name);
}

/** Groups one zone's entries; categories sort by name, others by fixed order. */
export function groupEntries(entries: EntryView[], by: Grouping, sort: EntrySort): Group[] {
  const groups = new Map<string, Group & { order: number }>();
  for (const e of entries) {
    const g = groupOf(e, by);
    let group = groups.get(g.key);
    if (!group) {
      group = { key: g.key, label: g.label, order: g.order, entries: [], count: 0 };
      groups.set(g.key, group);
    }
    group.entries.push(e);
    group.count += e.quantity;
  }
  const list = [...groups.values()];
  for (const g of list) g.entries.sort((a, b) => compare(a, b, sort));
  list.sort((a, b) => a.order - b.order || a.label.localeCompare(b.label));
  return list;
}

/** Entries of one zone. */
export function inZone(entries: EntryView[], zone: Zone): EntryView[] {
  return entries.filter((e) => e.zone === zone);
}
