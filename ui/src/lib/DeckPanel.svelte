<script lang="ts">
  import { tick } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import type {
    DeckFormat,
    DeckView_Serialize as DeckView,
    EntryView_Serialize as EntryView,
    TargetZone,
    Zone,
  } from "./bindings";
  import CardImage from "./CardImage.svelte";
  import DeckHints from "./DeckHints.svelte";
  import DeckStatsPanel from "./DeckStatsPanel.svelte";
  import DeckSynergyPanel from "./DeckSynergyPanel.svelte";
  import EntryEditor from "./EntryEditor.svelte";
  import ErrorBanner from "./ErrorBanner.svelte";
  import ManaCost from "./ManaCost.svelte";
  import {
    deck,
    entryCard,
    GROUP_LABELS,
    library,
    STACK_SIZE_LABELS,
    ZONE_LABELS,
    type EntrySort,
    type Grouping,
    type StackSize,
  } from "./deck.svelte";
  import { groupEntries, inZone } from "./deckGroups";
  import { exporter } from "./exporter.svelte";
  import { importer } from "./importer.svelte";
  import { shell, type DeckTab } from "./shell.svelte";
  import OwnershipMark from "./OwnershipMark.svelte";
  import MissingCards from "./MissingCards.svelte";

  // The deck side of the editor (DECK-03..09).
  let { view, onfindcommander }: { view: DeckView; onfindcommander: () => void } = $props();

  type Tab = DeckTab;
  const TABS: [Tab, string][] = [
    ["cards", "Cards"],
    ["stats", "Stats"],
    ["synergy", "Synergy"],
    ["missing", "Missing"],
    ["notes", "Description"],
  ];
  let tab = $state<Tab>("cards");

  // Alt+1..5 and the palette switch tabs (NFR-04).
  $effect(() => {
    if (!shell.deckTab) return;
    tab = shell.deckTab;
    shell.deckTab = null;
    document.getElementById(`deck-tab-${tab}`)?.focus();
  });

  /** Arrow keys move between tabs (WAI-ARIA tabs pattern). */
  function onTabKeydown(e: KeyboardEvent) {
    const i = TABS.findIndex(([id]) => id === tab);
    const step = { ArrowRight: 1, ArrowLeft: -1, Home: -i, End: TABS.length - 1 - i }[e.key];
    if (step === undefined) return;
    e.preventDefault();
    const next = TABS[(i + step + TABS.length) % TABS.length];
    if (!next) return;
    tab = next[0];
    document.getElementById(`deck-tab-${tab}`)?.focus();
  }
  /** The open card in the stacks layout. */
  let expanded = $state<string | null>(null);
  /** Open rows in the list layout. Opening one leaves the others open: closing
   *  one above would pull the clicked row out from under the pointer. */
  const openRows = new SvelteSet<string>();

  function toggleRow(e: EntryView) {
    const key = entryKey(e);
    if (!openRows.delete(key)) openRows.add(key);
  }
  let showProblems = $state(false);
  let quickLine = $state("");
  let quickZone = $state<TargetZone>("main");
  let quickInput = $state<HTMLInputElement | null>(null);
  let description = $state("");
  let editingDescription = $state(false);
  let preview = $state<EntryView | null>(null);
  let panelEl = $state<HTMLElement | null>(null);
  /** Distance from the window's right edge to the deck pane's left edge (px). */
  let previewRight = $state(0);
  // Large stacks are readable as they are, so they need no preview.
  const previewShown = $derived(
    tab === "cards" && (deck.prefs.layout === "list" || deck.prefs.stackSize !== "large"),
  );

  /** Stacks layout: the preview goes beside the deck, not over its cards. */
  function previewBeside(e: EntryView) {
    const pane = panelEl?.parentElement ?? panelEl;
    if (pane) {
      previewRight = document.documentElement.clientWidth - pane.getBoundingClientRect().left;
    }
    preview = e;
  }
  let dropZone = $state<Zone | null>(null);

  const hasCommander = $derived(
    library.formats.find((f) => f.format === view.format)?.has_commander ?? false,
  );
  const zones = $derived<Zone[]>(
    hasCommander
      ? ["commander", "companion", "main", "side", "maybe"]
      : ["main", "side", "companion", "maybe"],
  );
  const shownZones = $derived(
    zones.filter(
      (z) =>
        z === "main" || (z === "commander" && hasCommander) || inZone(view.entries, z).length > 0,
    ),
  );
  const flaggedCount = $derived(view.problems.length);

  $effect(() => {
    // Keep the editor's text in step when undo/redo changes the description.
    if (!editingDescription) description = view.description;
  });

  function entryKey(e: EntryView) {
    return `${e.zone}:${e.oracle_id}`;
  }

  // Stacks layout: the entry editor opens right after the row of the clicked
  // card, with a pointer to it, instead of after the whole group.
  /** Key of the last card in the open card's row. */
  let rowEnd = $state<string | null>(null);
  /** Horizontal center of the open card, for the pointer (px). */
  let pointerLeft = $state(0);

  function measureRow(card: HTMLElement) {
    const stack = card.parentElement;
    if (!stack) return;
    let last = card;
    for (const c of stack.querySelectorAll<HTMLElement>(":scope > .stacked")) {
      if (c.offsetTop === card.offsetTop) last = c;
    }
    rowEnd = last.dataset.key ?? null;
    pointerLeft = card.offsetLeft - stack.offsetLeft + card.offsetWidth / 2;
  }

  async function toggleStacked(e: EntryView, card: HTMLElement) {
    const key = entryKey(e);
    if (expanded === key) {
      expanded = null;
      rowEnd = null;
      return;
    }
    expanded = key;
    // Measure without an open editor, which would push cards to new rows.
    rowEnd = null;
    await tick();
    measureRow(card);
    await tick();
    document.getElementById("stack-editor")?.scrollIntoView({ block: "nearest" });
  }

  let stacksEl = $state<HTMLElement | null>(null); // the tab panel

  /** Puts the open editor after its card's row again when the rows changed. */
  async function remeasureRow() {
    if (!expanded) return;
    const key = expanded;
    rowEnd = null;
    await tick();
    const card = stacksEl?.querySelector<HTMLElement>(`.stacked[data-key="${CSS.escape(key)}"]`);
    if (card) measureRow(card);
  }

  function setStackSize(stackSize: StackSize) {
    void deck.savePrefs({ stackSize });
    void remeasureRow();
  }

  // Rows change when the panel is resized: measure again.
  $effect(() => {
    const el = stacksEl;
    if (!el || deck.prefs.layout !== "stacks") return;
    let width = el.clientWidth;
    const observer = new ResizeObserver(() => {
      if (el.clientWidth === width || !expanded) return;
      width = el.clientWidth;
      void remeasureRow();
    });
    observer.observe(el);
    return () => observer.disconnect();
  });

  function zoneCount(z: Zone) {
    return inZone(view.entries, z).reduce((n, e) => n + e.quantity, 0);
  }

  function setQuantity(e: EntryView, quantity: number) {
    void deck.edit({ kind: "set_quantity", zone: e.zone, oracle_id: e.oracle_id, quantity });
  }

  function rename(name: string) {
    if (name.trim() && name.trim() !== view.name) void deck.edit({ kind: "rename", name });
  }

  async function quickAdd(e: SubmitEvent) {
    e.preventDefault();
    const lines = quickLine.split(/\r?\n/).filter((l) => l.trim());
    let failed: string[] = [];
    for (const line of lines) {
      if (!(await deck.quickAdd(line, quickZone))) failed.push(line);
    }
    // Keep lines that didn't work so they can be fixed.
    quickLine = failed.join("\n");
    quickInput?.focus();
  }

  function onPaste(e: ClipboardEvent) {
    // A pasted list (several lines) goes through import review (IO-08, HELP-05).
    const text = e.clipboardData?.getData("text") ?? "";
    if (text.trim().includes("\n")) {
      e.preventDefault();
      void importer.start(text, { id: view.id, name: view.name });
    }
  }

  function accepts(e: DragEvent) {
    return e.dataTransfer?.types.includes("application/x-grimoire-card") ?? false;
  }

  function onDragOver(e: DragEvent, zone: Zone) {
    if (!accepts(e)) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
    dropZone = zone;
  }

  function onDrop(e: DragEvent, zone: Zone) {
    dropZone = null;
    const raw = e.dataTransfer?.getData("application/x-grimoire-card");
    if (!raw) return;
    e.preventDefault();
    e.stopPropagation();
    const card = JSON.parse(raw) as { oracle_id: string; name: string; printing_id: string | null };
    void deck.add(card, zone, 1);
  }

  function saveDescription() {
    editingDescription = false;
    if (description !== view.description) void deck.edit({ kind: "set_description", description });
  }

  function priceText(e: EntryView) {
    const p = e.printing?.price_usd;
    return p == null ? "" : `$${(p * e.quantity).toFixed(2)}`;
  }

  /** Links in rendered Markdown are shown, not followed (the webview must not navigate). */
  function blockLinks(e: MouseEvent) {
    if ((e.target as HTMLElement).closest("a")) e.preventDefault();
  }
