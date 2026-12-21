<script lang="ts">
  import groups from "./searchHelp.json";

  // Search syntax help under the search box (HELP-09). It isn't a dialog, so
  // you can keep typing with it open; clicking an example searches for it.
  let { onpick, onclose }: { onpick: (query: string) => void; onclose: () => void } = $props();
</script>

<section id="syntax-help" aria-label="Search syntax help">
  <header>
    <p>Click an example to try it. Clicking a filter also writes its syntax for you.</p>
    <button class="close" aria-label="Close syntax help" onclick={onclose}>×</button>
  </header>
  <div class="groups">
    {#each groups as g (g.title)}
      <section class="group">
        <h3>{g.title}</h3>
        <dl>
          {#each g.rows as r, i (i)}
            <dt><code>{r.keys}</code></dt>
            <dd>
              {r.what}
              <span class="examples">
                {#each r.examples as q (q)}
                  <button title="Search for {q}" onclick={() => onpick(q)}><code>{q}</code></button>
                {/each}
              </span>
            </dd>
          {/each}
        </dl>
      </section>
    {/each}
  </div>
</section>

<style>
  #syntax-help {
    margin-top: 0.5rem;
    padding: 0.6rem 0.9rem 0.75rem;
    max-height: 50vh;
    overflow-y: auto;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface);
    font-size: 0.9rem;
  }
  header {
    display: flex;
    align-items: start;
    justify-content: space-between;
    gap: 0.5rem;
    margin-bottom: 0.5rem;
  }
  p {
    margin: 0;
    color: var(--muted);
  }
  .close {
    border: none;
    background: none;
    font-size: 1.3rem;
    line-height: 1;
    padding: 0 0.25rem;
  }
  .groups {
    columns: 17rem;
    column-gap: 2rem;
  }
  .group {
    break-inside: avoid;
    margin-bottom: 0.9rem;
  }
  h3 {
    margin: 0 0 0.3rem;
    font-size: 0.8rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }
  dl {
    display: grid;
    grid-template-columns: 5.5rem minmax(0, 1fr);
    gap: 0.35rem 0.75rem;
    margin: 0;
  }
  dt {
    font-weight: 600;
  }
  dd {
    margin: 0;
  }
  code {
    word-break: normal;
    overflow-wrap: anywhere;
  }
  .examples {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
    margin-top: 0.15rem;
  }
  .examples button {
    padding: 0 0.4rem;
    font-size: 0.85rem;
  }
</style>
