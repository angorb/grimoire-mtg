<script lang="ts">
  import { importer } from "../lib/importer.svelte";
  import { onMount } from "svelte";
  import { commands, type DeckFormat, type DeckInfo, type FolderInfo } from "../lib/bindings";
  import { unwrap } from "../lib/api";
  import ErrorBanner from "../lib/ErrorBanner.svelte";
  import { formatDateTime } from "../lib/format";
  import { library } from "../lib/deck.svelte";
  import { ask } from "../lib/ask.svelte";
  import { shell } from "../lib/shell.svelte";
  import { tick } from "svelte";

  // The deck library (DECK-01): folders, decks, trash.
  let { onopen }: { onopen: (id: number) => void } = $props();

  /** "all", "trash", or a folder id. */
  let place = $state<"all" | "trash" | number>("all");
  let creating = $state(false);
  let nameInput = $state<HTMLInputElement | null>(null);

  // "New deck" from the keyboard or the palette shows the form, focused.
  $effect(() => {
    if (!shell.newDeck) return;
    shell.newDeck = false;
    creating = true;
    void tick().then(() => nameInput?.focus());
  });
  let newName = $state("");
  let newFormat = $state<DeckFormat>("commander");
  let filter = $state("");

  onMount(() => void library.refresh());

  const inTrash = $derived(library.decks.filter((d) => d.trashed));

  /** Folders as an indented list (depth-first). */
  const tree = $derived.by(() => {
    const out: { folder: FolderInfo; depth: number }[] = [];
    const walk = (parent: number | null, depth: number) => {
      for (const f of library.folders.filter((x) => x.parent_id === parent)) {
        out.push({ folder: f, depth });
        walk(f.id, depth + 1);
      }
    };
    walk(null, 0);
    return out;
  });

  /** Ids of a folder and everything inside it. */
  function within(id: number): number[] {
    const ids = [id];
    for (let i = 0; i < ids.length; i++) {
      for (const f of library.folders) if (f.parent_id === ids[i]) ids.push(f.id);
    }
    return ids;
  }

  const shown = $derived.by(() => {
    let list: DeckInfo[];
    if (place === "trash") list = inTrash;
    else if (place === "all") list = library.decks.filter((d) => !d.trashed);
    else {
      const ids = within(place);
      list = library.decks.filter(
        (d) => !d.trashed && d.folder_id != null && ids.includes(d.folder_id),
      );
    }
    const q = filter.trim().toLowerCase();
    if (q)
      list = list.filter(
        (d) =>
          d.name.toLowerCase().includes(q) || d.commanders.some((c) => c.toLowerCase().includes(q)),
      );
    return list;
  });

  const currentFolder = $derived(
    typeof place === "number" ? library.folders.find((f) => f.id === place) : undefined,
  );

  async function createDeck(e: SubmitEvent) {
    e.preventDefault();
    const name = newName.trim() || "New deck";
    const id = await library.act(() =>
      unwrap(commands.createDeck(name, newFormat, typeof place === "number" ? place : null)),
    );
    if (id != null) {
      creating = false;
      newName = "";
      onopen(id);
    }
  }

  async function newFolder() {
    const name = await ask.prompt("Name the new folder", "", "Create");
    if (!name) return;
    const id = await library.act(() =>
      unwrap(commands.createFolder(name, typeof place === "number" ? place : null)),
    );
    if (id != null) place = id;
  }

  async function renameFolder(f: FolderInfo) {
    const name = await ask.prompt("Rename the folder", f.name, "Rename");
    if (name) await library.act(() => unwrap(commands.renameFolder(f.id, name)));
  }

  async function deleteFolder(f: FolderInfo) {
    if (!(await ask.confirm(`Delete the folder "${f.name}"? Its decks move up a level.`, "Delete")))
      return;
    await library.act(() => unwrap(commands.deleteFolder(f.id)));
    place = f.parent_id ?? "all";
  }

  async function emptyTrash() {
    const n = inTrash.length;
    const what = `${n} ${n === 1 ? "deck" : "decks"}`;
    if (!(await ask.confirm(`Delete ${what} for good? This can't be undone.`, "Delete"))) return;
    await library.act(() => unwrap(commands.emptyTrash()));
  }

  async function purge(d: DeckInfo) {
    if (!(await ask.confirm(`Delete "${d.name}" for good? This can't be undone.`, "Delete")))
      return;
    await library.act(() => unwrap(commands.purgeDeck(d.id)));
  }

  function folderName(id: number | null): string {
    return library.folders.find((f) => f.id === id)?.name ?? "";
  }
</script>

