// Changing settings from outside the Settings screen (the command palette).

import { commands, type Settings_Serialize as Settings, type Theme } from "./bindings";
import { unwrap } from "./api";
import { deck } from "./deck.svelte";
import { guidance } from "./guidance.svelte";
import { shell } from "./shell.svelte";

export function applyTheme(theme: Theme) {
  if (theme === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
}

/** Applies a saved settings change everywhere it shows. */
export async function settingsChanged(settings: Settings) {
  applyTheme(settings.theme);
  if (guidance.level !== settings.guidance_level) {
    guidance.level = settings.guidance_level;
    await deck.refresh();
  }
}

export async function updateSettings(patch: Partial<Settings>): Promise<Settings> {
  const current = await unwrap(commands.getSettings());
  const saved = await unwrap(commands.saveSettings({ ...current, ...patch }));
  await settingsChanged(saved);
  shell.settingsVersion++;
  return saved;
}
