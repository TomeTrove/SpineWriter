import { api } from "../api";
import { notify, type ProgressHandle } from "../notify.svelte";
import { settings } from "../settings.svelte";
import { store } from "../state.svelte";
import { isChapterPath } from "../files/paths.ts";
import { dialogs } from "../dialogs.svelte";
import type { ChromeMethod } from "./chrome";
import { chooseArgs, confirmArgs, promptArgs } from "./prompts";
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
  /** Files applied to the book by checkpoints, saves and the final apply. Kept when the run is cancelled or fails. */
  private kept = 0;
  /** Whether this run may use Chrome: null until the user is asked, once per run. */
  private chromeAllowed: boolean | null = null;
  /** Whether this run started or attached a browser, which must be closed when the run ends. */
  private chromeUsed = false;

  get running(): boolean {
    return this.current !== null;
  }

  /** Starts a run of `entry` (its path), with `modules` holding the entry and every module it imports. */
  start(entry: string, modules: Record<string, string>, dryRun: boolean): void {
    const name = entry;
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
    this.kept = 0;
    this.chromeAllowed = null;
    this.chromeUsed = false;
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
      fileName: entry,
      modules,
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
    notify.info(`${name} was cancelled. ${this.keptNote()}`);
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
        // If applying fails, the run must still end, or Run stays disabled until the app restarts.
        try {
          await this.apply(message.changes, message.binary);
        } catch (error) {
          this.fail(worker, error instanceof Error ? error.message : String(error));
        }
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
      case "checkpoint":
        return this.checkpoint(args[0] as Record<string, string>, (args[1] ?? {}) as Record<string, string>);
      case "saveBook":
        await this.saveBook(args[0] as Record<string, string>, (args[1] ?? {}) as Record<string, string>);
        return undefined;
      case "chromeLaunch":
      case "chromeOpen":
      case "chromeConnect":
      case "chromeNewPage":
      case "chromeSend":
      case "chromeClosePage":
      case "chromeClose":
        return this.chrome(method, args);
      case "stashFile":
        return api.stashFile(String(args[0]), args[1] as Uint8Array);
      case "prompt": {
        // The dialog's title defaults to the script's name. Cancelling gives null to the script.
        const name = this.current ?? "";
        const a = promptArgs(args[0], args[1], name);
        return dialogs.prompt(a.title, a.message, a.value, a.okLabel, name);
      }
      case "confirm": {
        const name = this.current ?? "";
        const a = confirmArgs(args[0], args[1], name);
        return dialogs.confirm(a.title, a.message, [], a.okLabel, false, name);
      }
      case "choose": {
        const name = this.current ?? "";
        const a = chooseArgs(args[0], args[1], args[2], name);
        return dialogs.choose(a.title, a.message, a.choices, a.value, a.okLabel, name);
      }
    }
  }

  /** Chrome requests. Refused unless Settings allows scripts to use Chrome, and confirmed once per run. */
  private async chrome(method: ChromeMethod, args: unknown[]): Promise<unknown> {
    await this.allowChrome();
    switch (method) {
      case "chromeLaunch":
        this.chromeUsed = true;
        return api.chromeLaunch(settings.current.scripts.chromePath, args[0] === true);
      case "chromeOpen": {
        // A browser on this port that is already running is attached to, and it stays open after the run.
        this.chromeUsed = true;
        const opened = await api.chromeOpen(
          Number(args[0]),
          settings.current.scripts.chromePath,
          args[1] === true,
          String(args[2] ?? ""),
        );
        return opened.port;
      }
      case "chromeConnect":
        this.chromeUsed = true;
        return api.chromeConnect(Number(args[0]));
      case "chromeNewPage":
        return api.chromeNewPage(String(args[0] ?? ""));
      case "chromeSend":
        return api.chromeSend(
          String(args[0]),
          String(args[1]),
          (args[2] ?? {}) as Record<string, unknown>,
          Number(args[3]),
        );
      case "chromeClosePage":
        return api.chromeClosePage(String(args[0]));
      case "chromeClose":
        this.chromeUsed = false;
        return api.chromeClose();
    }
  }

  private async allowChrome(): Promise<void> {
    if (!settings.current.scripts.allowChrome) {
      throw new Error('Scripts may not control Chrome. Turn on "Allow scripts to control Chrome" in Settings > General.');
    }
    if (this.chromeAllowed === null) {
      const { ask } = await import("@tauri-apps/plugin-dialog");
      this.chromeAllowed = await ask(
        `${this.current ?? "This script"} wants to control Chrome to open web pages. Allow it for this run?`,
        { title: "SpineWriter", kind: "warning" },
      );
    }
    if (!this.chromeAllowed) throw new Error("You chose not to let this script use Chrome.");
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

  /** The end of a run: applies the script's last changes, then reports the result. */
  private async apply(changes: Record<string, string>, binary: Record<string, string> = {}): Promise<void> {
    const name = this.current;
    if (this.dryRun) {
      const total = this.dryRunReport(changes, binary);
      this.logLine("info", `Dry run: ${total} file(s) would change. Nothing was applied.`);
      this.progress?.succeed(`Dry run of ${name}: ${total} file(s) would change.`);
      this.finishRun();
      return;
    }

    this.applying = true;
    let result: { applied: number; skipped: string[] };
    try {
      result = await this.applyChanges(changes, binary);
    } finally {
      this.applying = false;
    }
    this.kept += result.applied;
    this.reportSkipped(result.skipped);
    this.logLine("info", `Applied ${result.applied} file(s). Review them, then save.`);
    this.progress?.succeed(
      this.kept > 0 ? `${name} changed ${this.kept} file(s). Review them, then save.` : `${name} made no changes.`,
    );
    if (result.skipped.length > 0) {
      notify.warning(`${result.skipped.length} file(s) were edited while ${name} ran and were not changed.`);
    }
    this.finishRun();
  }

  /** ctx.checkpoint(): applies what the script has changed so far. The run goes on. */
  private async checkpoint(changes: Record<string, string>, binary: Record<string, string>): Promise<number> {
    if (this.dryRun) {
      const total = this.dryRunReport(changes, binary);
      this.logLine("info", `Checkpoint (dry run): ${total} file(s) would be applied.`);
      return total;
    }
    this.applying = true;
    let result: { applied: number; skipped: string[] };
    try {
      result = await this.applyChanges(changes, binary);
    } finally {
      this.applying = false;
    }
    this.kept += result.applied;
    this.reportSkipped(result.skipped);
    this.logLine("info", `Checkpoint: ${result.applied} file(s) applied. The script is still running.`);
    return result.applied;
  }

  /** ctx.save(): applies what the script has changed so far, then writes the book to its file. */
  private async saveBook(changes: Record<string, string>, binary: Record<string, string>): Promise<void> {
    if (this.dryRun) {
      this.dryRunReport(changes, binary);
      this.logLine("info", "Save (dry run): the book would be saved. Nothing was written.");
      return;
    }
    // Cancelling while the book is saved would leave the file half written, so Cancel is refused until it is done.
    this.applying = true;
    try {
      const result = await this.applyChanges(changes, binary);
      this.kept += result.applied;
      this.reportSkipped(result.skipped);
      await store.saveBook();
      this.logLine("info", `Saved ${store.title || "the book"}. The script is still running.`);
    } finally {
      this.applying = false;
    }
  }

  /**
   * Writes the changes into the open book as unsaved edits. A file the user has edited since the script
   * read it is skipped (and reported by the caller), so the user's edits are kept.
   */
  private async applyChanges(
    changes: Record<string, string>,
    binary: Record<string, string>,
  ): Promise<{ applied: number; skipped: string[] }> {
    let applied = 0;
    const skipped: string[] = [];
    for (const file of Object.keys(changes)) {
      // A file the book does not have yet (a script's new chapter) is created. Its package entries
      // were already written by the script, so the book's manifest is not touched again.
      if (!store.entries.some((entry) => entry.name === file)) {
        if (await store.createText(file, changes[file], isChapterPath(file), false)) {
          this.seen.set(file, changes[file]);
          applied++;
        } else {
          skipped.push(file);
        }
        continue;
      }
      const current = await store.currentText(file);
      const seen = this.seen.get(file);
      if (seen !== undefined && current !== seen) {
        skipped.push(file);
        continue;
      }
      if (current !== changes[file]) {
        await store.setText(file, changes[file]);
        applied++;
      }
      this.seen.set(file, changes[file]);
    }

    // Images are added as files kept by the app; they are copied into the book when it is saved.
    for (const [path, kept] of Object.entries(binary)) {
      store.addStashedFile(path, kept);
      applied++;
    }
    return { applied, skipped };
  }

  /** Logs each change a dry run would have made. Returns how many there are. */
  private dryRunReport(changes: Record<string, string>, binary: Record<string, string>): number {
    const files = [...Object.keys(changes), ...Object.keys(binary)];
    for (const file of files) this.logLine("info", `Would change ${file}`);
    return files.length;
  }

  private reportSkipped(skipped: string[]): void {
    for (const file of skipped) {
      this.logLine("error", `Skipped ${file}: it was edited while the script ran.`);
    }
  }

  /** What happens to the work of a run that stops early, for the messages. */
  private keptNote(): string {
    return this.kept > 0
      ? `${this.kept} file(s) applied at checkpoints or saves were kept.`
      : "Nothing was applied.";
  }

  private fail(worker: Worker, message: string): void {
    if (worker !== this.worker) return;
    const name = this.current;
    this.logLine("error", message);
    this.logLine("info", this.keptNote());
    this.progress?.fail(`${name} failed: ${message.split("\n")[0]}`);
    this.finishRun();
  }

  private finishRun(): void {
    // The script's prompts end with it: any dialog it still has open is cancelled, so none is left on screen.
    if (this.current) dialogs.cancelOwner(this.current);
    // A browser the run started is closed with it; one the user attached to is left open.
    if (this.chromeUsed) {
      this.chromeUsed = false;
      void api.chromeClose().catch(() => {});
    }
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
