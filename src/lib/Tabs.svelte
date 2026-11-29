<script lang="ts">
  import { store } from "./state.svelte";
  import { tabLabels, externalPath, isExternalName } from "./files/external";
  import { baseName } from "./util";

  // Labels show the file name; two tabs with the same name get their folder too.
  const labels = $derived(tabLabels(store.tabs));

  /** The external tab whose right-click menu is open, and where the menu sits. */
  let menu = $state<{ name: string; x: number; y: number } | null>(null);

  function openMenu(event: MouseEvent, name: string): void {
    if (!isExternalName(name)) return;
    event.preventDefault();
    menu = { name, x: event.clientX, y: event.clientY };
  }

  async function addToBook(name: string): Promise<void> {
    menu = null;
    await store.addExternalWithPrompt(name);
  }
</script>

<div class="tabs" role="tablist">
  {#each store.tabs as name (name)}
    <div class="tab" class:active={store.active === name} role="tab" tabindex="0" aria-selected={store.active === name}
      title={isExternalName(name) ? externalPath(name) : name}
      onclick={() => store.activate(name)}
      oncontextmenu={(e) => openMenu(e, name)}
      onkeydown={(e) => e.key === "Enter" && store.activate(name)}
    >
      <span class="label">{labels.get(name) ?? baseName(name)}{store.isDirty(name) ? " •" : ""}</span>
      <button
        class="close"
        aria-label="Close {labels.get(name) ?? baseName(name)}"
        onclick={(e) => {
          e.stopPropagation();
          store.closeTab(name);
        }}>×</button
      >
    </div>
  {/each}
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
  .tabs {
    display: flex;
    overflow-x: auto;
    background: #252526;
    border-bottom: 1px solid #3c3c3c;
    min-height: 32px;
  }

  .tab {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 6px 0 12px;
    border-right: 1px solid #3c3c3c;
    color: #9d9d9d;
    cursor: pointer;
    white-space: nowrap;
  }

  .tab.active {
    background: #1e1e1e;
    color: #ffffff;
    border-top: 2px solid #007acc;
  }

  .close {
    padding: 0 4px;
    border: none;
    background: transparent;
    color: inherit;
    line-height: 1;
  }

  .close:hover {
    background: #3c3c3c;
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
