<script lang="ts">
  import { onMount } from "svelte";
  import { commands, type CollectionFormatInfo } from "../lib/bindings";
  import { describeError, unwrap } from "../lib/api";
  import type {
    CollectionRow_Serialize as CollectionRow,
    Condition,
    CopyKind,
    Finish,
    LibraryItem_Deserialize as LibraryItem,
    PrintingView_Serialize as PrintingView,
  } from "../lib/bindings";
  import {
    CONDITION_LABELS,
    FINISH_LABELS,
    KIND_LABELS,
    collection,
    usd,
  } from "../lib/collection.svelte";
  import CardInLibrary from "../lib/CardInLibrary.svelte";
  import CardImage from "../lib/CardImage.svelte";
  import ErrorBanner from "../lib/ErrorBanner.svelte";
  import ManaCost from "../lib/ManaCost.svelte";
  import { formatCount, formatDate } from "../lib/format";
  import { importer } from "../lib/importer.svelte";
  import { shell } from "../lib/shell.svelte";

  // The Library screen (LIB-02): the cards the user owns, real and proxy.

  let filterTimer: ReturnType<typeof setTimeout> | null = null;
  let selectedId = $state<number | null>(null);

  onMount(() => void collection.load());

  const view = $derived(collection.view);
  const selected = $derived(view?.rows.find((r) => r.id === selectedId) ?? view?.rows[0] ?? null);

  function onFilter(value: string) {
    collection.query = value;
    if (filterTimer) clearTimeout(filterTimer);
    filterTimer = setTimeout(() => void collection.load(), 200);
  }

  function edit(row: CollectionRow, patch: Partial<LibraryItem>) {
    void collection.update(row.id, { ...row.item, ...patch }).then((id) => {
      // Changing what identifies a line gives it a new id; keep it selected.
      if (id != null && selectedId === row.id) selectedId = id;
    });
  }

  // Printings of the selected card, for the picker.
  let printings = $state<PrintingView[]>([]);
  const selectedCard = $derived(selected?.known ? selected.item.oracle_id : null);
  $effect(() => {
    const id = selectedCard;
    printings = [];
    if (!id) return;
    let current = true;
    void commands.cardPrintings(id).then((out) => {
      if (current && out.status === "ok") printings = out.data;
    });
    return () => {
      current = false;
    };
  });

  function setQuantity(row: CollectionRow, value: number) {
    if (!Number.isFinite(value) || value < 1 || value === row.item.quantity) return;
    edit(row, { quantity: Math.min(Math.floor(value), 9999) });
  }

  function printingText(row: CollectionRow): string {
    if (!row.item.printing_id) return "Printing not set";
    if (!row.set_code) return "Printing not in card data";
    return `${row.set_code.toUpperCase()} #${row.collector_number ?? ""}`;
  }

  // Export (LIB-07).
  let exportOpen = $state(false);
  let exportFormat = $state("grimoire_json");
  let exportStatus = $state("");
  let formats = $state<CollectionFormatInfo[]>([]);

  async function showExport() {
    exportOpen = !exportOpen;
    exportStatus = "";
    if (!formats.length) formats = await commands.collectionFormats();
  }

  function leftOutText(n: number): string {
    return n
      ? ` ${n} proxy ${n === 1 ? "line was" : "lines were"} left out: this format has no proxies.`
      : "";
  }

  async function copyExport() {
    try {
      const out = await unwrap(commands.collectionExport(exportFormat));
      await navigator.clipboard.writeText(out.text);
      exportStatus = `Copied to the clipboard.${leftOutText(out.proxies_left_out)}`;
    } catch (e) {
      exportStatus = describeError(e).message;
    }
    shell.announce(exportStatus);
  }

  async function saveExport() {
    try {
      const preview = await unwrap(commands.collectionExport(exportFormat));
      const path = await unwrap(commands.saveCollectionExport(exportFormat));
      if (path) exportStatus = `Saved to ${path}.${leftOutText(preview.proxies_left_out)}`;
    } catch (e) {
      exportStatus = describeError(e).message;
    }
    if (exportStatus) shell.announce(exportStatus);
  }

  function addList() {
    void importer.start("", null, null, true);
  }

  const summary = $derived.by(() => {
    if (!view) return "";
    const parts = [
      `${formatCount(view.cards)} ${view.cards === 1 ? "card" : "cards"}`,
      `${formatCount(view.real)} real`,
    ];
    if (view.proxy)
      parts.push(`${formatCount(view.proxy)} ${view.proxy === 1 ? "proxy" : "proxies"}`);
    return parts.join(" · ");
  });
