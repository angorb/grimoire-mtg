<script lang="ts">
  import { onMount } from "svelte";
  import {
    commands,
    type AppError,
    type AppInfo,
    type Folder,
    type ImageCacheUsage,
    type Settings_Serialize as Settings,
  } from "../lib/bindings";
  import { describeError, unwrap } from "../lib/api";
  import ErrorBanner from "../lib/ErrorBanner.svelte";
  import { cardData } from "../lib/cardData.svelte";
  import { formatBytes, formatCount, formatDate, formatDateTime } from "../lib/format";
  import { deck } from "../lib/deck.svelte";
  import { shell } from "../lib/shell.svelte";

  let { info, onchange }: { info: AppInfo; onchange?: (s: Settings) => void } = $props();
  let settings = $state<Settings | null>(null);
  let error = $state<AppError | null>(null);
  let imageUsage = $state<ImageCacheUsage | null>(null);

  const CACHE_CAPS_MB = [512, 1024, 2048, 4096, 8192];

  // Reload when the command palette changes a setting.
  $effect(() => {
    if (shell.settingsVersion === 0) return;
    void unwrap(commands.getSettings()).then((s) => (settings = s));
  });

  onMount(async () => {
    try {
      settings = await unwrap(commands.getSettings());
      imageUsage = await unwrap(commands.imageCacheUsage());
    } catch (e) {
      error = describeError(e);
    }
  });

  async function save() {
    if (!settings) return;
    try {
      settings = await unwrap(commands.saveSettings($state.snapshot(settings)));
      onchange?.(settings);
    } catch (e) {
      error = describeError(e);
    }
  }

  async function saveCap() {
    await save();
    try {
      imageUsage = await unwrap(commands.imageCacheUsage());
    } catch (e) {
      error = describeError(e);
    }
  }

  let hintsReset = $state<string | null>(null);

  async function resetHints() {
    try {
      const n = await unwrap(commands.resetHints());
      hintsReset =
        n === 0 ? "No hints were dismissed." : `${n} ${n === 1 ? "hint is" : "hints are"} back.`;
      await deck.refresh();
    } catch (e) {
      error = describeError(e);
    }
  }

  async function clearImages() {
    try {
      imageUsage = await unwrap(commands.clearImageCache());
    } catch (e) {
      error = describeError(e);
    }
  }

  async function openFolder(folder: Folder) {
    try {
      await unwrap(commands.openFolder(folder));
    } catch (e) {
      error = describeError(e);
    }
  }

  const installed = $derived(cardData.installed);
  const provenance = $derived(installed?.provenance ?? null);
  const lastCheck = $derived(cardData.status?.last_check ?? null);

  const statusText = $derived.by(() => {
    const st = lastCheck?.status;
    if (!st) return "Not checked yet";
    if (st.kind === "up_to_date") return "Up to date";
    if (st.kind === "not_installed") return "No card data installed";
    const size = st.download_size ? ` (${formatBytes(st.download_size)})` : "";
    return `Update available from ${formatDate(st.updated_at)}${size}`;
  });

  const folders: { id: Folder; label: string; path: string }[] = $derived([
    { id: "data", label: "Data", path: info.paths.data_dir },
    { id: "cache", label: "Cache", path: info.paths.cache_dir },
    { id: "logs", label: "Logs", path: info.paths.log_dir },
  ]);
</script>

