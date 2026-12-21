<script lang="ts">
  import type { FacetGroup, FacetKind, FacetValue } from "./bindings";
  import { setIconUrl, symbolUrl } from "./images";
  import { formatCount } from "./format";

  // Facets beside the results (SRCH-04). Every value shows its live count and
  // the exact syntax it adds, so clicking teaches the query language (SRCH-05).
  let { groups, ontoggle }: { groups: FacetGroup[]; ontoggle: (term: string) => void } = $props();

  const TITLES: Record<FacetKind, string> = {
    color: "Color",
    identity: "Color identity",
    type: "Card type",
    subtype: "Subtype",
    mana_value: "Mana value",
    rarity: "Rarity",
    set: "Set",
    format: "Format",
    keyword: "Keyword",
    tag: "Synergy tag",
    price: "Price (USD)",
  };
  // Long lists start short and can be filtered.
  const SEARCHABLE: FacetKind[] = ["subtype", "set", "keyword", "type"];
  const SHOW = 8;

  let expanded = $state<Partial<Record<FacetKind, boolean>>>({});
  let filters = $state<Partial<Record<FacetKind, string>>>({});
  let collapsed = $state<Partial<Record<FacetKind, boolean>>>({ format: true });

  function visible(g: FacetGroup): FacetValue[] {
    const filter = (filters[g.kind] ?? "").trim().toLowerCase();
    let values = g.values;
    if (g.kind === "format") values = values.filter((v) => v.count > 0 || v.selected);
    if (filter) {
      values = values.filter(
        (v) => v.label.toLowerCase().includes(filter) || v.value.includes(filter),
      );
    }
    if (!SEARCHABLE.includes(g.kind) || expanded[g.kind] || filter) return values;
    const top = values.slice(0, SHOW);
    // Keep selected values visible even when they fall outside the top.
    for (const v of values.slice(SHOW)) if (v.selected) top.push(v);
    return top;
  }

  function maxCount(g: FacetGroup) {
    return Math.max(1, ...g.values.map((v) => v.count));
  }

  function colorSymbol(v: string) {
    return `{${v}}`;
  }
</script>

<div class="panel">
  {#each groups as g (g.kind)}
    {#if g.values.length > 0}
      <section aria-labelledby="facet-{g.kind}">
        <h3 id="facet-{g.kind}">
          <button
            class="title"
            aria-expanded={!collapsed[g.kind]}
            onclick={() => (collapsed[g.kind] = !collapsed[g.kind])}
          >
            {TITLES[g.kind]}
          </button>
        </h3>
        {#if !collapsed[g.kind]}
          {#if SEARCHABLE.includes(g.kind) && g.values.length > SHOW}
            <input
              type="search"
              placeholder="Filter {TITLES[g.kind].toLowerCase()}"
              aria-label="Filter {TITLES[g.kind]}"
              bind:value={filters[g.kind]}
            />
          {/if}
          {#if g.kind === "mana_value"}
            <div class="histogram" role="group" aria-label="Mana value">
              {#each g.values as v (v.term)}
                <button
                  class="bar"
                  aria-pressed={v.selected}
                  title="{v.term} · {formatCount(v.count)} cards"
                  onclick={() => ontoggle(v.term)}
                >
                  <span class="fill" style:height="{(v.count / maxCount(g)) * 100}%"></span>
                  <span class="bar-label">{v.label}</span>
                </button>
              {/each}
            </div>
          {:else}
            <ul>
              {#each visible(g) as v (v.term)}
                <li>
                  <button
                    class="value"
                    aria-pressed={v.selected}
                    title={v.term}
                    disabled={v.count === 0 && !v.selected}
                    onclick={() => ontoggle(v.term)}
                  >
                    {#if (g.kind === "color" || g.kind === "identity") && v.value !== "M"}
                      <img class="icon" src={symbolUrl(colorSymbol(v.value))} alt="" />
                    {:else if g.kind === "set"}
                      <img class="icon set" src={setIconUrl(v.value)} alt="" />
                    {/if}
                    <span class="label">{v.label}</span>
                    <span class="count">{formatCount(v.count)}</span>
                  </button>
                </li>
              {/each}
            </ul>
            {#if SEARCHABLE.includes(g.kind) && g.values.length > SHOW && !filters[g.kind]}
              <button
                class="link-button more"
                onclick={() => (expanded[g.kind] = !expanded[g.kind])}
              >
                {expanded[g.kind] ? "Show fewer" : `Show all ${formatCount(g.values.length)}`}
              </button>
            {/if}
          {/if}
        {/if}
      </section>
    {/if}
  {/each}
</div>

<style>
  .panel {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.9rem;
    font-size: 0.875rem;
  }
  h3 {
    margin: 0 0 0.25rem;
    font-size: 0.8rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }
  .title {
    border: none;
    background: none;
    padding: 0;
    font: inherit;
    color: inherit;
    text-transform: inherit;
  }
  .title::after {
    content: " ▾";
  }
  .title[aria-expanded="false"]::after {
    content: " ▸";
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 1px;
  }
  .value {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 0.4rem;
    border: none;
    background: none;
    padding: 0.15rem 0.35rem;
    text-align: left;
    border-radius: 4px;
  }
  .value:hover:not(:disabled) {
    background: var(--surface);
  }
  .value[aria-pressed="true"],
  .value[aria-pressed="true"]:hover {
    background: var(--accent);
    color: var(--accent-text);
  }
  .value[aria-pressed="true"] .count {
    color: inherit;
  }
  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count {
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .icon {
    width: 1em;
    height: 1em;
    flex: none;
  }
  .icon.set {
    filter: var(--set-icon-filter, none);
  }
  input[type="search"] {
    width: 100%;
    font: inherit;
    padding: 0.2rem 0.4rem;
    margin-bottom: 0.3rem;
    border: 1px solid var(--control-border);
    border-radius: 4px;
    background: var(--surface);
    color: inherit;
  }
  .more {
    margin-top: 0.2rem;
    font-size: 0.8rem;
  }
  .histogram {
    display: grid;
    grid-template-columns: repeat(8, 1fr);
    gap: 2px;
    height: 4.5rem;
  }
  .bar {
    position: relative;
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    padding: 0 0 1.1rem;
    border: none;
    background: none;
    border-radius: 3px;
  }
  .fill {
    display: block;
    width: 100%;
    min-height: 2px;
    background: var(--border);
    border-radius: 2px 2px 0 0;
  }
  .bar:hover .fill {
    background: var(--muted);
  }
  .bar[aria-pressed="true"] .fill {
    background: var(--accent);
  }
  .bar-label {
    position: absolute;
    bottom: 0;
    left: 0;
    right: 0;
    text-align: center;
    font-size: 0.75rem;
    color: var(--muted);
  }
</style>
