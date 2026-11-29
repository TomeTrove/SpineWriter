<script lang="ts">
  // Text files from outside the book that are open as tabs. Each can be saved to its own place on
  // disk, or added to the book (which turns its tab into the book's file).
  import { store } from "../state.svelte";
  import { dialogs } from "../dialogs.svelte";
  import { externalPath, isExternalName, tabLabels } from "../files/external";

  const externals = $derived(store.tabs.filter(isExternalName));
  const labels = $derived(tabLabels(store.tabs));

  async function openFile(): Promise<void> {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const picked = await open({ multiple: false, title: "Open a text file" });
    if (typeof picked === "string") await store.openExternal(picked);
  }

  /** The file whose right-click menu is open, and where the menu sits. */
  let menu = $state<{ name: string; x: number; y: number } | null>(null);

  function openMenu(event: MouseEvent, name: string): void {
    event.preventDefault();
    menu = { name, x: event.clientX, y: event.clientY };
  }

  async function addToBook(name: string): Promise<void> {
    menu = null;
    const folder = await dialogs.prompt(
      "Add to folder",
      "Folder in the book for this file (blank for the top level).",
      "",
      "Add",
    );
    if (folder === null) return;
    await store.addExternalToBook(name, folder.trim());
  }
</script>

<div class="external">
  <div class="head">
    <span class="title">Open files</span>
    <button type="button" onclick={openFile}>Open file…</button>
  </div>

  {#if externals.length === 0}
    <p class="hint">Text files you open (such as settings.json) appear here.</p>
  {:else}
    <ul>
      {#each externals as name (name)}
        <li class:active={store.active === name} title={externalPath(name)} oncontextmenu={(e) => openMenu(e, name)}>
          <button type="button" class="file" onclick={() => store.activate(name)}>
            {labels.get(name)}{store.isDirty(name) ? " •" : ""}
          </button>
          <button type="button" class="small" aria-label="Close {labels.get(name)}" onclick={() => store.closeTab(name)}>×</button>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<svelte:window onclick={() => (menu = null)} onkeydown={(e) => e.key === "Escape" && (menu = null)} />

{#if menu}
  <div class="menu" style:left="{menu.x}px" style:top="{menu.y}px" role="menu">
    <button
      type="button"
      role="menuitem"
      disabled={!store.book}
      title={store.book ? "Copy this file into the book; its tab becomes the book's file" : "Open a book first"}
      onclick={() => addToBook(menu!.name)}>Add to book…</button
    >
    <button
      type="button"
      role="menuitem"
      onclick={() => {
        const name = menu!.name;
        menu = null;
        store.closeTab(name);
      }}>Close</button
    >
  </div>
{/if}

<style>
  .external {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
    border-bottom: 1px solid #3c3c3c;
    color: #d4d4d4;
    font-size: 12px;
  }

  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .title {
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: #9d9d9d;
  }

  .hint {
    margin: 0;
    color: #9d9d9d;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  li {
    display: flex;
    align-items: center;
    gap: 4px;
    border-radius: 3px;
  }

  li.active {
    background: #37373d;
  }

  .file {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    text-align: left;
    border: none;
    background: transparent;
    color: inherit;
    padding: 3px 4px;
  }

  .small {
    padding: 2px 6px;
    font-size: 11px;
  }

  .menu {
    position: fixed;
    z-index: 50;
    display: flex;
    flex-direction: column;
    min-width: 180px;
    padding: 4px 0;
    background: #252526;
    border: 1px solid #454545;
    border-radius: 3px;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.45);
  }

  .menu button {
    padding: 5px 12px;
    border: none;
    border-radius: 0;
    background: transparent;
    color: #d4d4d4;
    text-align: left;
    font: inherit;
    font-size: 12px;
  }

  .menu button:hover:not(:disabled) {
    background: #04395e;
    color: #ffffff;
  }

  .menu button:disabled {
    color: #6e6e6e;
  }
</style>