<div class="library">
  <aside aria-label="Folders">
    <button
      class="primary new"
      onclick={async () => {
        creating = true;
        await tick();
        nameInput?.focus();
      }}
    >
      New deck
    </button>
    <button class="new" onclick={() => importer.start()}>Import a list…</button>
    <ul>
      <li>
        <button aria-current={place === "all" ? "true" : undefined} onclick={() => (place = "all")}>
          All decks
        </button>
      </li>
      {#each tree as { folder, depth } (folder.id)}
        <li style:padding-left="{depth * 0.9}rem">
          <button
            aria-current={place === folder.id ? "true" : undefined}
            onclick={() => (place = folder.id)}
          >
            📁 {folder.name}
          </button>
        </li>
      {/each}
      <li>
        <button
          aria-current={place === "trash" ? "true" : undefined}
          onclick={() => (place = "trash")}
        >
          Trash{inTrash.length ? ` (${inTrash.length})` : ""}
        </button>
      </li>
    </ul>
    <button class="link-button" onclick={newFolder}>New folder</button>
  </aside>

  <section aria-label="Decks">
    {#if library.error}
      <ErrorBanner error={library.error} />
    {/if}

    <div class="head">
      <h1>
        {place === "trash" ? "Trash" : place === "all" ? "Decks" : (currentFolder?.name ?? "")}
      </h1>
      {#if currentFolder}
        <button onclick={() => renameFolder(currentFolder!)}>Rename folder</button>
        <button onclick={() => deleteFolder(currentFolder!)}>Delete folder</button>
      {/if}
      {#if place === "trash" && inTrash.length}
        <button onclick={emptyTrash}>Empty trash</button>
      {/if}
      <input
        class="filter"
        type="search"
        placeholder="Find a deck or commander"
        aria-label="Find a deck"
        bind:value={filter}
      />
    </div>

    {#if creating}
      <form class="create" onsubmit={createDeck}>
        <label>
          Name
          <input bind:this={nameInput} bind:value={newName} placeholder="New deck" />
        </label>
        <label>
          Format
          <select bind:value={newFormat}>
            {#each library.formats as f (f.format)}
              <option value={f.format}>{f.label} ({f.size})</option>
            {/each}
          </select>
        </label>
        <button class="primary" type="submit">Create</button>
        <button type="button" onclick={() => (creating = false)}>Cancel</button>
      </form>
    {/if}

    {#if library.loaded && shown.length === 0}
      <div class="empty">
        {#if place === "trash"}
          <p>The trash is empty.</p>
        {:else if filter}
          <p>No decks match "{filter}".</p>
        {:else}
          <p>No decks here yet.</p>
          <p class="muted">
            Create one, pick a format and a commander or theme, then add cards from search.
          </p>
          <button class="primary" onclick={() => (creating = true)}>New deck</button>
        {/if}
      </div>
    {/if}

    <ul class="decks">
      {#each shown as d (d.id)}
        <li class="deck">
          {#if d.trashed}
            <div class="info">
              <strong>{d.name}</strong>
              <span class="muted">{library.formatLabel(d.format)} · {d.cards} cards</span>
            </div>
            <div class="actions">
              <button onclick={() => library.act(() => unwrap(commands.restoreDeck(d.id)))}>
                Restore
              </button>
              <button onclick={() => purge(d)}>Delete for good</button>
            </div>
          {:else}
            <button class="info open" onclick={() => onopen(d.id)}>
              <strong>{d.name}</strong>
              <span class="muted">
                {library.formatLabel(d.format)} · {d.cards}
                {d.cards === 1 ? "card" : "cards"}{d.commanders.length
                  ? ` · ${d.commanders.join(" & ")}`
                  : ""}
              </span>
              <span class="muted small">
                Edited {formatDateTime(d.updated_at)}{d.folder_id != null && place === "all"
                  ? ` · ${folderName(d.folder_id)}`
                  : ""}
              </span>
            </button>
            <div class="actions">
              <label class="move">
                <span class="visually-hidden">Move {d.name} to folder</span>
                <select
                  value={d.folder_id ?? ""}
                  onchange={(e) => {
                    const v = e.currentTarget.value;
                    void library.act(() =>
                      unwrap(commands.moveDeck(d.id, v === "" ? null : Number(v))),
                    );
                  }}
                >
                  <option value="">No folder</option>
                  {#each tree as { folder, depth } (folder.id)}
                    <option value={folder.id}>{" ".repeat(depth * 2)}{folder.name}</option>
                  {/each}
                </select>
              </label>
              <button onclick={() => library.act(() => unwrap(commands.duplicateDeck(d.id)))}>
                Duplicate
              </button>
              <button onclick={() => library.act(() => unwrap(commands.trashDeck(d.id)))}>
                Move to trash
              </button>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  </section>
</div>

<style>
  .library {
    display: grid;
    grid-template-columns: 13rem 1fr;
    gap: 1.5rem;
    align-items: start;
  }
  aside ul {
    list-style: none;
    padding: 0;
    margin: 0.75rem 0;
    display: grid;
    gap: 0.1rem;
  }
  aside li button {
    width: 100%;
    text-align: left;
    border-color: transparent;
    background: transparent;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  aside li button[aria-current="true"] {
    background: var(--surface);
    border-color: var(--border);
    font-weight: 600;
  }
  .new {
    width: 100%;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    margin-bottom: 0.75rem;
  }
  h1 {
    margin: 0;
    font-size: 1.4rem;
    flex: 1;
  }
  .filter {
    font: inherit;
    padding: 0.3rem 0.6rem;
    border: 1px solid var(--control-border);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text);
    min-width: 14rem;
  }
  .create {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: 0.75rem;
    padding: 0.75rem;
    margin-bottom: 1rem;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface);
  }
  .create label {
    display: grid;
    gap: 0.2rem;
    font-size: 0.9rem;
  }
  .create input {
    font: inherit;
    padding: 0.3rem 0.5rem;
    border: 1px solid var(--control-border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--text);
  }
  .decks {
    list-style: none;
    padding: 0;
    margin: 0;
    display: grid;
    gap: 0.5rem;
  }
  .deck {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0.6rem 0.75rem;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface);
  }
  .info {
    flex: 1;
    display: grid;
    gap: 0.1rem;
    text-align: left;
    min-width: 0;
  }
  .info.open {
    border: none;
    background: none;
    padding: 0;
  }
  .info.open:hover strong {
    text-decoration: underline;
  }
  .actions {
    display: flex;
    gap: 0.4rem;
    align-items: center;
  }
  .muted {
    color: var(--muted);
  }
  .small {
    font-size: 0.85rem;
  }
  .empty {
    padding: 2rem 0;
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
</style>
