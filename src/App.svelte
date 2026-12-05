<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { store } from "./lib/state.svelte";
  import { api } from "./lib/api";
  import { ui } from "./lib/ui.svelte";
  import Rail from "./lib/Rail.svelte";
  import FilesView from "./lib/views/FilesView.svelte";
  import MetadataView from "./lib/views/MetadataView.svelte";
  import ReaderView from "./lib/views/ReaderView.svelte";
  import PlaceholderView from "./lib/views/PlaceholderView.svelte";
  import ScriptsView from "./lib/views/ScriptsView.svelte";
  import SettingsView from "./lib/views/SettingsView.svelte";
  import FindView from "./lib/views/FindView.svelte";
  import { find } from "./lib/find/find.svelte";
  import { settings } from "./lib/settings.svelte";
  import { formatAllFiles } from "./lib/format/formatBook.ts";
  import { media } from "./lib/media.svelte";
  import { AUDIO_EXTENSION_LIST, CONVERTIBLE_EXTENSIONS, VIDEO_EXTENSION_LIST } from "./lib/util";
  import Toasts from "./lib/Toasts.svelte";
  import Dialog from "./lib/Dialog.svelte";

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
    const { open } = await import("@tauri-apps/plugin-dialog");
    const path = await open({
      multiple: false,
      filters: [
        { name: "Books, documents, audio and video", extensions: ["epub", ...CONVERTIBLE_EXTENSIONS, ...AUDIO_EXTENSION_LIST, ...VIDEO_EXTENSION_LIST] },
        { name: "EPUB", extensions: ["epub"] },
        { name: "Documents and Kindle books", extensions: CONVERTIBLE_EXTENSIONS },
        { name: "Audio", extensions: AUDIO_EXTENSION_LIST },
        { name: "Video", extensions: VIDEO_EXTENSION_LIST },
        { name: "Text files", extensions: ["txt", "json", "md", "css", "xml", "opf", "ncx", "xhtml", "html", "js", "ts", "yaml", "yml", "svg"] },
        { name: "All files", extensions: ["*"] },
      ],
    });
    if (typeof path === "string") await store.openAny(path);
  }

  // Menu items are defined in src-tauri/src/lib.rs and arrive here as "menu" events.
  const RECENT_PREFIX = "recent:";

  function handleMenu(id: string) {
    if (id === "new") run(() => store.createNew());
    else if (id === "open") run(openWithDialog);
    else if (id === "save") run(() => store.save());
    else if (id === "save_as") run(() => store.saveAs());
    else if (id === "export_txt") run(() => store.exportText());
    else if (id === "export_mobi") run(() => store.exportMobi());
    else if (id === "run_script") ui.setView("scripts");
    else if (id === "format") store.requestFormat();
    else if (id === "format_all") run(() => formatAllFiles());
    else if (id === "find") {
      ui.setView("find");
      find.requestFocus();
    }
    else if (id.startsWith(RECENT_PREFIX)) run(() => store.openAny(id.slice(RECENT_PREFIX.length)));
  }

  // Keyboard shortcuts run here, in the page, with the same actions as the menu. The native menu
  // accelerators are not used: WebView2 handles Ctrl+S itself, so they did not fire reliably.
  function handleShortcut(event: KeyboardEvent) {
    // A key the focused editor already handled (such as Ctrl+S in a script) is not repeated here.
    if (event.defaultPrevented) return;
    const key = event.key.toLowerCase();
    if (event.altKey && event.shiftKey && key === "f") {
      event.preventDefault();
      store.requestFormat();
      return;
    }
    if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
    if (key === "s") {
      event.preventDefault();
      run(() => (event.shiftKey ? store.saveAs() : store.save()));
    } else if (key === "o" && !event.shiftKey) {
      event.preventDefault();
      run(openWithDialog);
    } else if (key === "n" && !event.shiftKey) {
      event.preventDefault();
      run(() => store.createNew());
    } else if (key === "f" && event.shiftKey) {
      event.preventDefault();
      ui.setView("find");
      find.requestFocus();
    }
  }

  onMount(() => {
    const unlisten = listen<string>("menu", (event) => handleMenu(event.payload));
    window.addEventListener("keydown", handleShortcut);
    // Formatter settings are read before the first format can run.
    run(() => settings.load());

    // Tauri prevents the close by default for async handlers; only allow it when safe.
    const unlistenClose = getCurrentWindow().onCloseRequested(async (event) => {
      if (store.saving) {
        // Closing now would stop the save partway. Cancel it and wait, so the file is left intact.
        const { ask } = await import("@tauri-apps/plugin-dialog");
        const quit = await ask("A save is in progress. Cancel it and quit?", {
          title: "SpineWriter",
          kind: "warning",
        });
        if (!quit) {
          event.preventDefault();
          return;
        }
        await api.cancelSave();
        await store.idle();
      }
      if (!store.anyDirty) return;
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
      if (path) await store.openAny(path);
    });

    return () => {
      window.removeEventListener("keydown", handleShortcut);
      unlisten.then((fn) => fn());
      unlistenClose.then((fn) => fn());
    };
  });

  // Window title shows the book name, with a dot when there are unsaved changes.
  $effect(() => {
    // Book name (with a dot for unsaved edits), else the audio title, else the app name.
    const title = store.book
      ? `${store.anyDirty ? "• " : ""}${store.title} — SpineWriter`
      : media.info
        ? `${media.info.title} — SpineWriter`
        : "SpineWriter";
    void getCurrentWindow().setTitle(title);
  });
</script>

<div class="app">
  <Rail />

  <div class="workspace">
    <div class="view">
      {#if ui.view === "files"}
        <FilesView />
      {:else if ui.view === "metadata"}
        <MetadataView />
      {:else if ui.view === "reader"}
        <ReaderView />
      {:else if ui.view === "find"}
        <FindView />
      {:else if ui.view === "scripts"}
        <ScriptsView />
      {:else if ui.view === "claude"}
        <PlaceholderView title="Claude" text="Ask Claude about this book. Coming soon." />
      {:else}
        <SettingsView />
      {/if}
    </div>

    {#if store.error}
      <div class="status-error" role="alert">
        {store.error}
        <button class="dismiss" onclick={() => (store.error = null)}>Dismiss</button>
      </div>
    {/if}
  </div>
</div>

<Toasts />
<Dialog />

<style>
  .app {
    display: flex;
    height: 100vh;
  }

  .workspace {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .view {
    flex: 1;
    min-height: 0;
    display: flex;
    min-width: 0;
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