</script>

<section
  bind:this={panelEl}
  class="deck"
  aria-label="Deck"
  ondragover={(e) => onDragOver(e, "main")}
  ondragleave={() => (dropZone = null)}
  ondrop={(e) => onDrop(e, "main")}
>
  <header>
    <input
      class="name"
      value={view.name}
      aria-label="Deck name"
      onchange={(e) => rename(e.currentTarget.value)}
      onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()}
    />
    <div class="tools">
      <select
        aria-label="Format"
        value={view.format}
        onchange={(e) =>
          deck.edit({ kind: "set_format", format: e.currentTarget.value as DeckFormat })}
      >
        {#each library.formats as f (f.format)}
          <option value={f.format}>{f.label}</option>
        {/each}
      </select>
      <button
        class={["legality", { bad: flaggedCount > 0 }]}
        aria-expanded={showProblems}
        onclick={() => (showProblems = !showProblems)}
      >
        {flaggedCount === 0
          ? "✓ Legal"
          : `⚠ ${flaggedCount} ${flaggedCount === 1 ? "problem" : "problems"}`}
      </button>
      <button onclick={() => importer.start("", { id: view.id, name: view.name })}>Import…</button>
      <button onclick={() => exporter.show(view.id, view.name)}>Export…</button>
      <button
        aria-label="Undo"
        title="Undo (Ctrl/Cmd+Z)"
        disabled={!view.can_undo}
        onclick={() => deck.undo()}
      >
        ↶
      </button>
      <button
        aria-label="Redo"
        title="Redo (Shift+Ctrl/Cmd+Z)"
        disabled={!view.can_redo}
        onclick={() => deck.redo()}
      >
        ↷
      </button>
    </div>
  </header>

  {#if showProblems}
    <div class="problems" role="region" aria-label="Deck problems">
      {#if view.problems.length === 0}
        <p>This deck is legal in {library.formatLabel(view.format)}.</p>
      {:else}
        <ul>
          {#each view.problems as p, i (i)}
            <li>{p.message}</li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}

  {#if deck.error}
    <ErrorBanner error={deck.error} />
  {/if}

  <div class="tabs" role="tablist" aria-label="Deck views" tabindex="-1" onkeydown={onTabKeydown}>
    {#each TABS as [id, label] (id)}
      <button
        id="deck-tab-{id}"
        role="tab"
        aria-selected={tab === id}
        aria-controls="deck-tabpanel"
        tabindex={tab === id ? 0 : -1}
        onclick={() => (tab = id)}
      >
        {label}
      </button>
    {/each}
  </div>

  <div
    id="deck-tabpanel"
    role="tabpanel"
    aria-labelledby="deck-tab-{tab}"
    class="tabpanel"
    bind:this={stacksEl}
  >
    {#if tab === "cards"}
      <form class="quick" onsubmit={quickAdd}>
        <input
          bind:this={quickInput}
          bind:value={quickLine}
          onpaste={onPaste}
          aria-label="Quick add"
          placeholder="Add a card: 3 Lightning Bolt (or paste a list)"
          spellcheck="false"
          autocomplete="off"
        />
        <select bind:value={quickZone} aria-label="Add to">
          {#each zones as z (z)}
            <option value={z}>{ZONE_LABELS[z]}</option>
          {/each}
        </select>
        <button type="submit">Add</button>
      </form>
      {#if deck.addError}
        <p class="add-error" role="alert">{deck.addError}</p>
      {/if}

      <div class="view-tools">
        <label>
          Group by
          <select
            value={deck.prefs.group}
            onchange={(e) => deck.savePrefs({ group: e.currentTarget.value as Grouping })}
          >
            {#each Object.entries(GROUP_LABELS) as [k, label] (k)}
              <option value={k}>{label}</option>
            {/each}
          </select>
        </label>
        <label>
          Sort
          <select
            value={deck.prefs.sort}
            onchange={(e) => deck.savePrefs({ sort: e.currentTarget.value as EntrySort })}
          >
            <option value="mana_value">Mana value</option>
            <option value="name">Name</option>
          </select>
        </label>
        <div class="segmented" role="group" aria-label="Layout">
          <button
            aria-pressed={deck.prefs.layout === "list"}
            onclick={() => deck.savePrefs({ layout: "list" })}
          >
            List
          </button>
          <button
            aria-pressed={deck.prefs.layout === "stacks"}
            onclick={() => deck.savePrefs({ layout: "stacks" })}
          >
            Stacks
          </button>
        </div>
        {#if deck.prefs.layout === "stacks"}
          <div class="segmented" role="group" aria-label="Card size">
            {#each Object.entries(STACK_SIZE_LABELS) as [size, label] (size)}
              <button
                aria-pressed={deck.prefs.stackSize === size}
                onclick={() => setStackSize(size as StackSize)}
              >
                {label}
              </button>
            {/each}
          </div>
        {/if}
      </div>

      {#if view.entries.length === 0}
        <div class="empty">
          <p><strong>Pick a format and a commander or theme, or paste a list.</strong></p>
          <p class="muted">
            Search on the left and press Enter to add a card, drag cards here, or type lines like
            <code>3 Lightning Bolt</code> above. Paste a whole list into that box to add every line.
          </p>
          {#if hasCommander}
            <button onclick={onfindcommander}>Find a commander</button>
          {/if}
        </div>
      {/if}

      {#each shownZones as z (z)}
        <div
          class={["zone", { drop: dropZone === z }]}
          role="group"
          aria-label={ZONE_LABELS[z]}
          ondragover={(e) => {
            e.stopPropagation();
            onDragOver(e, z);
          }}
          ondrop={(e) => onDrop(e, z)}
        >
          <h3>{ZONE_LABELS[z]} <span class="count">{zoneCount(z)}</span></h3>
          {#if z === "commander" && inZone(view.entries, z).length === 0}
            <p class="muted small">
              No commander yet. Drop one here, use “As commander” on a search result, or
              <button class="link-button" onclick={onfindcommander}>find one</button>.
            </p>
          {/if}
          {#each z === "main" ? groupEntries(inZone(view.entries, z), deck.prefs.group, deck.prefs.sort) : [{ key: z, label: "", entries: inZone(view.entries, z), count: zoneCount(z) }] as g (g.key)}
            {#if g.label}
              <h4>{g.label} <span class="count">{g.count}</span></h4>
            {/if}
            {#if deck.prefs.layout === "stacks"}
              <div class={["stack", deck.prefs.stackSize]}>
                {#each g.entries as e (entryKey(e))}
                  <button
                    class={["stacked", { flagged: e.flagged }]}
                    data-key={entryKey(e)}
                    title={e.note ? `${e.name}: ${e.note}` : e.name}
                    aria-expanded={expanded === entryKey(e)}
                    onclick={(ev) => toggleStacked(e, ev.currentTarget)}
                    onmouseenter={() => previewBeside(e)}
                    onmouseleave={() => (preview = null)}
                    onfocus={() => previewBeside(e)}
                    onblur={() => (preview = null)}
                  >
                    <CardImage
                      card={entryCard(e)}
                      size={deck.prefs.stackSize === "large" ? "normal" : "thumb"}
                    />
                    {#if e.quantity > 1}<span class="qty-badge">×{e.quantity}</span>{/if}
                    {#if e.ownership}<span class="own-badge">
                        <OwnershipMark own={e.ownership} compact />
                      </span>{/if}
                  </button>
                  {#if rowEnd === entryKey(e)}
                    {#each g.entries.filter((x) => expanded === entryKey(x)) as open (entryKey(open))}
                      <div
                        id="stack-editor"
                        class="stack-editor"
                        style:--pointer-left="{pointerLeft}px"
                        role="group"
                        aria-label="Edit {open.name}"
                      >
                        <p class="stack-name"><strong>{open.name}</strong></p>
                        <EntryEditor
                          entry={open}
                          {zones}
                          suggestions={[
                            ...new Set([...open.suggested_tags, ...view.tag_suggestions]),
                          ]}
                        />
                      </div>
                    {/each}
                  {/if}
                {/each}
              </div>
            {:else}
              <ul class="entries">
                {#each g.entries as e (entryKey(e))}
                  <li>
                    <div class={["entry", { flagged: e.flagged, unknown: !e.known }]}>
                      <span class="qty">
                        <button
                          aria-label="One fewer {e.name}"
                          onclick={() => setQuantity(e, e.quantity - 1)}
                        >
                          −
                        </button>
                        <span aria-label="{e.quantity} copies">{e.quantity}</span>
                        <button
                          aria-label="One more {e.name}"
                          onclick={() => setQuantity(e, e.quantity + 1)}
                        >
                          +
                        </button>
                      </span>
                      <button
                        class="ename"
                        aria-expanded={openRows.has(entryKey(e))}
                        onclick={() => toggleRow(e)}
                        onmouseenter={() => (preview = e)}
                        onmouseleave={() => (preview = null)}
                        onfocus={() => (preview = e)}
                        onblur={() => (preview = null)}
                      >
                        {#if e.flagged}<span class="warn" aria-label="Has a problem">⚠</span>{/if}
                        {e.name}
                        {#if e.note}<span class="note-mark" aria-label="Has a note">✎</span>{/if}
                      </button>
                      <span class="tags">
                        {#each e.tags as t (t)}<span class="tag">{t}</span>{/each}
                      </span>
                      <span class="ownership">
                        {#if e.ownership}<OwnershipMark own={e.ownership} />{/if}
                      </span>
                      <ManaCost cost={e.mana_cost} size="0.95em" />
                      <span class="price">{priceText(e)}</span>
                    </div>
                    {#if openRows.has(entryKey(e))}
                      <EntryEditor
                        entry={e}
                        {zones}
                        suggestions={[...new Set([...e.suggested_tags, ...view.tag_suggestions])]}
                      />
                    {/if}
                  </li>
                {/each}
              </ul>
            {/if}
          {/each}
        </div>
      {/each}
    {:else if tab === "stats"}
      <DeckHints hints={view.hints} />
      <DeckStatsPanel stats={view.stats} pricesAsOf={view.prices_as_of} />
    {:else if tab === "synergy"}
      <DeckSynergyPanel {view} />
    {:else if tab === "missing"}
      <MissingCards missing={view.missing} />
    {:else}
      <div class="notes">
        {#if editingDescription}
          <textarea
            bind:value={description}
            rows="14"
            aria-label="Deck description (Markdown)"
            onblur={saveDescription}></textarea>
          <button onclick={saveDescription}>Done</button>
        {:else}
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <div class="markdown" onclick={blockLinks}>
            {#if view.description.trim()}
              <!-- Rendered by the backend with raw HTML escaped and unsafe links dropped (DECK-06). -->
              <!-- eslint-disable-next-line svelte/no-at-html-tags -->
              {@html view.description_html}
            {:else}
              <p class="muted">
                No description yet. Plans, combos, upgrade ideas — Markdown works.
              </p>
            {/if}
          </div>
          <button onclick={() => (editingDescription = true)}>Edit description</button>
        {/if}
      </div>
    {/if}
  </div>

  {#if preview && previewShown}
    <div
      class={["preview", { beside: deck.prefs.layout === "stacks" }]}
      style:--pane-right="{previewRight}px"
      aria-hidden="true"
    >
      <CardImage card={entryCard(preview)} size="normal" />
      {#if preview.note_html}
        <!-- Rendered by the backend with raw HTML escaped (DECK-06). -->
        <!-- eslint-disable-next-line svelte/no-at-html-tags -->
        <div class="markdown note">{@html preview.note_html}</div>
      {/if}
    </div>
  {/if}
</section>

<style>
  .tabpanel {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.6rem;
    align-content: start;
  }
  .deck {
    position: relative;
    display: grid;
    /* Long content (printing names, problem text) wraps instead of widening the panel. */
    grid-template-columns: minmax(0, 1fr);
    gap: 0.6rem;
    align-content: start;
  }
  header {
    display: grid;
    gap: 0.4rem;
  }
  .name {
    font: inherit;
    font-size: 1.3rem;
    font-weight: 700;
    border: 1px solid transparent;
    border-radius: 6px;
    background: transparent;
    color: var(--text);
    padding: 0.1rem 0.3rem;
  }
  .name:hover,
  .name:focus {
    border-color: var(--border);
  }
  .tools {
    display: flex;
    gap: 0.4rem;
    align-items: center;
    flex-wrap: wrap;
  }
  .legality {
    color: var(--ok);
    border-color: currentColor;
  }
  .legality.bad {
    color: var(--danger);
  }
  .problems {
    border: 1px solid var(--danger);
    border-radius: 8px;
    padding: 0.4rem 0.8rem;
    background: color-mix(in srgb, var(--danger) 8%, transparent);
  }
  .problems ul {
    margin: 0;
    padding-left: 1.1rem;
  }
  .problems p {
    margin: 0;
  }
  .tabs {
    display: flex;
    gap: 0.25rem;
    border-bottom: 1px solid var(--border);
  }
  .tabs button {
    border: none;
    border-bottom: 2px solid transparent;
    border-radius: 0;
    background: none;
  }
  .tabs button[aria-selected="true"] {
    border-bottom-color: var(--accent);
    font-weight: 600;
  }
  .quick {
    display: flex;
    gap: 0.35rem;
  }
  .quick input {
    flex: 1;
    font: inherit;
    padding: 0.3rem 0.55rem;
    border: 1px solid var(--control-border);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text);
    min-width: 0;
  }
  .add-error {
    margin: 0;
    color: var(--danger);
    font-size: 0.9rem;
  }
  .view-tools {
    display: flex;
    gap: 0.6rem;
    align-items: center;
    flex-wrap: wrap;
    font-size: 0.9rem;
  }
  .segmented {
    display: inline-flex;
  }
  .segmented button {
    border-radius: 0;
    padding: 0.2rem 0.6rem;
  }
  .segmented button:not(:first-child) {
    border-left: none;
  }
  .segmented button:first-child {
    border-radius: 6px 0 0 6px;
  }
  .segmented button:last-child {
    border-radius: 0 6px 6px 0;
  }
  .segmented button[aria-pressed="true"] {
    background: var(--accent);
    color: var(--accent-text);
    border-color: var(--accent);
  }
  .zone {
    border-radius: 8px;
    padding: 0.2rem 0.3rem;
  }
  .zone.drop {
    outline: 2px dashed var(--accent);
  }
  h3 {
    margin: 0.4rem 0 0.2rem;
    font-size: 1rem;
  }
  h4 {
    margin: 0.5rem 0 0.1rem;
    font-size: 0.8rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }
  .count {
    color: var(--muted);
    font-weight: normal;
    font-size: 0.85em;
  }
  .entries {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .entry {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto auto auto 3.5rem;
    gap: 0.5rem;
    align-items: center;
    padding: 0.1rem 0.2rem;
    border-radius: 4px;
  }
  .entry:hover {
    background: var(--surface);
  }
  .entry.unknown .ename {
    font-style: italic;
    color: var(--muted);
  }
  .qty {
    display: inline-flex;
    align-items: center;
    gap: 0.15rem;
    font-variant-numeric: tabular-nums;
  }
  .qty span {
    min-width: 1.4rem;
    text-align: center;
  }
  .qty button {
    padding: 0 0.35rem;
    line-height: 1.3;
    font-size: 0.85rem;
  }
  .ename {
    text-align: left;
    border: none;
    background: none;
    padding: 0.1rem 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .flagged .ename,
  .warn {
    color: var(--danger);
  }
  .note-mark {
    color: var(--muted);
    font-size: 0.85em;
  }
  .tags {
    display: inline-flex;
    gap: 0.2rem;
  }
  .tag {
    font-size: 0.72rem;
    padding: 0 0.4rem;
    border-radius: 999px;
    background: color-mix(in srgb, var(--accent) 18%, transparent);
  }
  .price {
    text-align: right;
    color: var(--muted);
    font-size: 0.85rem;
    font-variant-numeric: tabular-nums;
  }
  .stack {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }
  .stacked {
    position: relative;
    width: 7.5rem;
    padding: 0;
    border: none;
    background: none;
    /* A new width must apply at once: the row is measured right after a size
       change, and the reduced-motion rule in app.css gives everything a
       (very short) transition. */
    transition-property: none;
  }
  /* Two in a row at any panel width. */
  .stack.medium .stacked {
    width: calc((100% - 0.5rem) / 2);
  }
  .stack.large .stacked {
    width: min(100%, 20rem);
  }
  .stacked.flagged {
    outline: 2px solid var(--danger);
    border-radius: 5%;
  }
  .qty-badge {
    position: absolute;
    right: 0.3rem;
    bottom: 0.3rem;
    padding: 0 0.4rem;
    border-radius: 999px;
    background: var(--accent);
    color: var(--accent-text);
    font-weight: 600;
    font-size: 0.85rem;
  }
  .own-badge {
    position: absolute;
    left: 0.3rem;
    bottom: 0.3rem;
  }
  .stack-name {
    margin: 0 0 0.3rem;
  }
  .stack-editor {
    position: relative;
    flex-basis: 100%;
    margin-top: 0.4rem;
    padding: 0.6rem 0.75rem;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface);
  }
  /* Points up at the open card. */
  .stack-editor::before {
    content: "";
    position: absolute;
    top: -0.45rem;
    left: calc(var(--pointer-left) - 0.45rem);
    width: 0.8rem;
    height: 0.8rem;
    background: var(--surface);
    border-left: 1px solid var(--border);
    border-top: 1px solid var(--border);
    transform: rotate(45deg);
  }
  .empty {
    padding: 0.5rem 0;
  }
  .empty p {
    margin: 0 0 0.5rem;
  }
  .notes {
    display: grid;
    gap: 0.5rem;
    justify-items: start;
  }
  .notes textarea {
    width: 100%;
    font: inherit;
    padding: 0.5rem;
    border: 1px solid var(--control-border);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text);
  }
  .markdown :global(a) {
    color: var(--accent);
    cursor: default;
  }
  .preview {
    position: fixed;
    right: 1.5rem;
    bottom: 1.5rem;
    width: 15rem;
    display: grid;
    gap: 0.4rem;
    pointer-events: none;
    z-index: 5;
  }
  .preview.beside {
    right: calc(var(--pane-right) + 0.75rem);
    width: 18rem;
  }
  .preview .note {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 0.4rem 0.6rem;
    font-size: 0.9rem;
  }
  .preview .note :global(p) {
    margin: 0;
  }
  .muted {
    color: var(--muted);
  }
  .small {
    font-size: 0.9rem;
  }
</style>
