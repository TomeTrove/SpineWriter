// Messages between the app (main thread) and a script worker. A worker runs one script.

/** Starts a script on a book. The worker reads the book through RPC calls, so it never sees the disk. */
export interface RunRequest {
  type: "run";
  /** The entry file's path in the scripts folder, e.g. "clean.ts" or "pkg/main.ts". */
  fileName: string;
  /** The entry and every local module it imports, by path. */
  modules: Record<string, string>;
  inputPath: string;
  opfPath: string;
  /** Every entry name in the archive. */
  entries: string[];
  dryRun: boolean;
}

import type { ChromeMethod } from "./chrome";

/** Calls the app can answer on behalf of the script. */
/** Asks the user for input while a script runs (see ctx.prompt, ctx.confirm and ctx.choose). */
export type DialogMethod = "prompt" | "confirm" | "choose";

/** Applies changes made so far to the open book (ctx.checkpoint), and to the book's file (ctx.save). */
export type SaveMethod = "checkpoint" | "saveBook";

export type RpcMethod = "readText" | "readBinary" | "exportFile" | "stashFile" | ChromeMethod | DialogMethod | SaveMethod;

export type ToWorker =
  | RunRequest
  | { type: "rpc-result"; id: number; value?: unknown; error?: string };

export type FromWorker =
  | { type: "log"; message: string }
  | { type: "progress"; fraction: number; message?: string }
  | { type: "rpc"; id: number; method: RpcMethod; args: unknown[] }
  /** Changed files, by entry name. Nothing has been applied yet. */
  | { type: "done"; changes: Record<string, string>; binary: Record<string, string> }
  | { type: "error"; message: string };
