import type { Epub } from "./epub";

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
}

/** A script receives the open book. Whatever it changes becomes unsaved edits. */
export type EpubScript = (epub: Epub, ctx: ScriptContext) => void | Promise<void>;

/** Identity helper that gives your script full type inference. */
export function defineScript(script: EpubScript): EpubScript {
  return script;
}
