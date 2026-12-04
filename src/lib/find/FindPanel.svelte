<script lang="ts">
  import { onDestroy } from "svelte";
  import type { EditorView } from "@codemirror/view";
  import { store } from "../state.svelte";
  import { find } from "./find.svelte";

  /** How long after the last keystroke the search results are updated. */
  const EDIT_PAUSE_MS = 200;

  let host = $state<HTMLDivElement | undefined>();
  let view: EditorView | undefined;
  /** The CodeMirror module, loaded the first time the panel shows a file (it is not in the startup bundle). */
  let cm: typeof import("../cm") | undefined;
  let alive = true;
  let run = 0;
  /** The file the editor shows. */
  let shown: string | null = null;
  let editTimer: ReturnType<typeof setTimeout> | undefined;
  /** The jump count the panel last moved to, so typing does not move the cursor. */
  let seenJumps = find.jumps;

  /** The file of the selected match (null when nothing is selected). */
  const file = $derived(find.selected?.name ?? null);

  /**
   * Highlights the selected match. The cursor moves and the view scrolls only when `jump` is true,
   * i.e. when the user picked a match, not when the results change under them while typing.
   */
  function place(jump: boolean): void {
    const v = view;
    if (!v || !cm) return;
    const m = find.selectedMatch;
    if (!m || m.file.name !== shown) {
      v.dispatch({ effects: cm.setFound.of(null) });
      return;
    }
    const length = v.state.doc.length;
    const from = Math.min(m.match.from, length);
    const to = Math.min(m.match.to, length);
    if (jump) {
      v.dispatch({
        effects: [cm.setFound.of({ from, to }), cm.centerOn(from)],
        selection: { anchor: from, head: to },
      });
    } else {
      v.dispatch({ effects: cm.setFound.of({ from, to }) });
    }
  }

  // Loads the file the selection is in. Reloads when the book changes text from outside the panel.
  $effect(() => {
    const target = file;
    const container = host;
    void store.externalVersion;
    if (!target || !container) return;
    const current = ++run;
    (async () => {
      const state = await store.loadState(target);
      cm ??= await import("../cm");
      if (!alive || current !== run) return;
      view ??= cm.createView(container, () => onPanelEdit());
      view.setState(state);
      shown = target;
      place(true);
    })().catch((e) => (store.error = String(e)));
  });

  // Moves the highlight when the results change, and the cursor when the user picks a match.
  $effect(() => {
    void find.selectedMatch;
    const jump = find.jumps !== seenJumps;
    seenJumps = find.jumps;
    place(jump);
  });

  /** The panel's own edits update the search results after a short pause. */
  function onPanelEdit(): void {
    const edited = shown;
    clearTimeout(editTimer);
    editTimer = setTimeout(() => {
      if (edited) void find.fileEdited(edited);
    }, EDIT_PAUSE_MS);
  }

  function openInEditor(): void {
    const m = find.selectedMatch;
    if (m) find.reveal(m.file.name, m.match);
  }

  onDestroy(() => {
    alive = false;
    clearTimeout(editTimer);
    view?.destroy();
    view = undefined;
  });
</script>

<section class="panel">
  <header>
    {#if find.selectedMatch}
      <span class="file" title={find.selectedMatch.file.name}>{find.selectedMatch.file.name}</span>
      <span class="pos">match {find.selectedMatch.index + 1} of {find.selectedMatch.file.matches.length} in this file</span>
    {:else}
      <span class="pos">No match selected</span>
    {/if}
    <button type="button" onclick={openInEditor} disabled={!find.selectedMatch}>Open in editor</button>
  </header>

  <div class="body">
    <div class="host" bind:this={host}></div>
    {#if !find.selected}
      <p class="empty">Select a match to see its file.</p>
    {/if}
  </div>
</section>

<style>
  .panel {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: #1e1e1e;
    color: #d4d4d4;
  }

  header {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 8px;
    background: #252526;
    border-bottom: 1px solid #3c3c3c;
    font-size: 12px;
    min-width: 0;
  }

  .file {
    font-family: Consolas, monospace;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }

  .pos {
    color: #9d9d9d;
    white-space: nowrap;
  }

  header button {
    margin-left: auto;
    padding: 3px 10px;
    flex-shrink: 0;
  }

  .body {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
  }

  .host {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }

  .host :global(.cm-editor) {
    flex: 1;
    min-width: 0;
    height: 100%;
    font-size: 13px;
  }

  .host :global(.cm-scroller) {
    font-family: Consolas, "Cascadia Code", monospace;
  }

  .empty {
    position: absolute;
    inset: 0;
    margin: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    color: #6e6e6e;
    font-size: 13px;
    background: #1e1e1e;
  }
</style>
