export type View = "files" | "metadata" | "reader" | "find" | "scripts" | "claude" | "settings";

/** The pages of the Settings tab. The page shown is kept while the app runs. */
export type SettingsPage = "general" | "formatting" | "reader" | "metadata";

class Ui {
  /** The app always starts on the Metadata page. */
  view = $state<View>("metadata");
  settingsPage = $state<SettingsPage>("general");

  setView(view: View): void {
    this.view = view;
  }
}

export const ui = new Ui();
