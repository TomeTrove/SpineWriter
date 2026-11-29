// Messages between the app (main thread) and a script worker. A worker runs one script.

/** Starts a script on a book. The worker reads the book through RPC calls, so it never sees the disk. */
export interface RunRequest {
  type: "run";
  source: string;
  fileName: string;
  inputPath: string;
  opfPath: string;
  /** Every entry name in the archive. */
  entries: string[];
  dryRun: boolean;
}

/** Calls the app can answer on behalf of the script. */
export type RpcMethod = "readText" | "readBinary" | "exportFile";

export type ToWorker =
  | RunRequest
  | { type: "rpc-result"; id: number; value?: unknown; error?: string };

export type FromWorker =
  | { type: "log"; message: string }
  | { type: "progress"; fraction: number; message?: string }
  | { type: "rpc"; id: number; method: RpcMethod; args: unknown[] }
  /** Changed files, by entry name. Nothing has been applied yet. */
  | { type: "done"; changes: Record<string, string> }
  | { type: "error"; message: string };
