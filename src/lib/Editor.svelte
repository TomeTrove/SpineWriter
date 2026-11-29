<script lang="ts">
  import { onDestroy } from "svelte";
  import type { EditorView } from "@codemirror/view";
  import { store } from "./state.svelte";
  import { settings } from "./settings.svelte";
  import { notify } from "./notify.svelte";
  import { baseName, isReadOnly } from "./util";
  import { isExternalName } from "./files/external";
  import { languageForPath } from "./format/languages.ts";
  import { formatText } from "./format/format.ts";

  // Mounted only while the active file is text. The CodeMirror module is
  // loaded inside store.loadState / here on first use, not at startup.
  let host: HTMLDivElement | undefined = $state();
  let view: EditorView | undefined;
  let alive = true;
  let run = 0;
  /** The file whose text the view currently shows. */
  let shown: string | null = null;
  /** Right-click menu position, or null when it is closed. */
  let menu = $state<{ x: number; y: number } | null>(null);

  /** Selects and scrolls to the range the Find tab asked for, if it is for the shown file. */
  function applyReveal(): void {
    const request = store.reveal;
    if (!request || !view || request.name !== shown) return;
    view.dispatch({
      selection: { anchor: request.from, head: request.to },
      scrollIntoView: true,
    });
    store.reveal = null;
  }

  /**
   * Replaces only the part of the document that differs, as one edit tagged "format". One Ctrl+Z
   * undoes it, and the cursor and scroll position stay where they were.
   */
  function applyMinimal(current: string, next: string): void {
    if (!view) return;
    let start = 0;
    while (start < current.length && start < next.length && current[start] === next[start]) start++;
    let endCurrent = current.length;
    let endNext = next.length;
    while (endCurrent > start && endNext > start && current[endCurrent - 1] === next[endNext - 1]) {
      endCurrent--;
      endNext--;
    }
    view.dispatch({
      changes: { from: start, to: endCurrent, insert: next.slice(start, endNext) },
      userEvent: "format",
    });
  }

  /** Formats the open file with the settings for its language. */
  async function formatNow(): Promise<void> {
    const name = store.active;
    if (!view || !name) return;
    if (isReadOnly(name)) { notify.info(`${baseName(name)} is read-only.`); return; }
    const lang = languageForPath(name);
    if (!lang) { notify.info(`There is no formatter for ${baseName(name)}.`); return; }
    const before = view.state.doc.toString();
    const result = await formatText(before, name, lang, settings.formatFor(lang));
    if ("error" in result) { notify.warning(`Format skipped: ${result.error}`); return; }
    // The user may have typed while the formatter ran; only apply to the text it saw.
    if (!view || view.state.doc.toString() !== before) return;
    if (result.text !== before) applyMinimal(before, result.text);
  }

  // Format requests come from the shortcut, the tab-bar button and the menu.
  let seenFormat = store.formatRequests;
  $effect(() => {
    const requests = store.formatRequests;
    if (requests === seenFormat) return;
    seenFormat = requests;
    void formatNow();
  });

  function selectAll(): void {
    if (!view) return;
    view.dispatch({ selection: { anchor: 0, head: view.state.doc.length } });
  }

  async function copySelection(cut: boolean): Promise<void> {
    if (!view) return;
    const { from, to } = view.state.selection.main;
    if (from === to) return;
    await navigator.clipboard.writeText(view.state.sliceDoc(from, to));
    if (cut) view.dispatch({ changes: { from, to }, userEvent: "delete.cut" });
  }

  async function paste(): Promise<void> {
    if (!view) return;
    try {
      const text = await navigator.clipboard.readText();
      const { from, to } = view.state.selection.main;
      view.dispatch({ changes: { from, to, insert: text }, userEvent: "input.paste" });
    } catch {
      notify.warning("The clipboard could not be read.");
    }
  }

  function openMenu(event: MouseEvent): void {
    event.preventDefault();
    menu = { x: event.clientX, y: event.clientY };
  }

  function runFromMenu(action: () => void | Promise<void>): void {
    menu = null;
    void action();
  }

  /** Adds the open external file to the book, in a folder the user names. */
  async function addActiveToBook(): Promise<void> {
    const name = store.active;
    if (name === null || !isExternalName(name)) return;
    await store.addExternalWithPrompt(name);
  }

  $effect(() => {
    const name = store.active;
    if (!name || !host) return;
    const current = ++run;
    const container = host;

    (async () => {
      const state = await store.loadState(name);
      if (!alive || current !== run) return;
      const cm = await import("./cm");
      if (!alive || current !== run) return;
      view ??= cm.createView(container);
      view.setState(state);
      shown = name;
      // Only a jump to a match (from Find) moves keyboard focus into the editor. Opening a file
      // from the tree leaves focus where it is, so the tree's shortcuts keep working.
      const jumping = store.reveal?.name === name;
      applyReveal();
      if (jumping) view.focus();
    })().catch((e) => (store.error = String(e)));
  });

  // A reveal request for the file already on screen does not reload the view, so handle it here too.
  $effect(() => {
    void store.reveal;
    applyReveal();
  });

  // Text changed from outside the editor (e.g. the Metadata tab): show the new text.
  let seenExternal = store.externalVersion;
  $effect(() => {
    const version = store.externalVersion;
    const name = store.active;
    if (version === seenExternal) return;
    seenExternal = version;
    if (!name || !view) return;
    const target = view;
    store
      .loadState(name)
      .then((state) => {
        if (alive && view === target && store.active === name) target.setState(state);
      })
      .catch((e) => (store.error = String(e)));
  });

  onDestroy(() => {
    alive = false;
    view?.destroy();
    view = undefined;
  });
