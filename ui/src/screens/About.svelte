<script lang="ts">
  import { commands, type AppInfo, type ExternalLink } from "../lib/bindings";
  import { describeError, unwrap } from "../lib/api";
  import ErrorBanner from "../lib/ErrorBanner.svelte";
  import type { AppError } from "../lib/bindings";

  let { info }: { info: AppInfo } = $props();
  let error = $state<AppError | null>(null);

  async function open(link: ExternalLink) {
    try {
      await unwrap(commands.openLink(link));
    } catch (e) {
      error = describeError(e);
    }
  }
</script>

<section aria-labelledby="about-title">
  <h1 id="about-title">About {info.name}</h1>
  <p class="version">Version {info.version}</p>

  <p>
    {info.name} is a free, open-source deck builder for Magic: The Gathering, licensed MIT OR Apache-2.0.
    <button class="link-button" onclick={() => open("project")}>Source code</button>
  </p>

  <h2>Fan Content</h2>
  <p>
    {info.name} is unofficial Fan Content permitted under the
    <button class="link-button" onclick={() => open("fan_content_policy")}>
      Fan Content Policy
    </button>. Not approved/endorsed by Wizards. Portions of the materials used are property of
    Wizards of the Coast. ©Wizards of the Coast LLC.
  </p>

  <h2>Card data</h2>
  <p>
    Card data and images are provided by
    <button class="link-button" onclick={() => open("scryfall")}>Scryfall</button>. {info.name} is not
    produced by, endorsed by, supported by, or affiliated with Scryfall. All Scryfall data in {info.name}
    is free to use; none of it is behind a paywall.
  </p>

  {#if error}
    <ErrorBanner {error} ondismiss={() => (error = null)} />
  {/if}
</section>

<style>
  section {
    max-width: 44rem;
  }
  .version {
    color: var(--muted);
    margin-top: -0.5rem;
  }
  h2 {
    font-size: 1.05rem;
    margin-top: 1.5rem;
  }
</style>
