// Runs one script. Started fresh for every run, so cancelling is just terminating the worker.
import { loadProgram } from "./compile";
import { ChromeApi } from "./chrome";
import { Epub, type Host } from "./epub";
import "./libs";
import type { FromWorker, RpcMethod, RunRequest, ToWorker } from "./protocol";

interface Pending {
  resolve: (value: unknown) => void;
  reject: (error: Error) => void;
}

const pending = new Map<number, Pending>();
let nextId = 0;

function post(message: FromWorker): void {
  (self as unknown as { postMessage(message: unknown): void }).postMessage(message);
}

function call<T>(method: RpcMethod, args: unknown[]): Promise<T> {
  const id = ++nextId;
  return new Promise<T>((resolve, reject) => {
    pending.set(id, { resolve: resolve as (value: unknown) => void, reject });
    post({ type: "rpc", id, method, args });
  });
}

const host: Host = {
  readText: (path) => call<string>("readText", [path]),
  readBinary: (path) => call<Uint8Array>("readBinary", [path]),
  stash: (bytes, name) => call<string>("stashFile", [name, bytes]),
  log: (message) => post({ type: "log", message }),
  progress: (fraction, message) => post({ type: "progress", fraction, message }),
};

function formatArg(value: unknown): string {
  if (typeof value === "string") return value;
  if (value instanceof Error) return value.message;
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}

async function run(request: RunRequest): Promise<void> {
  const module = await loadProgram(request.fileName, request.modules);
  const script = module.default;
  if (typeof script !== "function") {
    throw new Error(
      `${request.fileName} must have a default export, e.g. export default defineScript(async (epub, ctx) => {...})`,
    );
  }

  const epub = await Epub.open(host, { opfPath: request.opfPath, entries: request.entries });
  await script(epub, {
    chrome: new ChromeApi((method, args) => call<unknown>(method, args)),
    prompt: (message: string, options?: unknown) => call<string | null>("prompt", [message, options]),
    confirm: (message: string, options?: unknown) => call<boolean>("confirm", [message, options]),
    choose: (message: string, choices: unknown, options?: unknown) =>
      call<string | null>("choose", [message, choices, options]),
    inputPath: request.inputPath,
    fileName: request.fileName,
    dryRun: request.dryRun,
    log: (...args: unknown[]) => host.log(args.map(formatArg).join(" ")),
    progress: host.progress,
    exportFile: async (name: string, text: string) => {
      await call<void>("exportFile", [name, text]);
    },
    // The baseline moves only after the app has applied the batch, so a failed call sends the same changes again.
    checkpoint: async () => {
      const batch = await epub.pendingChanges();
      const count = await call<number>("checkpoint", [batch.changes, batch.binary]);
      epub.markApplied();
      return count;
    },
    save: async () => {
      const batch = await epub.pendingChanges();
      await call<void>("saveBook", [batch.changes, batch.binary]);
      epub.markApplied();
    },
  });

  const rest = await epub.pendingChanges();
  post({ type: "done", changes: rest.changes, binary: rest.binary });
}

addEventListener("message", (event: MessageEvent<ToWorker>) => {
  const message = event.data;
  if (message.type === "run") {
    run(message).catch((error: unknown) => {
      post({ type: "error", message: error instanceof Error ? error.message : String(error) });
    });
    return;
  }
  const waiting = pending.get(message.id);
  if (!waiting) return;
  pending.delete(message.id);
  if (message.error !== undefined) waiting.reject(new Error(message.error));
  else waiting.resolve(message.value);
});
