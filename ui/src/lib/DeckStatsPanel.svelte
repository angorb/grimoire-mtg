<script lang="ts">
  import type { DeckStats, PrimaryType } from "./bindings";
  import { formatDate } from "./format";
  import ManaCost from "./ManaCost.svelte";

  // Stats panel (DECK-08): curve, pips vs. sources, types, tags, price.
  let { stats, pricesAsOf }: { stats: DeckStats; pricesAsOf: string | null } = $props();

  const TYPE_LABELS: Record<PrimaryType, string> = {
    creature: "Creatures",
    planeswalker: "Planeswalkers",
    battle: "Battles",
    instant: "Instants",
    sorcery: "Sorceries",
    artifact: "Artifacts",
    enchantment: "Enchantments",
    land: "Lands",
    other: "Other",
  };

  const peak = $derived(Math.max(1, ...stats.curve.map((b) => b.creatures + b.others)));
  /** The curve read out in words, since the bars are only a picture (NFR-05). */
  const curveLabel = $derived(
    "Mana curve of nonland cards: " +
      stats.curve
        .map(
          (b) =>
            `${b.mana_value}${b.mana_value === 7 ? " or more" : ""} mana: ${b.creatures + b.others}` +
            (b.creatures + b.others ? ` (${b.creatures} creatures, ${b.others} other)` : ""),
        )
        .join("; "),
  );
  const usedColors = $derived(
    stats.colors.filter((c) => c.pips > 0 || c.land_sources > 0 || c.other_sources > 0),
  );
</script>

<section class="stats" aria-label="Deck stats">
  <div class="numbers">
    <div><strong>{stats.cards}</strong><span>cards</span></div>
    <div><strong>{stats.lands}</strong><span>lands</span></div>
    <div>
      <strong>{(stats.average_mana_value ?? 0).toFixed(2)}</strong><span>avg. mana value</span>
    </div>
    <div>
      <strong>${(stats.price_usd ?? 0).toFixed(2)}</strong>
      <span>
        est. price{#if pricesAsOf}, {formatDate(pricesAsOf)}{/if}{#if stats.unpriced}
          · {stats.unpriced} without a price{/if}
      </span>
    </div>
  </div>

  <h3>Mana curve</h3>
  <div class="curve" role="img" aria-label={curveLabel}>
    {#each stats.curve as b (b.mana_value)}
      <div
        class="col"
        title="{b.creatures} creatures and {b.others} other at {b.mana_value}{b.mana_value === 7
          ? '+'
          : ''} mana"
      >
        <span class="count">{b.creatures + b.others || ""}</span>
        <div class="bar" style:height="{((b.creatures + b.others) / peak) * 100}%">
          <div class="others" style:flex={b.others}></div>
          <div class="creatures" style:flex={b.creatures}></div>
        </div>
        <span class="mv">{b.mana_value}{b.mana_value === 7 ? "+" : ""}</span>
      </div>
    {/each}
  </div>
  <p class="legend">
    <span class="swatch creatures"></span> Creatures <span class="swatch others"></span> Other spells
  </p>

  {#if usedColors.length}
    <h3>Colors: pips needed vs. sources</h3>
    <table>
      <thead>
        <tr><th></th><th>Pips</th><th>Lands</th><th>Other</th></tr>
      </thead>
      <tbody>
        {#each usedColors as c (c.color)}
          <tr>
            <th scope="row"><ManaCost cost={`{${c.color}}`} /></th>
            <td>{c.pips}</td>
            <td>{c.land_sources}</td>
            <td>{c.other_sources}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}

  <h3>Types</h3>
  <ul class="pairs">
    {#each stats.types as t (t.kind)}
      <li><span>{TYPE_LABELS[t.kind]}</span><span>{t.count}</span></li>
    {/each}
  </ul>

  {#if stats.tags.length}
    <h3>Categories</h3>
    <ul class="pairs">
      {#each stats.tags as t (t.tag)}
        <li><span>{t.tag}</span><span>{t.count}</span></li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .stats {
    display: grid;
    gap: 0.4rem;
  }
  h3 {
    margin: 0.6rem 0 0.1rem;
    font-size: 0.8rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }
  .numbers {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 0.5rem;
  }
  .numbers div {
    display: grid;
  }
  .numbers strong {
    font-size: 1.2rem;
    font-variant-numeric: tabular-nums;
  }
  .numbers span {
    color: var(--muted);
    font-size: 0.8rem;
  }
  .curve {
    display: grid;
    grid-template-columns: repeat(8, 1fr);
    gap: 0.3rem;
    height: 7rem;
    align-items: end;
  }
  .col {
    display: grid;
    grid-template-rows: auto 1fr auto;
    height: 100%;
    text-align: center;
    font-size: 0.75rem;
  }
  .bar {
    align-self: end;
    display: flex;
    flex-direction: column;
    border-radius: 3px 3px 0 0;
    overflow: hidden;
    min-height: 1px;
  }
  .creatures {
    background: var(--accent);
  }
  /* Other spells are striped as well as lighter, so the split doesn't rely on color. */
  .others {
    background: repeating-linear-gradient(
      135deg,
      color-mix(in srgb, var(--accent) 55%, var(--surface)) 0 3px,
      color-mix(in srgb, var(--accent) 25%, var(--surface)) 3px 6px
    );
  }
  .mv {
    color: var(--muted);
  }
  .legend {
    margin: 0;
    font-size: 0.75rem;
    color: var(--muted);
  }
  .swatch {
    display: inline-block;
    width: 0.7rem;
    height: 0.7rem;
    border-radius: 2px;
    vertical-align: -0.05rem;
    margin-left: 0.4rem;
  }
  table {
    border-collapse: collapse;
    font-variant-numeric: tabular-nums;
  }
  th,
  td {
    padding: 0.1rem 0.6rem 0.1rem 0;
    text-align: right;
  }
  thead th {
    font-weight: normal;
    color: var(--muted);
    font-size: 0.8rem;
  }
  tbody th {
    text-align: left;
  }
  .pairs {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.05rem;
  }
  .pairs li {
    display: flex;
    justify-content: space-between;
    font-variant-numeric: tabular-nums;
  }
</style>
