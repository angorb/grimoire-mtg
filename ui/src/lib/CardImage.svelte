<script module lang="ts">
  // One observer for every card image: images more than about a screen
  // away are dropped, so a long scroll doesn't keep every decoded picture in
  // memory (NFR-03). They come back from the disk cache when scrolled near.
  // Dropping waits a moment: while the window is resized, rows near the edge
  // move in and out on every frame, and each swap would reload the image.
  const DROP_DELAY_MS = 1000;
  const watchers = new WeakMap<Element, (near: boolean) => void>();
  let observer: IntersectionObserver | null = null;

  function watch(el: Element, onchange: (near: boolean) => void): () => void {
    observer ??= new IntersectionObserver(
      (entries) => {
        for (const e of entries) watchers.get(e.target)?.(e.isIntersecting);
      },
      { rootMargin: "600px 0px" },
    );
    watchers.set(el, onchange);
    observer.observe(el);
    return () => {
      watchers.delete(el);
      observer?.unobserve(el);
    };
  }
</script>

<script lang="ts">
  import { cardImageUrl, type CardLike, type ImageSize } from "./images";
  import ManaCost from "./ManaCost.svelte";
  import SymbolText from "./SymbolText.svelte";

  // A card image with a text placeholder (name, cost, type, text) shown until
  // the image loads, and kept when it cannot load: offline, or no image
  // (NET-05). The image itself is shown unaltered (IMG-08).
  let {
    card,
    size = "normal",
    face = 0,
  }: { card: CardLike; size?: ImageSize; face?: number } = $props();

  let loaded = $state(false);
  let failed = $state(false);
  let near = $state(false);
  let box = $state<HTMLElement | null>(null);

  $effect(() => {
    if (!box) return;
    let drop: ReturnType<typeof setTimeout> | undefined;
    const unwatch = watch(box, (n) => {
      clearTimeout(drop);
      if (n) {
        near = true;
        return;
      }
      drop = setTimeout(() => {
        near = false;
        loaded = false;
      }, DROP_DELAY_MS);
    });
    return () => {
      clearTimeout(drop);
      unwatch();
    };
  });
  const src = $derived(card.image_faces > face ? cardImageUrl(card.printing_id, size, face) : null);
  $effect(() => {
    // Reset when the card or face changes.
    void src;
    loaded = false;
    failed = false;
  });
</script>

<div class={["card", { loaded }]} bind:this={box}>
  <!-- Only near the screen: in a long list, hundreds of hidden placeholders
       and their symbol images would be laid out again on every resize. -->
  {#if near && !loaded}
    <div class="placeholder" aria-hidden={src && !failed ? "true" : undefined}>
      <div class="head">
        <span class="name">{card.name}</span>
        <ManaCost cost={card.mana_cost} size="0.9em" />
      </div>
      <div class="type">{card.type_line}</div>
      {#if card.oracle_text}
        <div class="text"><SymbolText text={card.oracle_text} /></div>
      {/if}
      {#if card.power != null && card.toughness != null}
        <div class="pt">{card.power}/{card.toughness}</div>
      {:else if card.loyalty != null}
        <div class="pt">{card.loyalty}</div>
      {/if}
    </div>
  {/if}
  {#if src && !failed && near}
    <img
      {src}
      alt={card.name}
      loading="lazy"
      decoding="async"
      onload={() => (loaded = true)}
      onerror={() => (failed = true)}
    />
  {/if}
</div>

<style>
  .card {
    position: relative;
    aspect-ratio: 488 / 680;
    border-radius: 4.75% / 3.5%;
    overflow: hidden;
    background: var(--surface);
    border: 1px solid var(--border);
  }
  .card.loaded {
    border-color: transparent;
    background: transparent;
  }
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    display: block;
  }
  .card:not(.loaded) img {
    opacity: 0;
  }
  .placeholder {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    padding: 0.6rem;
    font-size: 0.75rem;
    line-height: 1.35;
    overflow: hidden;
  }
  .head {
    display: flex;
    justify-content: space-between;
    gap: 0.4rem;
    font-weight: 600;
  }
  .type {
    color: var(--muted);
    border-bottom: 1px solid var(--border);
    padding-bottom: 0.3rem;
  }
  .text {
    white-space: pre-line;
    overflow: hidden;
    flex: 1;
  }
  .pt {
    align-self: flex-end;
    font-weight: 600;
  }
</style>
