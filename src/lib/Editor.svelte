<script lang="ts">
  import { onDestroy } from "svelte";
  import type { EditorView } from "@codemirror/view";
  import { store } from "./state.svelte";

  // Mounted only while the active file is text. The CodeMirror module is
  // loaded inside store.loadState / here on first use, not at startup.
  let host: HTMLDivElement | undefined = $state();
  let view: EditorView | undefined;
  let alive = true;
  let run = 0;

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
      view.focus();
    })().catch((e) => (store.error = String(e)));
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

<div class="editor" bind:this={host}></div>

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
</style>
