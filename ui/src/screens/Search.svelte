<script lang="ts">
  import { onMount, tick } from "svelte";
  import {
    commands,
    type CopyKind,
    type ResultItem_Serialize as ResultItem,
    type SortKey,
    type SuggestionView,
    type SynergyGroupView,
    type TagView,
    type Zone,
  } from "../lib/bindings";
  import { unwrap } from "../lib/api";
  import { deck } from "../lib/deck.svelte";
  import { collection, newItem } from "../lib/collection.svelte";
  import CardInLibrary from "../lib/CardInLibrary.svelte";
  import OracleText from "../lib/OracleText.svelte";
  import SyntaxHelp from "../lib/SyntaxHelp.svelte";
  import SynergyGroups from "../lib/SynergyGroups.svelte";
  import CardImage from "../lib/CardImage.svelte";
  import ErrorBanner from "../lib/ErrorBanner.svelte";
  import FacetPanel from "../lib/FacetPanel.svelte";
  import ManaCost from "../lib/ManaCost.svelte";
  import { setIconUrl } from "../lib/images";
  import { formatCount } from "../lib/format";
  import { SAMPLE_QUERIES, SORT_LABELS, search } from "../lib/search.svelte";
  import { keyLabel, shell } from "../lib/shell.svelte";

  /** Set when search is part of the deck editor (DECK-04). */
  export type DeckMode = {
    onadd: (card: ResultItem, zone: Zone, count: number) => void;
    hasCommander: boolean;
    fit: boolean;
    onfit: (fit: boolean) => void;
    /** The open deck, for deck-aware synergy (SYN-03). */
    deckId: number;
  };

  let { deckMode = null }: { deckMode?: DeckMode | null } = $props();
  let showFilters = $state(false);
  const filtersVisible = $derived(!deckMode || showFilters);

  let input = $state<HTMLInputElement | null>(null);
  let mirror = $state<HTMLElement | null>(null);
  let sentinel = $state<HTMLElement | null>(null);
  let results = $state<HTMLElement | null>(null);
  let selected = $state<ResultItem | null>(null);
  let face = $state(0);

  onMount(() => {
    if (!search.started) void search.run();
    input?.focus();
  });

  // Mod+F, "/" and the palette ask for the search box (NFR-04).
  $effect(() => {
    if (!shell.focusSearch || !input) return;
    shell.focusSearch = false;
    input.focus();
    input.select();
  });

  function closeSyntax() {
    shell.syntaxOpen = false;
    input?.focus();
  }

  /** Esc closes the syntax help, else the card details, from anywhere outside
   *  a dialog (for the details, also outside a field). */
  function onWindowKeydown(e: KeyboardEvent) {
    if (e.key !== "Escape" || e.defaultPrevented) return;
    const t = e.target as HTMLElement | null;
    if (shell.syntaxOpen && !t?.closest("dialog")) {
      e.preventDefault();
      closeSyntax();
      return;
    }
    if (!selected) return;
    if (t?.closest("input, textarea, select, dialog")) return;
    closeDetails();
  }

  /** The result that opened the details, to return focus to (NFR-05). */
  let opener: HTMLElement | null = null;

  function closeDetails() {
    selected = null;
    if (opener?.isConnected) opener.focus();
    else input?.focus();
    opener = null;
  }

  // Infinite scroll: load the next page when the end of the list is near.
  $effect(() => {
    if (!sentinel) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) void search.more();
      },
      { rootMargin: "800px" },
    );
    observer.observe(sentinel);
    return () => observer.disconnect();
  });

  /** The query split around problem ranges, for inline underlining (SRCH-03). */
  const segments = $derived.by(() => {
    const q = search.query;
    const ranges: [number, number][] = search.problems
      .map((p): [number, number] => [
        Math.min(p.start, q.length),
        Math.min(Math.max(p.end, p.start + 1), q.length),
      ])
      .sort((a, b) => a[0] - b[0]);
    const out: { text: string; bad: boolean }[] = [];
    let at = 0;
    for (const [s, e] of ranges) {
      if (s > at) out.push({ text: q.slice(at, s), bad: false });
      if (e > Math.max(s, at)) out.push({ text: q.slice(Math.max(s, at), e), bad: true });
      at = Math.max(at, e);
    }
    if (at < q.length) out.push({ text: q.slice(at), bad: false });
    // A problem at the very end (e.g. "ends too early") gets a visible marker.
    if (search.problems.some((p) => p.start >= q.length)) out.push({ text: " ", bad: true });
    return out;
  });

  function onInput() {
    search.schedule();
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === "Enter") void search.run();
    if (e.key === "ArrowDown" && search.items.length) {
      e.preventDefault();
      focusResult(0);
    }
  }

  function open(card: ResultItem) {
    opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    selected = card;
    face = 0;
  }

  function focusResult(i: number) {
    const items = results?.querySelectorAll<HTMLElement>("[data-result]");
    if (!items || items.length === 0) return;
    items[Math.max(0, Math.min(i, items.length - 1))]?.focus();
  }

  /** Arrow keys move through results; grid rows are found by position. */
  async function onResultKeydown(e: KeyboardEvent, i: number) {
    const items = [...(results?.querySelectorAll<HTMLElement>("[data-result]") ?? [])];
    let columns = 1;
    if (search.view === "grid" && items.length > 1) {
      const top = items[0]?.offsetTop ?? 0;
      columns = items.findIndex((el) => el.offsetTop !== top);
      if (columns <= 0) columns = items.length;
    }
    const moves: Record<string, number> = {
      ArrowRight: search.view === "grid" ? 1 : 0,
      ArrowLeft: search.view === "grid" ? -1 : 0,
      ArrowDown: columns,
      ArrowUp: -columns,
      Home: -i,
      End: items.length - 1 - i,
    };
    if (e.key === "Escape") {
      e.preventDefault();
      if (selected) closeDetails();
      else input?.focus();
      return;
    }
    if (!e.metaKey && !e.ctrlKey && !e.altKey && e.key.toLowerCase() === "l") {
      // L adds a copy to the library; Shift+L a proxy (LIB-03).
      const card = search.items[i];
      if (card) {
        e.preventDefault();
        // Holding the key down must not keep adding copies.
        if (!e.repeat) void addToLibrary(card, e.shiftKey ? "proxy" : "real");
        return;
      }
    }
    if (deckMode && !e.metaKey && !e.ctrlKey && !e.altKey) {
      // Enter or A adds one copy; with Shift, to the sideboard; C makes it a
      // commander (DECK-04, NFR-04).
      const card = search.items[i];
      const k = e.key.toLowerCase();
      const zone: Zone | null =
        k === "enter" || k === "a"
          ? e.shiftKey
            ? "side"
            : "main"
          : k === "c" && deckMode.hasCommander
            ? "commander"
            : null;
      if (zone && card) {
        e.preventDefault();
        deckMode.onadd(card, zone, 1);
        return;
      }
    }
    const step = moves[e.key];
    if (step === undefined || step === 0) return;
    e.preventDefault();
    if (i + step < 0 && e.key === "ArrowUp") {
      input?.focus();
      return;
    }
    if (i + step >= items.length && search.hasMore) {
      await search.more();
      await tick();
    }
    focusResult(i + step);
  }

  /** Drag a result onto the deck (DECK-04). */
  function onDragStart(e: DragEvent, card: ResultItem) {
    if (!deckMode || !e.dataTransfer) return;
    e.dataTransfer.effectAllowed = "copy";
    e.dataTransfer.setData(
      "application/x-grimoire-card",
      JSON.stringify({
        oracle_id: card.oracle_id,
        name: card.name,
        printing_id: search.mode === "prints" ? card.printing_id : null,
      }),
    );
    e.dataTransfer.setData("text/plain", card.name);
  }

  // Synergy for the selected card (SYN-03): filtered to the open deck, and
  // refreshed when the deck changes.
  let synergy = $state<SynergyGroupView[]>([]);
  let cardTags = $state<TagView[]>([]);
  let synergyLoading = $state(false);
  const deckVersion = $derived(deckMode ? deck.view : null);
  let shownFor = "";
  $effect(() => {
    const card = selected;
    const deckId = deckMode?.deckId ?? null;
    void deckVersion;
    if (!card) return;
    if (card.oracle_id !== shownFor) {
      // A new card: don't show the last card's results meanwhile.
      shownFor = card.oracle_id;
      synergy = [];
      cardTags = [];
    }
    let current = true;
    synergyLoading = true;
    void (async () => {
      try {
        const [groups, tags] = await Promise.all([
          unwrap(commands.cardSynergy(card.oracle_id, deckId)),
          unwrap(commands.cardTags(card.oracle_id)),
        ]);
        if (!current) return;
        synergy = groups;
        cardTags = tags;
      } catch {
        if (current) synergy = [];
      } finally {
        if (current) synergyLoading = false;
      }
    })();
    return () => {
      current = false;
    };
  });

  function addSuggestion(card: SuggestionView, side: boolean) {
    void deck.add({ oracle_id: card.oracle_id, name: card.name }, side ? "side" : "main", 1);
  }

  /** One copy into the library; a specific printing in "every printing" mode. */
  function addToLibrary(card: ResultItem, kind: CopyKind) {
    return collection.add([
      newItem(card, kind, search.mode === "prints" ? card.printing_id : null),
    ]);
  }

  function addSelected(zone: Zone) {
    if (selected && deckMode) deckMode.onadd(selected, zone, 1);
  }

  function priceText(p: number | null) {
    return p == null ? "—" : `$${p.toFixed(2)}`;
  }

  const summary = $derived.by(() => {
    if (search.mode === "prints")
      return `${formatCount(search.total)} printings of ${formatCount(search.cardTotal)} cards`;
    return `${formatCount(search.total)} cards`;
  });

  const sortKeys = Object.keys(SORT_LABELS) as SortKey[];
