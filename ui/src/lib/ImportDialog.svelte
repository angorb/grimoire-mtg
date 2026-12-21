<script lang="ts">
  import { onMount } from "svelte";
  import {
    commands,
    type CsvFieldInfo,
    type DeckFormat,
    type ListFormatInfo,
    type Zone,
  } from "./bindings";
  import ErrorBanner from "./ErrorBanner.svelte";
  import ReviewLine from "./ReviewLine.svelte";
  import { library, ZONE_LABELS } from "./deck.svelte";
  import { importer } from "./importer.svelte";

  // Import a deck list (IO-01..09): paste or open a file, review what was
  // matched, then save. Rendered once in App.svelte.
  let dialog = $state<HTMLDialogElement | null>(null);
  let formats = $state<ListFormatInfo[]>([]);
  let fields = $state<CsvFieldInfo[]>([]);
  let copied = $state(false);
  const SAMPLE = "Commander\n1 Thrasios, Triton Hero\n\nDeck\n1 Sol Ring\n4 Island";

  onMount(async () => {
    formats = await commands.listFormats();
    fields = await commands.csvFields();
    if (library.formats.length === 0) await library.refresh();
  });

  $effect(() => {
    if (!dialog) return;
    if (importer.open && !dialog.open) dialog.showModal();
    else if (!importer.open && dialog.open) dialog.close();
  });

  const p = $derived(importer.preview);
  const review = $derived(p ? p.lines.filter((l) => l.needs_review) : []);
  const zoneTotals = $derived.by(() => {
    const totals: [Zone, number][] = [];
    for (const l of p?.lines ?? []) {
      if (!importer.cardFor(l.index)) continue;
      const t = totals.find(([z]) => z === l.zone);
      if (t) t[1] += l.count;
      else totals.push([l.zone, l.count]);
    }
    return totals;
  });

  function remap(column: number, field: string) {
    const csv = p?.csv;
    if (!csv) return;
    const columns = csv.columns.map((c, i) => (i === column ? field : c));
    void importer.read("csv", columns);
  }

  async function copyIssues() {
    const text = (p?.issues ?? []).map((i) => i.text).join("\n");
    await navigator.clipboard.writeText(text);
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }

  const howLabel: Record<string, string> = {
    exact: "",
    loose: "loose name",
    by_id: "by ID",
    fuzzy: "guess",
  };

  function lineNote(index: number, how: string | null): string {
    if (!importer.cardFor(index)) return "skipped";
    if (importer.picks[index]) return "your pick";
    return howLabel[how ?? "exact"] ?? "";
  }
</script>

<dialog
  bind:this={dialog}
  oncancel={(e) => {
    e.preventDefault();
    importer.close();
  }}
  aria-labelledby="import-title"
