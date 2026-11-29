export type ToastKind = "info" | "success" | "warning" | "error";

export interface ToastAction {
  label: string;
  run: () => void;
}

export interface Toast {
  id: number;
  kind: ToastKind;
  message: string;
  /** 0 to 1 while a job runs; null when there is no progress bar. */
  progress: number | null;
  actions: ToastAction[];
  /** Sticky toasts stay until closed. */
  sticky: boolean;
}

export interface ProgressHandle {
  /** Sets the bar (0 to 1) and optionally the message. */
  update(fraction: number, message?: string): void;
  /** Turns the toast into a success message that dismisses itself. */
  succeed(message: string): void;
  /** Turns the toast into an error that stays until closed. */
  fail(message: string): void;
  close(): void;
}

interface Options {
  actions?: ToastAction[];
  sticky?: boolean;
}

const MAX_VISIBLE = 5;
const AUTO_DISMISS_MS: Record<Exclude<ToastKind, "error">, number> = {
  info: 4000,
  success: 4000,
  warning: 8000,
};

class Notify {
  toasts = $state<Toast[]>([]);
  private next = 0;
  private timers = new Map<number, ReturnType<typeof setTimeout>>();

  info(message: string, options: Options = {}): number {
    return this.add("info", message, null, options);
  }

  success(message: string, options: Options = {}): number {
    return this.add("success", message, null, options);
  }

  warning(message: string, options: Options = {}): number {
    return this.add("warning", message, null, options);
  }

  error(message: string, options: Options = {}): number {
    return this.add("error", message, null, { sticky: true, ...options });
  }

  /** A toast with a progress bar that stays until the job reports how it ended. */
  progress(message: string, options: Options = {}): ProgressHandle {
    const id = this.add("info", message, 0, { sticky: true, ...options });
    return {
      update: (fraction, text) =>
        this.patch(id, {
          progress: Math.max(0, Math.min(1, fraction)),
          ...(text !== undefined ? { message: text } : {}),
        }),
      succeed: (text) => {
        this.patch(id, { kind: "success", message: text, progress: null, actions: [], sticky: false });
        this.schedule(id, AUTO_DISMISS_MS.success);
      },
      fail: (text) => {
        this.patch(id, { kind: "error", message: text, progress: null, actions: [], sticky: true });
        this.cancelTimer(id);
      },
      close: () => this.dismiss(id),
    };
  }

  dismiss(id: number): void {
    this.cancelTimer(id);
    this.toasts = this.toasts.filter((t) => t.id !== id);
  }

  private add(kind: ToastKind, message: string, progress: number | null, options: Options): number {
    const id = ++this.next;
    const toast: Toast = {
      id,
      kind,
      message,
      progress,
      actions: options.actions ?? [],
      sticky: options.sticky ?? false,
    };
    this.toasts = [...this.toasts, toast].slice(-MAX_VISIBLE * 2);
    this.trim();
    if (!toast.sticky && kind !== "error") this.schedule(id, AUTO_DISMISS_MS[kind]);
    return id;
  }

  /** Keeps at most MAX_VISIBLE toasts, dropping the oldest ones that are not progress jobs. */
  private trim(): void {
    while (this.toasts.length > MAX_VISIBLE) {
      const victim = this.toasts.find((t) => t.progress === null);
      if (!victim) break;
      this.dismiss(victim.id);
    }
  }

  private patch(id: number, changes: Partial<Toast>): void {
    this.toasts = this.toasts.map((t) => (t.id === id ? { ...t, ...changes } : t));
  }

  private schedule(id: number, ms: number): void {
    this.cancelTimer(id);
    this.timers.set(
      id,
      setTimeout(() => this.dismiss(id), ms),
    );
  }

  private cancelTimer(id: number): void {
    const timer = this.timers.get(id);
    if (timer !== undefined) {
      clearTimeout(timer);
      this.timers.delete(id);
    }
  }
}

export const notify = new Notify();
