// In-app prompt, choice and confirmation. Dialogs are shown one at a time: a dialog opened while
// another is showing waits in a queue, so it never replaces the one the user is answering.
// Native dialogs stay in use for opening and saving files.

export interface DialogRequest {
  kind: "prompt" | "confirm" | "choose";
  title: string;
  message: string;
  /** Initial text of a prompt, or the chosen value of a choice. */
  value: string;
  /** The choices of a "choose" dialog: the value returned, and the label shown. */
  options: { value: string; label: string }[];
  /** Lines shown under the message (for example the links a delete would leave broken). */
  detail: string[];
  okLabel: string;
  danger: boolean;
  /** The script that asked, when a script asked. Used to close its dialogs if its run is cancelled. */
  owner?: string;
  resolve: (result: string | boolean | null) => void;
}

/** What a dialog resolves with when it is cancelled: null for text and choices, false for a confirm. */
const cancelled = (kind: DialogRequest["kind"]): string | boolean | null => (kind === "confirm" ? false : null);

class Dialogs {
  request = $state<DialogRequest | null>(null);
  /** Dialogs waiting for the one on screen to be answered, in the order they were asked. */
  private queue: DialogRequest[] = [];

  /** Shows the request now, or queues it behind the dialog on screen. */
  private open(
    request: Omit<DialogRequest, "resolve" | "owner">,
    owner: string | undefined,
  ): Promise<string | boolean | null> {
    return new Promise((resolve) => {
      const full: DialogRequest = { ...request, owner, resolve };
      if (this.request) this.queue.push(full);
      else this.request = full;
    });
  }

  /** Asks for text. Resolves with the text, or null when cancelled. */
  prompt(title: string, message: string, value = "", okLabel = "OK", owner?: string): Promise<string | null> {
    return this.open({ kind: "prompt", title, message, value, options: [], detail: [], okLabel, danger: false }, owner).then(
      (result) => (typeof result === "string" ? result : null),
    );
  }

  /** Asks the user to pick one of the options. Resolves with its value, or null when cancelled. */
  choose(
    title: string,
    message: string,
    options: { value: string; label: string }[],
    value = options[0]?.value ?? "",
    okLabel = "OK",
    owner?: string,
  ): Promise<string | null> {
    return this.open({ kind: "choose", title, message, value, options, detail: [], okLabel, danger: false }, owner).then(
      (result) => (typeof result === "string" ? result : null),
    );
  }

  /** Asks yes or no. Resolves true only when confirmed. */
  confirm(
    title: string,
    message: string,
    detail: string[] = [],
    okLabel = "OK",
    danger = false,
    owner?: string,
  ): Promise<boolean> {
    return this.open({ kind: "confirm", title, message, value: "", options: [], detail, okLabel, danger }, owner).then(
      (result) => result === true,
    );
  }

  /** Closes the open dialog with a result (the text for a prompt, true/false for a confirm), then shows the next one. */
  close(result: string | boolean | null): void {
    const current = this.request;
    this.request = this.queue.shift() ?? null;
    current?.resolve(result);
  }

  /**
   * Cancels every dialog a script asked for: the one on screen (if it is that script's) and any
   * waiting in the queue. Used when the script's run is cancelled or fails.
   */
  cancelOwner(owner: string): void {
    const waiting = this.queue.filter((r) => r.owner === owner);
    this.queue = this.queue.filter((r) => r.owner !== owner);
    for (const r of waiting) r.resolve(cancelled(r.kind));
    if (this.request?.owner === owner) this.close(cancelled(this.request.kind));
  }
}

export const dialogs = new Dialogs();
