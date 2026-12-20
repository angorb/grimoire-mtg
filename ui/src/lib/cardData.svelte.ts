// Shared card-data state: what is installed, the running download job and the
// update indicator (DATA-01, DATA-06, DATA-08).
import {
  commands,
  events,
  type AppError,
  type DataJobEvent_Serialize as DataJobEvent,
  type DataStatus_Serialize as DataStatus,
  type JobStep,
  type UpdateCheck_Serialize as UpdateCheck,
} from "./bindings";
import { describeError, unwrap } from "./api";

export type JobState =
  | { kind: "idle" }
  | {
      kind: "running";
      step: JobStep;
      done: number | null;
      total: number | null;
      records: number | null;
    }
  | { kind: "cancelled" }
  | { kind: "failed"; error: AppError };

/** Rough share of total time per step, for one overall progress bar. */
const STEP_WEIGHTS: Record<JobStep, [start: number, span: number]> = {
  fetching_index: [0, 0.01],
  downloading_cards: [0.01, 0.6],
  downloading_rulings: [0.61, 0.05],
  fetching_sets: [0.66, 0.01],
  loading_sets: [0.67, 0.01],
  loading_cards: [0.68, 0.24],
  loading_rulings: [0.92, 0.02],
  indexing: [0.94, 0.05],
  finishing: [0.99, 0.01],
};

export const STEP_LABELS: Record<JobStep, string> = {
  fetching_index: "Asking Scryfall for the latest files",
  downloading_cards: "Downloading cards",
  downloading_rulings: "Downloading rulings",
  fetching_sets: "Downloading sets and symbols",
  loading_sets: "Building the card database",
  loading_cards: "Building the card database",
  loading_rulings: "Building the card database",
  indexing: "Indexing for search",
  finishing: "Finishing up",
};

class CardData {
  status = $state<DataStatus | null>(null);
  job = $state<JobState>({ kind: "idle" });
  error = $state<AppError | null>(null);
  checking = $state(false);

  get installed() {
    return this.status?.installed ?? null;
  }

  get updateAvailable(): boolean {
    return this.status?.last_check?.status.kind === "available";
  }

  get running(): boolean {
    return this.job.kind === "running";
  }

  /** 0..1 across all steps. */
  get fraction(): number {
    if (this.job.kind !== "running") return 0;
    const [start, span] = STEP_WEIGHTS[this.job.step];
    const { done, total } = this.job;
    const within = done != null && total ? Math.min(done / total, 1) : 0;
    return start + span * within;
  }

  async init() {
    await events.dataJobEvent.listen((e) => this.onJobEvent(e.payload));
    await events.updateStatusEvent.listen((e) => this.onCheck(e.payload.check));
    await this.refresh();
    if (this.status?.job_running) {
      this.job = {
        kind: "running",
        step: "fetching_index",
        done: null,
        total: null,
        records: null,
      };
    }
  }

  async refresh() {
    try {
      this.status = await commands.dataStatus();
    } catch (e) {
      this.error = describeError(e);
    }
  }

  async start() {
    this.job = { kind: "running", step: "fetching_index", done: null, total: null, records: null };
    await commands.startDataJob();
  }

  async cancel() {
    await commands.cancelDataJob();
  }

  async checkNow() {
    this.checking = true;
    this.error = null;
    try {
      this.onCheck(await unwrap(commands.checkForUpdates()));
    } catch (e) {
      this.error = describeError(e);
    } finally {
      this.checking = false;
    }
  }

  private onCheck(check: UpdateCheck) {
    if (this.status) this.status = { ...this.status, last_check: check };
  }

  private onJobEvent(e: DataJobEvent) {
    switch (e.kind) {
      case "progress":
        this.job = {
          kind: "running",
          step: e.step,
          done: e.done,
          total: e.total,
          records: e.records,
        };
        break;
      case "finished":
        this.job = { kind: "idle" };
        void this.refresh();
        break;
      case "cancelled":
        this.job = { kind: "cancelled" };
        break;
      case "failed":
        this.job = { kind: "failed", error: e.error };
        break;
    }
  }
}

export const cardData = new CardData();
