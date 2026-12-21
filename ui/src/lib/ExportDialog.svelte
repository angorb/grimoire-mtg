<script lang="ts">
  import { onMount } from "svelte";
  import { commands, type ListFormatInfo } from "./bindings";
  import { describeError, unwrap } from "./api";
  import type { AppError } from "./bindings";
  import ErrorBanner from "./ErrorBanner.svelte";
  import { exporter } from "./exporter.svelte";

  // Export the open deck: preview, copy to the clipboard, or save a file.
  let dialog = $state<HTMLDialogElement | null>(null);
  let formats = $state<ListFormatInfo[]>([]);
  let format = $state("text");
  let text = $state("");
  let error = $state<AppError | null>(null);
  let status = $state("");

  const NOTES: Record<string, string> = {
    text: "Plain text keeps zones and chosen printings. Tags and notes are left out; use CSV or Grimoire JSON to keep them.",
    arena:
      "For MTG Arena. Arena has no maybeboard, so it's left out, as are tags and notes. Cards Arena doesn't have will be rejected there.",
    mtgo: "For MTGO. Commanders and the companion go in the sideboard, as MTGO expects. The maybeboard, printings, tags and notes are left out.",
    dek: "For MTGO. Commanders and the companion go in the sideboard, as MTGO expects. The maybeboard, printings, tags and notes are left out.",
    csv: "For spreadsheets and other tools. Keeps zones, printings, tags and notes.",
    json: "Grimoire's own format. Keeps everything; use it for backups or to move decks between computers.",
  };

  onMount(async () => {
    formats = (await commands.listFormats()).filter((f) => f.can_write);
  });

  $effect(() => {
    if (!dialog) return;
    if (exporter.deck && !dialog.open) dialog.showModal();
    else if (!exporter.deck && dialog.open) dialog.close();
  });

  $effect(() => {
    const d = exporter.deck;
    const f = format;
    status = "";
    if (!d) return;
    unwrap(commands.exportDeck(d.id, f))
      .then((t) => {
        text = t;
        error = null;
      })
      .catch((e: unknown) => {
        text = "";
        error = describeError(e);
      });
  });

  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      status = "Copied to the clipboard.";
    } catch (e) {
      error = describeError(e);
    }
  }

  async function save() {
    const d = exporter.deck;
    if (!d) return;
    try {
      const path = await unwrap(commands.saveExport(d.id, format));
      if (path) status = `Saved to ${path}`;
    } catch (e) {
      error = describeError(e);
    }
  }
</script>

<dialog
  bind:this={dialog}
  oncancel={(e) => {
    e.preventDefault();
    exporter.close();
  }}
  aria-labelledby="export-title"
>
  {#if exporter.deck}
    <div class="body">
      <h2 id="export-title">Export {exporter.deck.name}</h2>
      <label>
        Format
        <select bind:value={format}>
          {#each formats as f (f.id)}
            <option value={f.id}>{f.label}</option>
          {/each}
        </select>
      </label>
      <p class="muted">{NOTES[format] ?? ""}</p>
      {#if error}
        <ErrorBanner {error} />
      {/if}
      <textarea readonly rows="16" value={text} aria-label="Exported list" spellcheck="false"
      ></textarea>
      <div class="buttons">
        <span class="status" role="status">{status}</span>
        <span class="spacer"></span>
        <button onclick={() => exporter.close()}>Close</button>
        <button onclick={copy} disabled={!text}>Copy</button>
        <button class="primary" onclick={save} disabled={!text}>Save…</button>
      </div>
    </div>
  {/if}
</dialog>

<style>
  dialog {
    border: 1px solid var(--border);
    border-radius: 12px;
    background: var(--surface);
    color: var(--text);
    padding: 0;
    width: min(44rem, 94vw);
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.4);
  }
  .body {
    display: grid;
    gap: 0.7rem;
    padding: 1.1rem 1.3rem;
  }
  h2 {
    margin: 0;
    font-size: 1.2rem;
  }
  p {
    margin: 0;
  }
  label {
    display: grid;
    gap: 0.2rem;
    font-size: 0.85rem;
    justify-items: start;
  }
  select,
  textarea {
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
    font-size: 0.85rem;
  }
  .buttons {
    display: flex;
    gap: 0.5rem;
    align-items: center;
  }
  .spacer {
    flex: 1;
  }
  .status {
    color: var(--muted);
    font-size: 0.9rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .muted {
    color: var(--muted);
    font-size: 0.9rem;
  }
</style>
