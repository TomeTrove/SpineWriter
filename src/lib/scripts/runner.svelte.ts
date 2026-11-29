import { api } from "../api";
import { notify, type ProgressHandle } from "../notify.svelte";
import { store } from "../state.svelte";
import type { FromWorker, RpcMethod, ToWorker } from "./protocol";

export interface LogLine {
  level: "info" | "error";
  text: string;
}

const LOG_LIMIT = 500;

/**
 * Runs one script at a time in a fresh worker. Its results are applied to the open book
 * as unsaved edits, so they can be reviewed and saved (or discarded) like any other edit.
 */
class Runner {
  /** Name of the running script, or null when idle. */
  current = $state<string | null>(null);
  dryRun = $state(false);
  log = $state<LogLine[]>([]);

  private worker: Worker | null = null;
  /** True while results are being written into the book; the run can no longer be cancelled. */
  applying = $state(false);
  private progress: ProgressHandle | null = null;
  private bookPath: string | null = null;
  /** Text the script read for each entry; used to spot edits made while it ran. */
  private seen = new Map<string, string>();

  get running(): boolean {
    return this.current !== null;
  }

  start(name: string, source: string, dryRun: boolean): void {
    if (this.running) {
      notify.info("A script is already running.");
      return;
    }
    const book = store.book;
    if (!book) {
      notify.warning("Open an EPUB before running a script.");
      return;
    }
    if (store.saving) {
      notify.warning("Wait for the save to finish before running a script.");
      return;
    }

    this.current = name;
    this.dryRun = dryRun;
    this.log = [];
    this.bookPath = book.path;
    this.seen.clear();
    this.logLine("info", `${dryRun ? "Dry run of" : "Running"} ${name} on ${store.title}`);
    this.progress = notify.progress(`Running ${name}…`, {
      actions: [{ label: "Cancel", run: () => this.cancel() }],
    });

    const worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
    this.worker = worker;
    worker.onmessage = (event: MessageEvent<FromWorker>) => void this.handle(worker, event.data);
    worker.onerror = (event: ErrorEvent) => this.fail(worker, event.message || "The script crashed.");

    const request: ToWorker = {
      type: "run",
      source,
      fileName: name,
      inputPath: book.path,
      opfPath: book.opf_path,
      entries: store.entries.map((entry) => entry.name),
      dryRun,
    };
    worker.postMessage(request);
  }

  /** Stops the script. Its worker is terminated, so even a script stuck in a loop stops. Nothing is applied. */
  cancel(): void {
    // Once the results are being applied, stopping would leave some files applied and others not.
    if (!this.running || this.applying) return;
    const name = this.current;
    this.logLine("info", "Cancelled.");
    this.progress?.close();
    this.finishRun();
    notify.info(`${name} was cancelled. Nothing was applied.`);
  }

  private async handle(worker: Worker, message: FromWorker): Promise<void> {
    if (worker !== this.worker) return;
    switch (message.type) {
      case "log":
        this.logLine("info", message.message);
        break;
      case "progress":
        this.progress?.update(message.fraction, `Running ${this.current}… ${message.message ?? ""}`.trim());
        break;
      case "rpc":
        await this.answer(worker, message.id, message.method, message.args);
        break;
      case "done":
        await this.apply(message.changes);
        break;
      case "error":
        this.fail(worker, message.message);
        break;
    }
  }

  private async answer(worker: Worker, id: number, method: RpcMethod, args: unknown[]): Promise<void> {
    try {
      const value = await this.serve(method, args);
      worker.postMessage({ type: "rpc-result", id, value } satisfies ToWorker);
    } catch (error) {
      worker.postMessage({ type: "rpc-result", id, error: String(error) } satisfies ToWorker);
    }
  }

  /** Answers a call from the script. Only reads from the open book and the export are allowed. */
  private async serve(method: RpcMethod, args: unknown[]): Promise<unknown> {
    if (store.book?.path !== this.bookPath) {
      throw new Error("The book was closed while the script was running.");
    }
    switch (method) {
      case "readText": {
        const path = String(args[0]);
        const text = await store.currentText(path);
        this.seen.set(path, text);
        return text;
      }
      case "readBinary":
        return store.readBytes(String(args[0]));
      case "exportFile":
        await this.exportFile(String(args[0]), String(args[1]));
        return undefined;
    }
  }

  /** Writes a file next to the book. Asks before replacing one that already exists. */
  private async exportFile(name: string, text: string): Promise<void> {
    try {
      await api.exportFile(name, text, false);
    } catch (error) {
      if (!String(error).startsWith("exists:")) throw error;
      const { ask } = await import("@tauri-apps/plugin-dialog");
      const replace = await ask(`"${name}" already exists next to the book. Replace it?`, {
        title: "SpineWriter",
        kind: "warning",
      });
      if (!replace) throw new Error(`Not replaced: ${name} already exists.`);
      await api.exportFile(name, text, true);
    }
    this.logLine("info", `Wrote ${name}`);
  }

  private async apply(changes: Record<string, string>): Promise<void> {
    const name = this.current;
    const names = Object.keys(changes);
    if (this.dryRun) {
      for (const file of names) this.logLine("info", `Would change ${file}`);
      this.logLine("info", `Dry run: ${names.length} file(s) would change. Nothing was applied.`);
      this.progress?.succeed(`Dry run of ${name}: ${names.length} file(s) would change.`);
      this.finishRun();
      return;
    }

    let applied = 0;
    const skipped: string[] = [];
    this.applying = true;
    try {
      for (const file of names) {
        const current = await store.currentText(file);
        const seen = this.seen.get(file);
        // The script worked from older text, and the user has edited it since: keep the user's edits.
        if (seen !== undefined && current !== seen) {
          skipped.push(file);
          continue;
        }
        if (current === changes[file]) continue;
        await store.setText(file, changes[file]);
        applied++;
      }
    } finally {
      this.applying = false;
    }

    for (const file of skipped) {
      this.logLine("error", `Skipped ${file}: it was edited while the script ran.`);
    }
    this.logLine("info", `Applied ${applied} file(s). Review them, then save.`);
    this.progress?.succeed(
      applied > 0
        ? `${name} changed ${applied} file(s). Review them, then save.`
        : `${name} made no changes.`,
    );
    if (skipped.length > 0) {
      notify.warning(`${skipped.length} file(s) were edited while ${name} ran and were not changed.`);
    }
    this.finishRun();
  }

  private fail(worker: Worker, message: string): void {
    if (worker !== this.worker) return;
    const name = this.current;
    this.logLine("error", message);
    this.progress?.fail(`${name} failed: ${message.split("\n")[0]}`);
    this.finishRun();
  }

  private finishRun(): void {
    this.worker?.terminate();
    this.worker = null;
    this.progress = null;
    this.current = null;
  }

  private logLine(level: LogLine["level"], text: string): void {
    this.log = [...this.log, { level, text }].slice(-LOG_LIMIT);
  }
}

export const runner = new Runner();