>
  <div class="body">
    <h2 id="import-title">
      {importer.target === "library"
        ? "Add cards to your library"
        : importer.intoDeck && importer.target === "into"
          ? `Add cards to ${importer.intoDeck.name}`
          : "Import a deck list"}
    </h2>

    {#if importer.error}
      <ErrorBanner error={importer.error} />
    {/if}

    {#if !p}
      <p class="muted">
        Paste a list from MTG Arena, MTGO, Moxfield, Archidekt or a spreadsheet (CSV), or open a
        file. Grimoire works out the format and shows you anything it isn't sure about before
        saving.
      </p>
      <!-- svelte-ignore a11y_autofocus -->
      <textarea
        bind:value={importer.text}
        rows="14"
        aria-label="Deck list"
        placeholder={SAMPLE}
        spellcheck="false"
        autofocus></textarea>
      <div class="buttons">
        <button onclick={() => importer.openFile()}>Open a file…</button>
        <span class="spacer"></span>
        <button onclick={() => importer.close()}>Cancel</button>
        <button
          class="primary"
          disabled={!importer.text.trim() || importer.busy}
          onclick={() => importer.read()}
        >
          {importer.busy ? "Reading…" : "Read list"}
        </button>
      </div>
    {:else}
      <div class="row">
        <label>
          Read as
          <select
            value={p.format}
            onchange={(e) => importer.read(e.currentTarget.value)}
            disabled={importer.busy}
          >
            {#each formats as f (f.id)}
              <option value={f.id}>{f.label}</option>
            {/each}
          </select>
        </label>
        {#if importer.fileName}
          <span class="muted">from {importer.fileName}</span>
        {/if}
      </div>

      {#if p.csv}
        <fieldset class="columns">
          <legend>CSV columns</legend>
          {#each p.csv.headers as h, i (i)}
            <label>
              <span class="header">{h || `Column ${i + 1}`}</span>
              <select value={p.csv.columns[i]} onchange={(e) => remap(i, e.currentTarget.value)}>
                {#each fields as f (f.id)}
                  <option value={f.id}>{f.label}</option>
                {/each}
              </select>
            </label>
          {/each}
        </fieldset>
      {/if}

      <fieldset class="target">
        <legend>Save as</legend>
        {#if importer.intoDeck}
          <label class="radio">
            <input type="radio" bind:group={importer.target} value="into" />
            Add to <strong>{importer.intoDeck.name}</strong> (one undo step)
          </label>
        {/if}
        <label class="radio">
          <input type="radio" bind:group={importer.target} value="new" />
          A new deck
        </label>
        <label class="radio">
          <input type="radio" bind:group={importer.target} value="library" />
          Cards I own (my library)
        </label>
        {#if importer.target === "library"}
          <div class="row" role="group" aria-label="Copies">
            <label class="radio">
              <input type="radio" bind:group={importer.copies} value="real" />
              Real cards
            </label>
            <label class="radio">
              <input type="radio" bind:group={importer.copies} value="proxy" />
              Proxies
            </label>
          </div>
        {/if}
        {#if importer.target === "new"}
          <div class="row">
            <label>
              Name
              <input bind:value={importer.name} />
            </label>
            <label>
              Format
              <select bind:value={importer.format}>
                {#each library.formats as f (f.format)}
                  <option value={f.format as DeckFormat}>{f.label}</option>
                {/each}
              </select>
            </label>
            {#if p.deck_format_guessed && importer.format === p.deck_format}
              <span class="muted">Guessed from the list.</span>
            {/if}
          </div>
        {/if}
      </fieldset>

      <p class="summary">
        <strong>{importer.cards} cards</strong> ready
        {#each zoneTotals as [zone, n] (zone)}
          <span class="zone">{ZONE_LABELS[zone]} {n}</span>
        {/each}
        {#if review.length > 0}
          · <span class="warn">
            {review.length}
            {review.length === 1 ? "line needs" : "lines need"} a look
          </span>
        {/if}
        {#if p.issues.length > 0}
          · <span class="warn">
            {p.issues.length}
            {p.issues.length === 1 ? "line" : "lines"} not read
          </span>
        {/if}
      </p>
      {#if p.commanders_guessed}
        <p class="note">The cards set apart by a blank line became the commanders.</p>
      {/if}
      {#if p.sideboard_guessed}
        <p class="note">The cards after the last blank line became the sideboard.</p>
      {/if}

      {#if review.length > 0}
        <h3>Check these</h3>
        <ul class="review">
          {#each review as line (line.index)}
            <ReviewLine {line} />
          {/each}
        </ul>
      {/if}

      {#if p.issues.length > 0}
        <h3>
          Lines that couldn't be read
          <button class="small" onclick={copyIssues}>{copied ? "Copied" : "Copy them"}</button>
        </h3>
        <ul class="issues">
          {#each p.issues as issue (issue.line_no)}
            <li>
              <span class="no">Line {issue.line_no}</span>
              <code>{issue.text}</code>
              <span class="muted">{issue.message}</span>
            </li>
          {/each}
        </ul>
      {/if}

      <details>
        <summary>All {p.lines.length} lines</summary>
        <table>
          <tbody>
            {#each p.lines as l (l.index)}
              <tr class={{ skipped: !importer.cardFor(l.index) }}>
                <td class="num">{l.count}</td>
                <td>{importer.cardFor(l.index)?.name ?? l.typed}</td>
                <td class="muted">{ZONE_LABELS[l.zone]}</td>
                <td class="muted">{lineNote(l.index, l.how)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </details>

      <div class="buttons">
        <button onclick={() => importer.reset()}>Back</button>
        <span class="spacer"></span>
        <button onclick={() => importer.close()}>Cancel</button>
        <button
          class="primary"
          disabled={importer.busy || importer.cards === 0}
          onclick={() => importer.save()}
        >
          {importer.target === "library"
            ? `Add ${importer.cards} to my library`
            : importer.target === "into" && importer.intoDeck
              ? `Add ${importer.cards} cards`
              : `Create deck with ${importer.cards} cards`}
        </button>
      </div>
    {/if}
  </div>
</dialog>

<style>
  dialog {
    border: 1px solid var(--border);
    border-radius: 12px;
    background: var(--surface);
    color: var(--text);
    padding: 0;
    width: min(52rem, 94vw);
    max-height: 90vh;
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.4);
  }
  .body {
    display: grid;
    gap: 0.75rem;
    padding: 1.1rem 1.3rem;
  }
  h2 {
    margin: 0;
    font-size: 1.2rem;
  }
  h3 {
    margin: 0.3rem 0 0;
    font-size: 0.95rem;
    display: flex;
    gap: 0.5rem;
    align-items: center;
  }
  p {
    margin: 0;
  }
  textarea,
  input:not([type="radio"]),
  select {
    font: inherit;
    padding: 0.3rem 0.5rem;
    border: 1px solid var(--control-border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--text);
  }
  textarea {
    width: 100%;
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 0.9rem;
  }
  .row {
    display: flex;
    gap: 0.75rem;
    align-items: end;
    flex-wrap: wrap;
  }
  label {
    display: grid;
    gap: 0.2rem;
    font-size: 0.85rem;
  }
  label.radio {
    display: flex;
    gap: 0.4rem;
    align-items: center;
    font-size: 0.95rem;
  }
  fieldset {
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 0.5rem 0.75rem 0.7rem;
    display: grid;
    gap: 0.5rem;
    margin: 0;
  }
  legend {
    font-size: 0.85rem;
    color: var(--muted);
    padding: 0 0.3rem;
  }
  .columns {
    grid-template-columns: repeat(auto-fill, minmax(10rem, 1fr));
  }
  .header {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .summary {
    display: flex;
    gap: 0.5rem;
    flex-wrap: wrap;
    align-items: baseline;
  }
  .zone {
    font-size: 0.85rem;
    padding: 0 0.45rem;
    border-radius: 999px;
    background: color-mix(in srgb, var(--accent) 15%, transparent);
  }
  .warn {
    color: var(--danger);
  }
  .note {
    font-size: 0.9rem;
    color: var(--muted);
  }
  .review,
  .issues {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.4rem;
  }
  .issues li {
    display: flex;
    gap: 0.5rem;
    align-items: baseline;
    flex-wrap: wrap;
  }
  .no {
    color: var(--muted);
    font-size: 0.8rem;
  }
  details summary {
    cursor: pointer;
    color: var(--muted);
  }
  table {
    border-collapse: collapse;
    margin-top: 0.4rem;
    font-size: 0.9rem;
  }
  td {
    padding: 0.1rem 0.6rem 0.1rem 0;
  }
  td.num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  tr.skipped td {
    text-decoration: line-through;
    color: var(--muted);
  }
  .buttons {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    position: sticky;
    bottom: 0;
    padding-top: 0.5rem;
    background: var(--surface);
  }
  .spacer {
    flex: 1;
  }
  .small {
    font-size: 0.8rem;
    padding: 0.1rem 0.5rem;
  }
  .muted {
    color: var(--muted);
  }
</style>
