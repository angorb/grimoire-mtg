// Guidance state (HELP-01, HELP-04): the guidance level and the keyword
// glossary, loaded once and shared by every view that marks Oracle text.

import { commands, type GlossaryEntryView, type GuidanceLevel } from "./bindings";
import { unwrap } from "./api";

export type GlossaryMatch = { start: number; end: number; entry: GlossaryEntryView };

function escape(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

class Guidance {
  level = $state<GuidanceLevel>("light");
  entries = $state<GlossaryEntryView[]>([]);
  #pattern: RegExp | null = null;
  #byForm: Record<string, GlossaryEntryView> = {};
  #loading: Promise<void> | null = null;

  load(): Promise<void> {
    this.#loading ??= (async () => {
      try {
        const [settings, entries] = await Promise.all([
          unwrap(commands.getSettings()),
          commands.glossary(),
        ]);
        this.level = settings.guidance_level;
        this.setEntries(entries);
      } catch {
        // Without the glossary, text is simply shown unmarked.
      }
    })();
    return this.#loading;
  }

  setEntries(entries: GlossaryEntryView[]) {
    this.entries = entries;
    const byForm: Record<string, GlossaryEntryView> = {};
    for (const e of entries) {
      for (const form of [e.term, ...e.also]) byForm[form.toLowerCase()] = e;
    }
    this.#byForm = byForm;
    // Longest forms first, so "First strike" wins over "Strike".
    const forms = Object.keys(byForm).sort((a, b) => b.length - a.length);
    this.#pattern = forms.length
      ? new RegExp(`(?<![\\w-])(${forms.map(escape).join("|")})(?![\\w-])`, "gi")
      : null;
  }

  /** Glossary terms in a text, the first time each appears. */
  matches(text: string): GlossaryMatch[] {
    // Reading `entries` makes callers re-run once the glossary has loaded.
    if (this.level === "off" || this.entries.length === 0 || !this.#pattern) return [];
    const out: GlossaryMatch[] = [];
    const seen: string[] = [];
    for (const m of text.matchAll(this.#pattern)) {
      const entry = this.#byForm[m[0].toLowerCase()];
      if (!entry || seen.includes(entry.term) || m.index === undefined) continue;
      seen.push(entry.term);
      out.push({ start: m.index, end: m.index + m[0].length, entry });
    }
    return out;
  }
}

export const guidance = new Guidance();
