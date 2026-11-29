// In-app prompt and confirmation, used for file names and the delete confirmation.
// Native dialogs stay in use for opening and saving files.

export interface DialogRequest {
  kind: "prompt" | "confirm";
  title: string;
  message: string;
  /** Initial text of a prompt. */
  value: string;
  /** Lines shown under the message (for example the links a delete would leave broken). */
  detail: string[];
  okLabel: string;
  danger: boolean;
  resolve: (result: string | boolean | null) => void;
}

class Dialogs {
  request = $state<DialogRequest | null>(null);

  /** Asks for text. Resolves with the text, or null when cancelled. */
  prompt(title: string, message: string, value = "", okLabel = "OK"): Promise<string | null> {
    return new Promise((resolve) => {
      this.request = { kind: "prompt", title, message, value, detail: [], okLabel, danger: false, resolve };
    }).then((result) => (typeof result === "string" ? result : null));
  }

  /** Asks yes or no. Resolves true only when confirmed. */
  confirm(title: string, message: string, detail: string[] = [], okLabel = "OK", danger = false): Promise<boolean> {
    return new Promise((resolve) => {
      this.request = { kind: "confirm", title, message, value: "", detail, okLabel, danger, resolve };
    }).then((result) => result === true);
  }

  /** Closes the open dialog with a result (the text for a prompt, true/false for a confirm). */
  close(result: string | boolean | null): void {
    const current = this.request;
    this.request = null;
    current?.resolve(result);
  }
}

export const dialogs = new Dialogs();