</script>

<svelte:window onclick={() => (menu = null)} />

<div class="editor" role="region" aria-label="Editor" bind:this={host} oncontextmenu={openMenu}></div>

{#if menu}
  <div class="menu" style="left: {menu.x}px; top: {menu.y}px" role="menu">
    <button type="button" role="menuitem" onclick={() => runFromMenu(formatNow)}>
      Format Document <kbd>Shift+Alt+F</kbd>
    </button>
    {#if store.active !== null && isExternalName(store.active)}
      <button
        type="button"
        role="menuitem"
        disabled={!store.book}
        title={store.book ? "Copy this file into the book; its tab becomes the book's file" : "Open a book first"}
        onclick={() => runFromMenu(addActiveToBook)}>Add to book…</button
      >
    {/if}
    <hr />
    <button type="button" role="menuitem" onclick={() => runFromMenu(() => copySelection(true))}>Cut</button>
    <button type="button" role="menuitem" onclick={() => runFromMenu(() => copySelection(false))}>Copy</button>
    <button type="button" role="menuitem" onclick={() => runFromMenu(paste)}>Paste</button>
    <button type="button" role="menuitem" onclick={() => runFromMenu(selectAll)}>Select All</button>
  </div>
{/if}

<style>
  .editor {
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }

  .editor :global(.cm-editor) {
    height: 100%;
    font-size: 14px;
  }

  .editor :global(.cm-scroller) {
    font-family: Consolas, "Cascadia Code", monospace;
  }

  .menu {
    position: fixed;
    z-index: 40;
    display: flex;
    flex-direction: column;
    min-width: 200px;
    padding: 4px 0;
    background: #252526;
    border: 1px solid #454545;
    border-radius: 4px;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.45);
  }

  .menu button {
    padding: 4px 12px;
    border: none;
    border-radius: 0;
    background: transparent;
    text-align: left;
    font-size: 12px;
    color: #d4d4d4;
  }

  .menu button:hover {
    background: #04395e;
  }

  .menu hr {
    margin: 4px 0;
    border: none;
    border-top: 1px solid #3c3c3c;
  }

  .menu kbd {
    margin-left: 12px;
    color: #858585;
    font-family: inherit;
    font-size: 11px;
  }
</style>
