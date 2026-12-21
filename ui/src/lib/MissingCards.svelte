<script lang="ts">
  import type { MissingView_Serialize as MissingView } from "./bindings";
  import { collection, newItem, usd } from "./collection.svelte";
  import { shell } from "./shell.svelte";

  // Cards the deck still needs from the library (LIB-05).
  let { missing }: { missing: MissingView | null } = $props();

  let status = $state("");

  async function copy() {
    if (!missing) return;
    try {
      await navigator.clipboard.writeText(missing.text);
      status = "Copied to the clipboard.";
    } catch {
      status = "Copying failed. Select the list and copy it instead.";
    }
    shell.announce(status);
  }

  function addAll(kind: "real" | "proxy") {
    if (!missing) return;
    void collection.add(missing.cards.map((c) => ({ ...newItem(c, kind), quantity: c.missing })));
  }
</script>

<div class="missing">
  {#if !missing}
    <p class="muted">
      Add the cards you own in <button class="link" onclick={() => shell.go("library")}>
        Library
      </button> to see what this deck still needs.
    </p>
  {:else if missing.cards.length === 0}
    <p>✓ You have every card this deck needs (counting proxies).</p>
  {:else}
    <p class="summary">
      <strong>{missing.copies} {missing.copies === 1 ? "copy" : "copies"}</strong> missing · about
      <strong>{usd(missing.total_usd)}</strong>
      {#if missing.unpriced}
        <span class="muted">({missing.unpriced} without a price)</span>
      {/if}
    </p>
    <div class="buttons">
      <button class="primary" onclick={copy}>Copy as text</button>
      <button onclick={() => addAll("real")} title="After you've bought them">
        Add all to library
      </button>
      <button onclick={() => addAll("proxy")}>Add all as proxies</button>
      <span class="status" role="status">{status}</span>
    </div>
    <table>
      <thead>
        <tr>
          <th scope="col" class="num">Missing</th>
          <th scope="col">Card</th>
          <th scope="col" class="num">Each</th>
          <th scope="col" class="num">Total</th>
        </tr>
      </thead>
      <tbody>
        {#each missing.cards as c (c.oracle_id)}
          <tr>
            <td class="num">{c.missing}</td>
            <th scope="row">{c.name}</th>
            <td class="num">{usd(c.price_usd)}</td>
            <td class="num">{c.price_usd == null ? "—" : usd(c.price_usd * c.missing)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
    <p class="muted">
      Missing means more copies than your real cards and proxies together. Other decks can use the
      same cards: nothing is set aside.
    </p>
  {/if}
</div>

<style>
  .missing {
    display: grid;
    gap: 0.6rem;
  }
  .summary {
    margin: 0;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }
  .status {
    color: var(--muted);
    font-size: 0.9rem;
  }
  table {
    border-collapse: collapse;
    width: 100%;
  }
  th,
  td {
    text-align: left;
    padding: 0.2rem 0.4rem;
    border-bottom: 1px solid var(--border);
  }
  tbody th {
    font-weight: normal;
  }
  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--link, var(--accent));
    text-decoration: underline;
    font: inherit;
  }
</style>