</script>

<div class="library-screen">
  <header class="head">
    <h1>Library</h1>
    <button disabled={!view?.can_undo} onclick={() => collection.undo()}>Undo</button>
    <button disabled={!view?.can_redo} onclick={() => collection.redo()}>Redo</button>
    <button aria-expanded={exportOpen} onclick={showExport}>Export…</button>
    <button class="primary" onclick={addList}>Add a list…</button>
  </header>

  {#if exportOpen}
    <section class="export" aria-label="Export the library">
      <label>
        Format
        <select bind:value={exportFormat}>
          {#each formats as f (f.id)}
            <option value={f.id}>{f.label}</option>
          {/each}
        </select>
      </label>
      <button onclick={copyExport}>Copy</button>
      <button class="primary" onclick={saveExport}>Save file…</button>
      {#if formats.find((f) => f.id === exportFormat)?.has_proxies === false}
        <span class="muted">Proxies are left out: this tool has no place for them.</span>
      {/if}
      <span class="status" role="status">{exportStatus}</span>
    </section>
  {/if}

  {#if collection.error}
    <ErrorBanner error={collection.error} />
  {/if}

  {#if view}
    <p class="totals" aria-live="polite">
      <span>{summary}</span>
      <span>
        Value of real cards <strong>{usd(view.real_usd)}</strong>
        {#if view.unpriced}
          <span class="muted">({view.unpriced} without a price)</span>
        {/if}
      </span>
      {#if view.prices_as_of}
        <span class="muted">Prices from card data of {formatDate(view.prices_as_of)}</span>
      {/if}
    </p>

    {#if view.lines === 0}
      <section class="empty">
        <h2>Keep track of the cards you own</h2>
        <p>
          Add cards from Search: open a card and choose <strong>Add to library</strong>, or select a
          result and press <kbd>L</kbd> (<kbd>Shift</kbd>+<kbd>L</kbd> for a proxy).
        </p>
        <p>
          Or paste a list of cards anywhere in this screen, or choose <strong>Add a list…</strong>.
        </p>
        <p class="muted">
          Decks then show which cards you own, which are proxies and which are missing. Nothing is
          set aside: a card counts as owned in every deck that uses it.
        </p>
      </section>
    {:else}
      <div class="filter-row">
        <label class="visually-hidden" for="library-filter">Filter the library</label>
        <input
          id="library-filter"
          class="filter"
          placeholder="Filter with search terms, like t:creature or c:g"
          value={collection.query}
          oninput={(e) => onFilter(e.currentTarget.value)}
          spellcheck="false"
          autocomplete="off"
        />
        <span class="muted">
          {formatCount(view.rows.length)} of {formatCount(view.lines)}
          {view.lines === 1 ? "line" : "lines"}
        </span>
      </div>
      {#each view.problems as p (p.start)}
        <p class="problem" role="alert">{p.message}</p>
      {/each}

      <div class="body">
        <div class="table-wrap">
          <table>
            <thead>
              <tr>
                <th scope="col">Card</th>
                <th scope="col">Copies</th>
                <th scope="col">Kind</th>
                <th scope="col">Finish</th>
                <th scope="col">Condition</th>
                <th scope="col">Language</th>
                <th scope="col" class="num">Price</th>
                <th scope="col"><span class="visually-hidden">Remove</span></th>
              </tr>
            </thead>
            <tbody>
              {#each view.rows as row (row.id)}
                <tr
                  aria-selected={selected?.id === row.id}
                  onfocusin={() => (selectedId = row.id)}
                  onclick={() => (selectedId = row.id)}
                >
                  <th scope="row" class="card">
                    <span class="name">{row.item.name}</span>
                    <ManaCost cost={row.mana_cost} />
                    <span class="sub muted">
                      {printingText(row)}{#if !row.known}
                        · not in current card data{/if}
                    </span>
                  </th>
                  <td>
                    <input
                      class="qty"
                      type="number"
                      min="1"
                      max="9999"
                      aria-label="Copies of {row.item.name}"
                      value={row.item.quantity}
                      onchange={(e) => setQuantity(row, e.currentTarget.valueAsNumber)}
                    />
                  </td>
                  <td>
                    <select
                      aria-label="Kind of {row.item.name}"
                      value={row.item.kind}
                      onchange={(e) => edit(row, { kind: e.currentTarget.value as CopyKind })}
                    >
                      {#each Object.entries(KIND_LABELS) as [k, label] (k)}
                        <option value={k}>{label}</option>
                      {/each}
                    </select>
                  </td>
                  <td>
                    <select
                      aria-label="Finish of {row.item.name}"
                      value={row.item.finish}
                      onchange={(e) => edit(row, { finish: e.currentTarget.value as Finish })}
                    >
                      {#each collection.choices?.finishes ?? [] as f (f)}
                        <option value={f}>{FINISH_LABELS[f]}</option>
                      {/each}
                    </select>
                  </td>
                  <td>
                    <select
                      aria-label="Condition of {row.item.name}"
                      value={row.item.condition ?? ""}
                      onchange={(e) =>
                        edit(row, {
                          condition: (e.currentTarget.value || null) as Condition | null,
                        })}
                    >
                      <option value="">Not set</option>
                      {#each collection.choices?.conditions ?? [] as c (c)}
                        <option value={c} title={CONDITION_LABELS[c]}>{c}</option>
                      {/each}
                    </select>
                  </td>
                  <td>
                    <select
                      aria-label="Language of {row.item.name}"
                      value={row.item.language}
                      onchange={(e) => edit(row, { language: e.currentTarget.value })}
                    >
                      {#each collection.choices?.languages ?? [] as [code, name] (code)}
                        <option value={code}>{name}</option>
                      {/each}
                      {#if !collection.choices?.languages.some(([c]) => c === row.item.language)}
                        <option value={row.item.language}>{row.item.language}</option>
                      {/if}
                    </select>
                  </td>
                  <td class="num">
                    {#if row.item.kind === "proxy"}
                      <span class="muted" title="Proxies aren't counted in the value">—</span>
                    {:else if row.price_usd != null}
                      {usd(row.price_usd * row.item.quantity)}
                    {:else}
                      <span class="muted">No price</span>
                    {/if}
                  </td>
                  <td>
                    <button
                      class="remove"
                      aria-label="Remove {row.item.name} from the library"
                      title="Remove"
                      onclick={(e) => {
                        e.stopPropagation();
                        void collection.remove([row.id], row.item.name);
                      }}
                    >
                      ×
                    </button>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        {#if selected}
          <aside class="preview" aria-label="Selected card">
            <CardImage
              card={{
                printing_id: selected.shown_printing ?? "",
                name: selected.item.name,
                mana_cost: selected.mana_cost,
                type_line: selected.type_line,
                oracle_text: "",
                power: null,
                toughness: null,
                loyalty: null,
                image_faces: selected.image_faces,
              }}
              size="normal"
            />
            <h2>{selected.item.name}</h2>
            <CardInLibrary oracleId={selected.item.oracle_id} showDecks />
            {#if selected.known}
              <label class="note">
                Printing
                <select
                  value={selected.item.printing_id ?? ""}
                  onchange={(e) => edit(selected, { printing_id: e.currentTarget.value || null })}
                  aria-describedby="printing-help"
                >
                  <option value="">Not set</option>
                  {#each printings as p (p.printing_id)}
                    <option value={p.printing_id}>
                      {p.set_name} ({p.set_code.toUpperCase()}) #{p.collector_number} · {p.released_at.slice(
                        0,
                        4,
                      )} · {p.price_usd == null ? "no price" : usd(p.price_usd)}
                    </option>
                  {/each}
                  {#if selected.item.printing_id && !printings.some((p) => p.printing_id === selected.item.printing_id)}
                    <option value={selected.item.printing_id}>{printingText(selected)}</option>
                  {/if}
                </select>
              </label>
              <p id="printing-help" class="muted small">
                {selected.item.printing_id
                  ? "The picture and price are for this printing."
                  : "Pick the set your copy is from to get its own picture and price. Until then, the card's default printing is used. Decks count the copy either way."}
              </p>
            {/if}
            <p class="muted small">Added {formatDate(selected.added_at)}</p>
            <label class="note">
              Note
              <textarea
                rows="3"
                value={selected.item.note}
                onchange={(e) => edit(selected, { note: e.currentTarget.value })}></textarea>
            </label>
            <button onclick={() => shell.go("search")}>Find more cards</button>
          </aside>
        {/if}
      </div>
    {/if}
  {/if}
</div>

<style>
  .library-screen {
    display: grid;
    gap: 0.75rem;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }
  h1 {
    margin: 0;
    font-size: 1.4rem;
    flex: 1;
  }
  .export {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.6rem;
    padding: 0.6rem 0.75rem;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface);
  }
  .status {
    font-size: 0.9rem;
  }
  .totals {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem 1.25rem;
    margin: 0;
  }
  .empty {
    max-width: 40rem;
    padding: 1rem 1.25rem;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface);
  }
  .empty h2 {
    margin-top: 0;
    font-size: 1.1rem;
  }
  .filter-row {
    display: flex;
    align-items: center;
    gap: 0.75rem;
  }
  .filter {
    font: inherit;
    font-family: ui-monospace, "SF Mono", Menlo, Consolas, monospace;
    flex: 1;
    max-width: 32rem;
    padding: 0.4rem 0.6rem;
    border: 1px solid var(--control-border);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text);
  }
  .problem {
    margin: 0;
    color: var(--danger, var(--text));
  }
  .body {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 15rem;
    gap: 1.25rem;
    align-items: start;
  }
  .table-wrap {
    overflow-x: auto;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 0.3rem 0.4rem;
    border-bottom: 1px solid var(--border);
    text-align: left;
    vertical-align: middle;
  }
  thead th {
    font-size: 0.85rem;
    font-weight: 600;
  }
  tr[aria-selected="true"] {
    background: var(--surface);
  }
  .card {
    font-weight: normal;
  }
  .name {
    font-weight: 600;
  }
  .sub {
    display: block;
    font-size: 0.85rem;
  }
  .num {
    text-align: right;
    white-space: nowrap;
  }
  .qty {
    width: 4.5rem;
  }
  input,
  select,
  textarea {
    font: inherit;
    padding: 0.2rem 0.35rem;
    border: 1px solid var(--control-border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--text);
  }
  .remove {
    padding: 0.1rem 0.5rem;
  }
  .preview {
    position: sticky;
    top: 1rem;
    display: grid;
    gap: 0.5rem;
  }
  .preview h2 {
    margin: 0;
    font-size: 1.05rem;
  }
  .preview p {
    margin: 0;
  }
  .small {
    font-size: 0.85rem;
  }
  .note select {
    width: 100%;
    min-width: 0;
  }
  .note {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.2rem;
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
</style>
