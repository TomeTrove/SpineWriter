<script lang="ts">
  import { store } from "./state.svelte";
  import { baseName } from "./util";
</script>

<div class="tabs" role="tablist">
  {#each store.tabs as name (name)}
    <div class="tab" class:active={store.active === name} role="tab" tabindex="0" aria-selected={store.active === name}
      title={name}
      onclick={() => store.activate(name)}
      onkeydown={(e) => e.key === "Enter" && store.activate(name)}
    >
      <span class="label">{baseName(name)}{store.dirty.has(name) ? " •" : ""}</span>
      <button
        class="close"
        aria-label="Close {baseName(name)}"
        onclick={(e) => {
          e.stopPropagation();
          store.closeTab(name);
        }}>×</button
      >
    </div>
  {/each}
</div>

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
</style>
