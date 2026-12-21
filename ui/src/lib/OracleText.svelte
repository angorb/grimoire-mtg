<script lang="ts">
  import { onMount } from "svelte";
  import { guidance } from "./guidance.svelte";
  import { textWords } from "./symbols";
  import SymbolText from "./SymbolText.svelte";

  // Oracle text with glossary terms marked (HELP-04). Hover or focus a term
  // to see its definition; screen readers get it as the term's description.
  // At guidance level Off nothing is marked. Symbols show as icons that read
  // as words, in the text and in definitions (NFR-05).
  let { text }: { text: string } = $props();

  const uid = $props.id();

  onMount(() => void guidance.load());

  const parts = $derived.by(() => {
    const out: { text: string; def: string | null }[] = [];
    let at = 0;
    for (const m of guidance.matches(text)) {
      if (m.start > at) out.push({ text: text.slice(at, m.start), def: null });
      out.push({ text: text.slice(m.start, m.end), def: m.entry.text });
      at = m.end;
    }
    if (at < text.length) out.push({ text: text.slice(at), def: null });
    return out;
  });
</script>

<!-- No whitespace between tags: the text is shown with white-space: pre-line. -->
<!-- prettier-ignore -->
<span class="oracle-text">{#each parts as p, i (i)}{#if p.def}<button type="button" class="term" aria-label={textWords(p.text)} aria-describedby="{uid}-{i}"><SymbolText text={p.text} /><span class="tip" role="tooltip" id="{uid}-{i}"><SymbolText text={p.def} /></span></button>{:else}<SymbolText text={p.text} />{/if}{/each}</span>

<style>
  .oracle-text {
    white-space: pre-line;
  }
  .term {
    all: unset;
    position: relative;
    text-decoration: underline dotted;
    text-underline-offset: 0.2em;
    cursor: help;
  }
  .term:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
    border-radius: 2px;
  }
  .tip {
    display: none;
    position: absolute;
    left: 0;
    top: calc(100% + 0.3rem);
    z-index: 20;
    width: max-content;
    max-width: 18rem;
    padding: 0.4rem 0.55rem;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text);
    box-shadow: 0 4px 14px rgb(0 0 0 / 0.18);
    font-size: 0.85rem;
    font-weight: normal;
    font-style: normal;
    line-height: 1.35;
    white-space: normal;
    text-decoration: none;
  }
  .term:hover .tip,
  .term:focus .tip {
    display: block;
  }
</style>
