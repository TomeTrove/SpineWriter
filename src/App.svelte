<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { store } from "./lib/state.svelte";
  import { api } from "./lib/api";
  import { isEditable } from "./lib/util";
  import Tree from "./lib/Tree.svelte";
  import Tabs from "./lib/Tabs.svelte";
  import Editor from "./lib/Editor.svelte";
  import ImageView from "./lib/ImageView.svelte";

  // Runs an action and shows any failure in the status bar instead of throwing.
  async function run(action: () => Promise<unknown>) {
    store.error = null;
    try {
      await action();
    } catch (e) {
      store.error = String(e);
    }
  }

  async function openWithDialog() {
    if (!(await store.confirmDiscard())) return;
    const { open } = await import("@tauri-apps/plugin-dialog");
    const path = await open({ multiple: false, filters: [{ name: "EPUB", extensions: ["epub"] }] });
    if (typeof path === "string") await store.open(path);
  }

  // Menu items are defined in src-tauri/src/lib.rs and arrive here as "menu" events.
  const RECENT_PREFIX = "recent:";

  function handleMenu(id: string) {
    if (id === "new") run(() => store.createNew());
    else if (id === "open") run(openWithDialog);
    else if (id === "save") run(() => store.save());
    else if (id === "save_as") run(() => store.saveAs());
    else if (id.startsWith(RECENT_PREFIX)) run(() => store.openRecent(id.slice(RECENT_PREFIX.length)));
  }

  onMount(() => {
    const unlisten = listen<string>("menu", (event) => handleMenu(event.payload));

    // Tauri prevents the close by default for async handlers; only allow it when safe.
    const unlistenClose = getCurrentWindow().onCloseRequested(async (event) => {
      if (!store.hasDirty) return;
      const { ask } = await import("@tauri-apps/plugin-dialog");
      const discard = await ask("You have unsaved changes. Quit and discard them?", {
        title: "SpineWriter",
        kind: "warning",
      });
      if (!discard) event.preventDefault();
    });

    // Open a file passed on the command line (file association) right after first paint.
    run(async () => {
      const path = await api.initialPath();
      if (path) await store.open(path);
    });

    return () => {
      unlisten.then((fn) => fn());
      unlistenClose.then((fn) => fn());
    };
  });

  // Window title shows the book name, with a dot when there are unsaved changes.
  $effect(() => {
    const title = store.book
      ? `${store.hasDirty ? "• " : ""}${store.title} — SpineWriter`
      : "SpineWriter";
    void getCurrentWindow().setTitle(title);
  });
</script>

<div class="app">
  <div class="body">
    <aside class="sidebar">
      {#if store.book}
        <Tree />
      {:else}
        <div class="pane-label">Files</div>
      {/if}
    </aside>

    <section class="main">
      <Tabs />

      <div class="content">
        {#if !store.book}
          <div class="empty">Open an EPUB from the File menu to start editing.</div>
        {:else if store.activeEntry}
          {@const entry = store.activeEntry}
          {#if isEditable(entry.kind)}
            <Editor />
          {:else if entry.kind === "image"}
            <ImageView name={entry.name} />
          {:else}
            <div class="empty">Binary file · {entry.size.toLocaleString()} bytes · not editable</div>
          {/if}
        {:else}
          <div class="empty">Select a file in the sidebar.</div>
        {/if}
      </div>

      {#if store.error}
        <div class="status-error" role="alert">
          {store.error}
          <button class="dismiss" onclick={() => (store.error = null)}>Dismiss</button>
        </div>
      {/if}
    </section>
  </div>
</div>

<style>
  .app {
    display: flex;
    flex-direction: column;
    height: 100vh;
  }

  .body {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  .sidebar {
    width: 240px;
    flex-shrink: 0;
    background: #252526;
    border-right: 1px solid #3c3c3c;
    overflow: auto;
  }

  .pane-label {
    padding: 8px 10px;
    text-transform: uppercase;
    font-size: 11px;
    letter-spacing: 0.05em;
    color: #9d9d9d;
  }

  .main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .content {
    flex: 1;
    min-height: 0;
    display: flex;
  }

  .empty {
    margin: auto;
    color: #6e6e6e;
  }

  .status-error {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 6px 10px;
    background: #5a1d1d;
    color: #f48771;
  }

  .dismiss {
    padding: 2px 8px;
  }
</style>
