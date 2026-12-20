// In-app confirm and text prompts (the webview's window.confirm/prompt are not
// reliable on every platform). Rendered by <AskDialog /> in App.svelte.

type Pending = {
  kind: "confirm" | "prompt";
  message: string;
  confirmLabel: string;
  value: string;
  resolve: (value: string | null) => void;
};

class Ask {
  pending = $state<Pending | null>(null);

  #open(p: Omit<Pending, "resolve">): Promise<string | null> {
    this.pending?.resolve(null);
    return new Promise((resolve) => {
      this.pending = { ...p, resolve };
    });
  }

  /** Resolves true when the user confirms. */
  async confirm(message: string, confirmLabel = "OK"): Promise<boolean> {
    return (await this.#open({ kind: "confirm", message, confirmLabel, value: "" })) != null;
  }

  /** Resolves the trimmed text, or null when canceled or empty. */
  async prompt(message: string, value = "", confirmLabel = "OK"): Promise<string | null> {
    const v = await this.#open({ kind: "prompt", message, confirmLabel, value });
    return v?.trim() ? v.trim() : null;
  }

  answer(value: string | null) {
    const p = this.pending;
    this.pending = null;
    p?.resolve(value);
  }
}

export const ask = new Ask();
