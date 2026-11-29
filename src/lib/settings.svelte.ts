// The formatter settings. They live in settings.json in the app data folder, so they can be
// backed up or shared. A file that is not valid JSON never replaces the last good settings.
import { api } from "./api";
import { DEFAULTS, DEFAULT_FORMAT, fromJson, toJson, type FormatOptions, type LanguageId, type Overrides, type Settings } from "./format/options.ts";

export { DEFAULTS, DEFAULT_FORMAT, LANGUAGES, fromJson } from "./format/options.ts";
export type { FormatOptions, LanguageId, Overrides, Settings } from "./format/options.ts";

class SettingsStore {
  /** The settings in use. Replaced only by a valid file, a reset, or a change in Settings. */
  current = $state<Settings>(structuredClone(DEFAULTS));
  /** Shown in Settings when the file could not be read; the last good settings stay in use. */
  problem = $state<string | null>(null);
  path = $state("");
  private timer: ReturnType<typeof setTimeout> | undefined;

  /** The options for one language: the global ones with that language's overrides on top. */
  formatFor(lang: LanguageId): FormatOptions {
    return { ...this.current.format, ...(this.current.overrides[lang] ?? {}) };
  }

  async load(): Promise<void> {
    this.path = await api.settingsPath();
    await this.reload();
  }

  /** Reads the file again, for hand edits. A broken file keeps the last good settings. */
  async reload(): Promise<void> {
    let text: string;
    try {
      text = await api.readSettings();
    } catch (e) {
      this.problem = `Could not read settings.json: ${e}`;
      return;
    }
    try {
      this.current = fromJson(JSON.parse(text));
      this.problem = null;
    } catch (e) {
      this.problem = `settings.json is not valid JSON (${(e as Error).message}). Using the last good settings.`;
    }
  }

  /** Applies a change and saves it shortly after, so a run of edits writes once. */
  update(change: (draft: Settings) => void): void {
    const draft = structuredClone($state.snapshot(this.current)) as Settings;
    change(draft);
    this.current = fromJson(draft);
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.save(), 400);
  }

  async save(): Promise<void> {
    try {
      await api.writeSettings(JSON.stringify(toJson($state.snapshot(this.current)), null, 2));
      this.problem = null;
    } catch (e) {
      this.problem = `Could not save settings: ${e}`;
    }
  }

  async reset(): Promise<void> {
    this.current = structuredClone(DEFAULTS);
    await this.save();
  }
}

export const settings = new SettingsStore();
