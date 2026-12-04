import type { Epub } from "./epub";
import type { ChromeApi } from "./chrome";

/** Information and helpers for the file being processed. */
export interface ScriptContext {
  /** Path of the open EPUB on disk. */
  inputPath: string;
  /** File name only, e.g. "dune.epub". */
  fileName: string;
  /** True for a dry run: the script runs, but its changes are not applied to the book. */
  dryRun: boolean;
  /** Messages shown in the Scripts tab log. */
  log: (...args: unknown[]) => void;
  /** Reports progress (0 to 1) and an optional message to the Scripts tab. */
  progress: (fraction: number, message?: string) => void;
  /**
   * Writes a text file next to the open EPUB (e.g. a glossary). Replaces node:fs.
   * Asks before overwriting an existing file. Only a plain file name is accepted.
   */
  exportFile: (name: string, text: string) => Promise<void>;
  /**
   * Applies what the script has changed so far to the open book, as unsaved edits. Work applied here is kept
   * if the run is cancelled or fails later. Resolves with how many files were applied. Does nothing on a dry run.
   */
  checkpoint: () => Promise<number>;
  /**
   * Applies what the script has changed so far, then saves the book to its file. Resolves when the file is written.
   * Does nothing on a dry run.
   */
  save: () => Promise<void>;
  /**
   * Chrome, for web pages. Only available when Settings allows it, and asked once per run.
   * Browsers the script starts are closed when the run ends.
   */
  chrome: ChromeApi;
  /**
   * Asks the user for text. Resolves with what they typed, or null if they cancelled. `default` starts
   * the box filled in; `title` defaults to the script's file name.
   */
  prompt(message: string, options?: { title?: string; default?: string; okLabel?: string }): Promise<string | null>;
  /** Asks a yes or no question. Resolves true only when confirmed; cancelling is false. */
  confirm(message: string, options?: { title?: string; okLabel?: string }): Promise<boolean>;
  /**
   * Asks the user to pick one of the choices. A string choice is its own label. Resolves with the value
   * picked, or null if cancelled. `default` (one of the values) is selected at first.
   */
  choose(
    message: string,
    choices: (string | { value: string; label?: string })[],
    options?: { title?: string; default?: string; okLabel?: string },
  ): Promise<string | null>;
}

/** A script receives the open book. Whatever it changes becomes unsaved edits. */
export type EpubScript = (epub: Epub, ctx: ScriptContext) => void | Promise<void>;

/** Identity helper that gives your script full type inference. */
export function defineScript(script: EpubScript): EpubScript {
  return script;
}