</script>

<svelte:window onkeydown={onWindowKeydown} />

<div class="search">
  <div class="query">
    <label class="visually-hidden" for="query">Search cards</label>
    <div class="query-row">
      <div class={["box", { invalid: search.problems.length > 0 }]}>
        <div class="mirror" aria-hidden="true" bind:this={mirror}>
          {#each segments as seg, i (i)}<span class={{ bad: seg.bad }}>{seg.text}</span>{/each}
        </div>
        <input
          id="query"
          bind:this={input}
          bind:value={search.query}
          oninput={onInput}
          onscroll={() => {
            if (mirror && input) mirror.scrollLeft = input.scrollLeft;
          }}
          onkeydown={onKeydown}
          type="search"
          spellcheck="false"
          autocomplete="off"
          placeholder="Search cards: lightning bolt, t:elf c:g, is:commander id:simic…"
          aria-invalid={search.problems.length > 0}
          aria-describedby="query-problems"
        />
      </div>
      <button
        aria-expanded={shell.syntaxOpen}
        aria-controls="syntax-help"
        title="Search syntax help ({keyLabel('Mod+/')})"
        onclick={() => (shell.syntaxOpen = !shell.syntaxOpen)}
      >
        Syntax help
      </button>
    </div>
    <div id="query-problems" class="problems" aria-live="polite">
      {#each search.problems as p, i (i)}
        <p>{p.message}</p>
      {/each}
    </div>
    {#if shell.syntaxOpen}
      <SyntaxHelp onpick={(q) => search.setQuery(q)} onclose={closeSyntax} />
    {/if}
  </div>

  {#if search.error}
    <ErrorBanner error={search.error} />
  {/if}

  <div class={["body", { "no-filters": !filtersVisible }]}>
    {#if filtersVisible}
      <aside aria-label="Filters">
        <FacetPanel groups={search.facets} ontoggle={(t) => void search.toggle(t)} />
      </aside>
    {/if}

    <section class="results-area" aria-label="Results">
      <div class="toolbar">
        {#if deckMode}
          <button aria-pressed={showFilters} onclick={() => (showFilters = !showFilters)}>
            Filters
          </button>
        {/if}
        <span class="summary" aria-live="polite">
          {#if search.problems.length === 0}{summary}{/if}
          {#if search.elapsedMs != null}<span class="ms">
              · {search.elapsedMs.toFixed(0)} ms
            </span>{/if}
        </span>
        <label>
          Sort
          <select bind:value={search.sort} onchange={() => search.run()}>
            {#each sortKeys as key (key)}
              <option value={key}>{SORT_LABELS[key]}</option>
            {/each}
          </select>
        </label>
        <button
          aria-label={search.descending ? "Descending" : "Ascending"}
          title={search.descending ? "Descending" : "Ascending"}
          onclick={() => {
            search.descending = !search.descending;
            void search.run();
          }}
        >
          {search.descending ? "↓" : "↑"}
        </button>
        <label class="check">
          <input
            type="checkbox"
            checked={search.mode === "prints"}
            onchange={(e) => {
              search.mode = e.currentTarget.checked ? "prints" : "cards";
              void search.run();
            }}
          />
          Every printing
        </label>
        <label class="check" title="Same as adding is:owned to the search">
          <input
            type="checkbox"
            checked={search.ownedOnly}
            onchange={(e) => {
              search.ownedOnly = e.currentTarget.checked;
              void search.run();
            }}
          />
          Only cards I own
        </label>
        {#if deckMode}
          <label class="check" title="Only cards legal in this deck's format and color identity">
            <input
              type="checkbox"
              checked={deckMode.fit}
              onchange={(e) => deckMode.onfit(e.currentTarget.checked)}
            />
            Fits this deck
          </label>
        {/if}
        <div class="segmented" role="group" aria-label="View">
          <button aria-pressed={search.view === "grid"} onclick={() => (search.view = "grid")}>
            Grid
          </button>
          <button aria-pressed={search.view === "list"} onclick={() => (search.view = "list")}>
            List
          </button>
        </div>
      </div>

      {#if !search.query.trim()}
        <div class="samples">
          <p>
            Type card names or words, or try the search syntax{deckMode
              ? ". Press Enter on a result to add it, Shift+Enter for the sideboard, or drag it onto the deck"
              : ""}:
          </p>
          <ul>
            {#each SAMPLE_QUERIES as s (s.query)}
              <li>
                <button class="sample" onclick={() => search.setQuery(s.query)}>
                  <code>{s.query}</code>
                  <span>{s.what}</span>
                </button>
              </li>
            {/each}
          </ul>
        </div>
      {/if}

      {#if search.problems.length === 0 && !search.loading && search.started && search.total === 0}
        <div class="empty">
          <p>No cards match.</p>
          <p class="hint">
            Remove a filter, check the spelling, or try fewer words. Plain words search names, types
            and rules text.
          </p>
        </div>
      {/if}

      <div bind:this={results} class={search.view}>
        {#if search.view === "grid"}
          {#each search.items as card, i (card.printing_id + i)}
            <button
              class="tile"
              data-result
              draggable={deckMode ? "true" : undefined}
              ondragstart={(e) => onDragStart(e, card)}
              aria-label="{card.name}, {card.type_line}"
              onclick={() => open(card)}
              onkeydown={(e) => onResultKeydown(e, i)}
            >
              <CardImage {card} size="thumb" />
            </button>
          {/each}
        {:else}
          <div class="row head" aria-hidden="true">
            <span>Name</span><span>Cost</span><span>Type</span><span>Set</span><span class="num">
              Price
            </span>
          </div>
          {#each search.items as card, i (card.printing_id + i)}
            <button
              class="row"
              data-result
              draggable={deckMode ? "true" : undefined}
              ondragstart={(e) => onDragStart(e, card)}
              onclick={() => open(card)}
              onkeydown={(e) => onResultKeydown(e, i)}
            >
              <span class="name">{card.name}</span>
              <span><ManaCost cost={card.mana_cost} /></span>
              <span class="type">{card.type_line}</span>
              <span class="set">
                <img class="set-icon" src={setIconUrl(card.set_code)} alt="" />
                {card.set_code.toUpperCase()}
                <span class="cn">#{card.collector_number}</span>
              </span>
              <span class="num">{priceText(card.price_usd)}</span>
            </button>
          {/each}
        {/if}
      </div>
      <div bind:this={sentinel} class="sentinel">
        {#if search.loadingMore}Loading more…{/if}
      </div>
    </section>

    {#if selected}
      <aside class="detail" aria-label="Card details">
        <button class="close" aria-label="Close details" onclick={closeDetails}> × </button>
        <CardImage card={selected} size="large" {face} />
        {#if deckMode}
          <div class="add-buttons" role="group" aria-label="Add to deck">
            <button class="primary" onclick={() => addSelected("main")}>Add to deck</button>
            {#if deckMode.hasCommander}
              <button onclick={() => addSelected("commander")}>As commander</button>
            {/if}
            <button onclick={() => addSelected("side")}>Sideboard</button>
            <button onclick={() => addSelected("maybe")}>Maybe</button>
          </div>
        {/if}
        {#key selected.printing_id}
          <CardInLibrary
            oracleId={selected.oracle_id}
            onadd={(kind) => addToLibrary(selected!, kind)}
          />
        {/key}
        {#if selected.image_faces > 1}
          <button onclick={() => (face = (face + 1) % selected!.image_faces)}>Flip</button>
        {/if}
        <h2>{selected.name} <ManaCost cost={selected.mana_cost} /></h2>
        <p class="muted">{selected.type_line}</p>
        {#if selected.oracle_text}
          <p class="oracle"><OracleText text={selected.oracle_text} /></p>
        {/if}
        {#if selected.power != null && selected.toughness != null}
          <p><strong>{selected.power}/{selected.toughness}</strong></p>
        {:else if selected.loyalty != null}
          <p><strong>Loyalty {selected.loyalty}</strong></p>
        {/if}
        <p class="muted">
          <img class="set-icon" src={setIconUrl(selected.set_code)} alt="" />
          {selected.set_name} · #{selected.collector_number} · {selected.rarity} · {priceText(
            selected.price_usd,
          )}
        </p>
        {#if search.mode === "cards" && selected.matching_printings > 1}
          <p class="muted">{selected.matching_printings} matching printings</p>
        {/if}
        {#if cardTags.length}
          <ul class="tags" aria-label="Synergy tags">
            {#each cardTags as t (t.tag)}
              <li>
                <button
                  class="tag"
                  title="Search for cards tagged {t.label}"
                  onclick={() => search.setQuery(`tag:${t.tag}`)}
                >
                  {t.label}
                </button>
              </li>
            {/each}
          </ul>
        {/if}
        <section class="synergy" aria-label="Synergy" aria-busy={synergyLoading}>
          <h3>Synergy</h3>
          {#if synergy.length}
            <SynergyGroups
              groups={synergy}
              onadd={deckMode ? addSuggestion : null}
              onshowall={(q) => search.setQuery(q)}
            />
          {:else if !synergyLoading}
            <p class="muted">No pairings found for this card.</p>
          {/if}
        </section>
      </aside>
    {/if}
  </div>
</div>

<style>
  .search {
    display: grid;
    gap: 0.75rem;
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
  .query-row {
    display: flex;
    gap: 0.5rem;
  }
  .query-row button {
    flex: none;
  }
  .box {
    flex: 1;
    min-width: 0;
    position: relative;
    font-size: 1.05rem;
  }
  .box input,
  .mirror {
    font: inherit;
    font-family: ui-monospace, "SF Mono", Menlo, Consolas, monospace;
    padding: 0.55rem 0.75rem;
    border: 1px solid transparent;
    white-space: pre;
    letter-spacing: normal;
  }
  .box input {
    position: relative;
    width: 100%;
    border-color: var(--control-border);
    border-radius: 8px;
    background: transparent;
    color: var(--text);
  }
  .box.invalid input {
    border-color: var(--danger);
  }
  .mirror {
    position: absolute;
    inset: 0;
    color: transparent;
    overflow: hidden;
    background: var(--surface);
    border-radius: 8px;
  }
  .mirror .bad {
    text-decoration: wavy underline var(--danger);
    text-underline-offset: 4px;
    background: color-mix(in srgb, var(--danger) 14%, transparent);
  }
  .problems p {
    margin: 0.25rem 0 0;
    color: var(--danger);
    font-size: 0.9rem;
  }
  .body {
    display: grid;
    grid-template-columns: 14rem 1fr auto;
    gap: 1.25rem;
    align-items: start;
  }
  .body.no-filters {
    grid-template-columns: 1fr auto;
  }
  .add-buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
  }
  aside[aria-label="Filters"] {
    position: sticky;
    top: 1rem;
    max-height: calc(100vh - 2rem);
    overflow-y: auto;
    overflow-x: hidden;
    padding-right: 0.25rem;
  }
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
    margin-bottom: 0.75rem;
  }
  .summary {
    flex: 1;
    font-weight: 600;
  }
  .ms {
    color: var(--muted);
    font-weight: normal;
    font-size: 0.85rem;
  }
  .check {
    display: inline-flex;
    gap: 0.35rem;
    align-items: center;
  }
  .segmented {
    display: inline-flex;
  }
  .segmented button {
    border-radius: 0;
  }
  .segmented button:first-child {
    border-radius: 6px 0 0 6px;
  }
  .segmented button:last-child {
    border-radius: 0 6px 6px 0;
    border-left: none;
  }
  .segmented button[aria-pressed="true"] {
    background: var(--accent);
    color: var(--accent-text);
    border-color: var(--accent);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(10.5rem, 1fr));
    gap: 0.75rem;
  }
  .tile {
    padding: 0;
    border: none;
    background: none;
    border-radius: 5%;
    transition: transform 0.08s ease;
  }
  .tile:hover {
    transform: translateY(-2px);
  }
  .list {
    display: grid;
  }
  .row {
    display: grid;
    grid-template-columns: minmax(10rem, 2fr) 6rem minmax(8rem, 2fr) 7rem 4.5rem;
    gap: 0.75rem;
    align-items: center;
    text-align: left;
    border: none;
    border-bottom: 1px solid var(--border);
    border-radius: 0;
    background: none;
    padding: 0.35rem 0.5rem;
  }
  .row:hover {
    background: var(--surface);
  }
  .row.head {
    font-size: 0.8rem;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .row .name {
    font-weight: 600;
  }
  .row .type {
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .set {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
  }
  .cn {
    color: var(--muted);
    font-size: 0.8rem;
  }
  .set-icon {
    width: 1.1em;
    height: 1.1em;
    vertical-align: -0.15em;
    filter: var(--set-icon-filter, none);
  }
  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .sentinel {
    min-height: 2rem;
    padding: 1rem;
    text-align: center;
    color: var(--muted);
  }
  .samples ul {
    list-style: none;
    padding: 0;
    margin: 0 0 1rem;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(18rem, 1fr));
    gap: 0.5rem;
  }
  .samples p {
    margin: 0 0 0.5rem;
    color: var(--muted);
  }
  .sample {
    width: 100%;
    display: grid;
    gap: 0.15rem;
    text-align: left;
  }
  .sample span {
    color: var(--muted);
    font-size: 0.85rem;
  }
  .empty .hint {
    color: var(--muted);
  }
  .detail {
    position: sticky;
    top: 1rem;
    width: 20rem;
    max-height: calc(100vh - 2rem);
    overflow: auto;
    display: grid;
    gap: 0.5rem;
    align-content: start;
    /* Rows keep their natural height when the pane scrolls; otherwise the
       card image (sized by aspect-ratio) collapses under the content below. */
    grid-auto-rows: max-content;
  }
  .detail h2 {
    margin: 0.25rem 0 0;
    font-size: 1.15rem;
    display: flex;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .detail p {
    margin: 0;
  }
  .detail .oracle {
    white-space: pre-line;
  }
  .muted {
    color: var(--muted);
  }
  .close {
    justify-self: end;
    border: none;
    background: none;
    font-size: 1.4rem;
    line-height: 1;
    padding: 0 0.25rem;
  }
  .tags {
    list-style: none;
    margin: 0.25rem 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
  }
  .tag {
    font-size: 0.78rem;
    padding: 0.05rem 0.5rem;
    border-radius: 999px;
  }
  .synergy h3 {
    font-size: 0.95rem;
    margin: 0.75rem 0 0.4rem;
  }
</style>
