// Formats every text file in the open book with the settings for its language.
import { store } from "../state.svelte.ts";
import { settings } from "../settings.svelte.ts";
import { notify } from "../notify.svelte.ts";
import { runner } from "../scripts/runner.svelte.ts";
import { baseName, isEditable, isReadOnly } from "../util.ts";
import { kindFor } from "../files/paths.ts";
import { formatText } from "./format.ts";
import { languageForPath } from "./languages.ts";

/**
 * Formats each file that has a formatter. Changes are ordinary unsaved edits, so they can be
 * reviewed and saved, or discarded with Discard. Files that fail to format are left as they are.
 */
export async function formatAllFiles(): Promise<void> {
  if (!store.book) { notify.info("Open a book first."); return; }
  if (store.saving) { notify.warning("Wait for the save to finish before formatting."); return; }
  if (runner.running) { notify.warning("Wait for the script to finish before formatting."); return; }

  const names = store.entries
    .map((entry) => entry.name)
    .filter((name) => !isReadOnly(name) && isEditable(kindFor(name)) && languageForPath(name) !== null);

  let changed = 0;
  const failed: string[] = [];
  for (const name of names) {
    const lang = languageForPath(name);
    if (!lang) continue;
    const before = await store.currentText(name);
    const result = await formatText(before, name, lang, settings.formatFor(lang));
    if ("error" in result) {
      failed.push(`${baseName(name)}: ${result.error}`);
      continue;
    }
    if (result.text === before) continue;
    await store.setText(name, result.text);
    changed++;
  }

  const files = changed === 1 ? "file" : "files";
  notify.success(`Formatted ${changed} ${files}. Review them, then save.`);
  if (failed.length > 0) {
    notify.warning(`${failed.length} could not be formatted and were left as they were. ${failed[0]}`);
  }
}
