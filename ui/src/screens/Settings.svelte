<script lang="ts">
  import { onMount } from "svelte";
  import {
    commands,
    type AppError,
    type AppInfo,
    type Folder,
    type Settings_Serialize as Settings,
  } from "../lib/bindings";
  import { describeError, unwrap } from "../lib/api";
  import ErrorBanner from "../lib/ErrorBanner.svelte";

  let { info, onchange }: { info: AppInfo; onchange?: (s: Settings) => void } = $props();
  let settings = $state<Settings | null>(null);
  let error = $state<AppError | null>(null);

  onMount(async () => {
    try {
      settings = await unwrap(commands.getSettings());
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

  async function openFolder(folder: Folder) {
    try {
      await unwrap(commands.openFolder(folder));
    } catch (e) {
      error = describeError(e);
    }
  }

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
  {/if}

  <h2>Storage</h2>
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
  label {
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
</style>