<section aria-labelledby="settings-title">
  <h1 id="settings-title">Settings</h1>

  {#if error}
    <ErrorBanner {error} ondismiss={() => (error = null)} />
  {/if}

  {#if settings}
    <h2>Appearance</h2>
    <label>
      Theme
      <select bind:value={settings.theme} onchange={save}>
        <option value="system">Match system</option>
        <option value="light">Light</option>
        <option value="dark">Dark</option>
      </select>
    </label>

    <h2>Guidance</h2>
    <label>
      Hints and keyword help
      <select bind:value={settings.guidance_level} onchange={save}>
        <option value="off">Off</option>
        <option value="light">Light: short hints</option>
        <option value="detailed">Detailed: hints with an explanation</option>
      </select>
    </label>
    <p class="muted">
      Hints appear in a deck's Stats tab; keyword definitions appear when you point at a term in
      rules text. Off hides both. Synergy reasons always show.
    </p>
    <div class="row">
      <button onclick={resetHints}>Reset hints</button>
      {#if hintsReset}<span class="muted" role="status">{hintsReset}</span>{/if}
    </div>
  {/if}

  <h2>Card data</h2>
  {#if installed && provenance}
    <dl>
      <dt>Source</dt>
      <dd>
        Scryfall {provenance.bulk_type.replace("_", " ")}, updated {formatDateTime(
          provenance.updated_at,
        )}
      </dd>
      <dt>Downloaded</dt>
      <dd>{formatDateTime(provenance.downloaded_at)}</dd>
      <dt>Contents</dt>
      <dd>
        {formatCount(provenance.card_count)} cards, {formatCount(provenance.printing_count)} printings,
        {formatCount(provenance.set_count)} sets, {formatCount(provenance.ruling_count)} rulings
      </dd>
    </dl>
  {:else}
    <p>No card data installed yet.</p>
  {/if}

  {#if settings}
    <label>
      When new card data is available
      <select bind:value={settings.update_policy} onchange={save}>
        <option value="notify">Let me know</option>
        <option value="automatic">Download it automatically</option>
        <option value="manual">Only when I check</option>
      </select>
    </label>
    {#if settings.update_policy !== "manual"}
      <label>
        Check
        <select bind:value={settings.update_frequency} onchange={save}>
          <option value="weekly">Weekly</option>
          <option value="daily">Daily</option>
        </select>
      </label>
    {/if}
  {/if}

  <div class="check" role="status">
    <span>
      {statusText}{lastCheck ? ` · checked ${formatDateTime(lastCheck.checked_at)}` : ""}
    </span>
    <button onclick={() => cardData.checkNow()} disabled={cardData.checking || cardData.running}>
      {cardData.checking ? "Checking…" : "Check now"}
    </button>
    {#if cardData.updateAvailable}
      <button class="primary" onclick={() => cardData.start()} disabled={cardData.running}>
        Update now
      </button>
    {/if}
  </div>
  {#if cardData.error}
    <ErrorBanner error={cardData.error} ondismiss={() => (cardData.error = null)} />
  {/if}

  <h2>Storage</h2>
  {#if settings}
    <label>
      Card image cache limit
      <select bind:value={settings.image_cache_cap_mb} onchange={saveCap}>
        {#each CACHE_CAPS_MB as mb (mb)}
          <option value={mb}>{formatBytes(mb * 1024 * 1024)}</option>
        {/each}
      </select>
    </label>
  {/if}
  {#if imageUsage}
    <div class="check">
      <span>
        Images use {formatBytes(imageUsage.bytes ?? 0)} ({formatCount(imageUsage.files ?? 0)} files).
        The oldest are removed when the limit is reached.
      </span>
      <button onclick={clearImages} disabled={imageUsage.files === 0}>Clear image cache</button>
    </div>
  {/if}
  <dl>
    {#each folders as folder (folder.id)}
      <dt>{folder.label}</dt>
      <dd>
        <code>{folder.path}</code>
        <button onclick={() => openFolder(folder.id)}>
          Open {folder.label.toLowerCase()} folder
        </button>
      </dd>
    {/each}
  </dl>
</section>

<style>
  section {
    max-width: 48rem;
  }
  h2 {
    font-size: 1.05rem;
    margin-top: 1.5rem;
  }
  .check {
    display: flex;
    gap: 0.75rem;
    align-items: center;
    margin-top: 0.75rem;
  }
  label {
    margin-top: 0.5rem;
    display: flex;
    gap: 0.75rem;
    align-items: center;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 0.5rem 1rem;
  }
  dt {
    font-weight: 600;
  }
  dd {
    margin: 0;
    display: flex;
    gap: 0.75rem;
    align-items: center;
    justify-content: space-between;
  }
  .muted {
    color: var(--muted);
    font-size: 0.9rem;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 0.6rem;
  }
</style>
