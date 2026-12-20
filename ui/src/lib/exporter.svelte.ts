// Which deck the export dialog is showing (IO-01..07).

class Exporter {
  deck = $state<{ id: number; name: string } | null>(null);

  show(id: number, name: string) {
    this.deck = { id, name };
  }

  close() {
    this.deck = null;
  }
}

export const exporter = new Exporter();
