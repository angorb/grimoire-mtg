<script lang="ts">
  import type { Screen } from "./shell.svelte";

  // Icons for the main navigation. Decoration: the label carries the meaning.
  let { screen }: { screen: Screen | "shortcuts" } = $props();
</script>

<svg viewBox="0 0 24 24" aria-hidden="true">
  {#if screen === "search"}
    <circle cx="10.5" cy="10.5" r="6.5" />
    <path d="M15.5 15.5 21 21" />
  {:else if screen === "decks"}
    <rect x="3.5" y="7" width="11" height="14" rx="2" />
    <path d="M8 3.5h10.5a2 2 0 0 1 2 2V17" />
  {:else if screen === "library"}
    <path d="M4 4v16M8.5 4v16M13 4v16M16.5 4.5 20.5 20M2.5 20h19" />
  {:else if screen === "glossary"}
    <path d="M12 6.5C10 5 7 4.5 3 4.5v14c4 0 7 .5 9 2 2-1.5 5-2 9-2v-14c-4 0-7 .5-9 2Zm0 0v14" />
  {:else if screen === "home"}
    <ellipse cx="12" cy="5.5" rx="8" ry="2.75" />
    <path
      d="M4 5.5v13c0 1.5 3.6 2.75 8 2.75s8-1.25 8-2.75v-13M4 12c0 1.5 3.6 2.75 8 2.75S20 13.5 20 12"
    />
  {:else if screen === "settings"}
    <path d="M3 7h9M18 7h3M3 17h3M12 17h9" />
    <circle cx="15" cy="7" r="3" />
    <circle cx="9" cy="17" r="3" />
  {:else if screen === "shortcuts"}
    <rect x="2.5" y="6" width="19" height="12" rx="2" />
    <path d="M6.5 10v.01M10 10v.01M14 10v.01M17.5 10v.01M8 14h8" />
  {:else}
    <circle cx="12" cy="12" r="9" />
    <path d="M12 11v5.5M12 7.5v.01" />
  {/if}
</svg>

<style>
  svg {
    flex: none;
    width: 1.15rem;
    height: 1.15rem;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.75;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
