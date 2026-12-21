<script lang="ts">
  import { onMount } from "svelte";
  import {
    commands,
    type EntryView_Serialize as EntryView,
    type PrintingView,
    type Zone,
  } from "./bindings";
  import { deck, ZONE_LABELS } from "./deck.svelte";
  import OracleText from "./OracleText.svelte";

  // Per-entry details (DECK-05, DECK-06): printing, tags, note, zone.
  let { entry, zones, suggestions }: { entry: EntryView; zones: Zone[]; suggestions: string[] } =
    $props();

  let printings = $state<PrintingView[]>([]);
  let tagText = $state("");
  let note = $state("");
  $effect(() => {
    // Refresh the fields when the entry changes (after a save, undo or redo).
    tagText = entry.tags.join(", ");
    note = entry.note;
  });
  const listId = $derived(`tags-${entry.zone}-${entry.oracle_id}`);

  onMount(async () => {
    if (entry.known) {
      const r = await commands.cardPrintings(entry.oracle_id);
      if (r.status === "ok") printings = r.data;
    }
  });

  const key = $derived({ zone: entry.zone, oracle_id: entry.oracle_id });

  function saveTags() {
    const tags = tagText
      .split(",")
      .map((t) => t.trim())
      .filter(Boolean);
    if (tags.join("\u0000") !== entry.tags.join("\u0000"))
      void deck.edit({ kind: "set_tags", ...key, tags });
  }

  function saveNote() {
    if (note.trim() !== entry.note) void deck.edit({ kind: "set_note", ...key, note });
  }

  function setPrinting(id: string) {
    void deck.edit({ kind: "set_printing", ...key, printing_id: id === "" ? null : id });
  }

  function moveTo(to: Zone) {
    void deck.edit({
      kind: "move",
      from: entry.zone,
      to,
      oracle_id: entry.oracle_id,
      count: entry.quantity,
    });
  }

  function priceText(p: number | null) {
    return p == null ? "no price" : `$${p.toFixed(2)}`;
  }
</script>

<div class="editor">
  {#if entry.oracle_text}
    <p class="oracle"><OracleText text={entry.oracle_text} /></p>
  {/if}
  {#if entry.known}
    <label>
      Printing
      <select
        value={entry.chosen_printing ?? ""}
        onchange={(e) => setPrinting(e.currentTarget.value)}
      >
        <option value="">Default ({entry.printing?.set_code.toUpperCase() ?? "—"})</option>
        {#each printings as p (p.printing_id)}
          <option value={p.printing_id}>
            {p.set_name} ({p.set_code.toUpperCase()}) #{p.collector_number} · {p.released_at.slice(
              0,
              4,
            )} · {priceText(p.price_usd ?? null)}
          </option>
        {/each}
      </select>
    </label>
  {/if}
  <label>
    Categories <span class="muted">(comma-separated)</span>
    <input
      bind:value={tagText}
      list={listId}
      placeholder="Ramp, Removal, Win-con"
      onblur={saveTags}
      onkeydown={(e) => e.key === "Enter" && saveTags()}
    />
    <datalist id={listId}>
      {#each suggestions as s (s)}
        <option value={[...tagText.split(",").slice(0, -1), ` ${s}`].join(",").trim()}></option>
      {/each}
    </datalist>
  </label>
  <label>
    Note <span class="muted">(Markdown)</span>
    <textarea bind:value={note} rows="2" onblur={saveNote}></textarea>
  </label>
  <div class="row">
    {#each zones.filter((z) => z !== entry.zone) as z (z)}
      <button onclick={() => moveTo(z)}>Move to {ZONE_LABELS[z]}</button>
    {/each}
    <button class="danger" onclick={() => deck.edit({ kind: "set_quantity", ...key, quantity: 0 })}>
      Remove
    </button>
  </div>
</div>

<style>
  .editor {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.5rem;
    padding: 0.6rem 0.75rem;
    margin: 0.2rem 0 0.5rem;
    border-left: 3px solid var(--accent);
    background: var(--surface);
    border-radius: 0 6px 6px 0;
  }
  label {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.15rem;
    font-size: 0.85rem;
  }
  input,
  textarea,
  select {
    font: inherit;
    font-size: 0.9rem;
    padding: 0.25rem 0.45rem;
    border: 1px solid var(--control-border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--text);
    max-width: 100%;
    min-width: 0;
  }
  textarea {
    resize: vertical;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
  }
  .row button {
    font-size: 0.85rem;
    padding: 0.2rem 0.6rem;
  }
  .danger {
    color: var(--danger);
  }
  .muted {
    color: var(--muted);
  }
  .oracle {
    margin: 0;
    font-size: 0.85rem;
  }
</style>
