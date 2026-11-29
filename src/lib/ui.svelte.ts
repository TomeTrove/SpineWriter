export type View = "files" | "metadata" | "reader" | "find" | "scripts" | "claude" | "settings";

const VIEWS: View[] = ["files", "metadata", "reader", "find", "scripts", "claude", "settings"];
const STORAGE_KEY = "spinewriter.view";

function loadView(): View {
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    // The Player tab was merged into the Reader.
    if (saved === "player") return "reader";
    if (saved && (VIEWS as string[]).includes(saved)) return saved as View;
  } catch {
    // localStorage can be unavailable; fall back to the default view.
  }
  return "files";
}

class Ui {
  view = $state<View>(loadView());

  setView(view: View): void {
    this.view = view;
    try {
      localStorage.setItem(STORAGE_KEY, view);
    } catch {
      // Not critical: the view just won't be remembered.
    }
  }
}

export const ui = new Ui();
