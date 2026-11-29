<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../api";
  import { store } from "../state.svelte";
  import { runner } from "../scripts/runner.svelte";

  let folder = $state("");
  let names = $state<string[]>([]);
  let selected = $state<string | null>(null);
  let source = $state("");
  let newName = $state("");
  let error = $state<string | null>(null);

  const canRun = $derived(store.book !== null && !runner.running);

  async function refresh(): Promise<void> {
    try {
      folder = await api.scriptsDir();
      names = await api.listScripts();
      if (selected && !names.includes(selected)) selected = null;
      error = null;
    } catch (e) {
      error = String(e);
    }
  }

  async function select(name: string): Promise<void> {
    selected = name;
    try {
      source = await api.readScript(name);
      error = null;
    } catch (e) {
      source = "";
      error = String(e);
    }
  }

  async function create(): Promise<void> {
    const name = newName.trim();
    if (!name) return;
    try {
      const created = await api.newScript(name);
      newName = "";
      await refresh();
      await select(created);
    } catch (e) {
      error = String(e);
    }
  }

  async function chooseFolder(): Promise<void> {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const path = await open({ directory: true, multiple: false });
    if (typeof path !== "string") return;
    try {
      folder = await api.setScriptsDir(path);
      selected = null;
      await refresh();
    } catch (e) {
      error = String(e);
    }
  }

  /** Reads the script again so the run uses what is on disk now. */
  async function run(dryRun: boolean): Promise<void> {
    if (!selected) return;
    try {
      const text = await api.readScript(selected);
      runner.start(selected, text, dryRun);
    } catch (e) {
      error = String(e);
    }
  }

  onMount(refresh);
</script>

<div class="scripts">
  <aside class="list">
    <header>
      <span class="label">Scripts</span>
      <button onclick={refresh} title="Reload the list">Refresh</button>
    </header>

    <ul>
      {#each names as name (name)}
        <li>
          <button class="item" class:active={selected === name} onclick={() => select(name)}>{name}</button>
        </li>
      {:else}
        <li class="empty">No scripts yet.</li>
      {/each}
    </ul>

    <form class="new" onsubmit={(e) => { e.preventDefault(); void create(); }}>
      <input placeholder="new-script" aria-label="New script name" bind:value={newName} />
      <button type="submit" disabled={!newName.trim()}>New</button>
    </form>

    <div class="folder">
      <span class="label">Folder</span>
      <code title={folder}>{folder}</code>
      <button onclick={chooseFolder}>Choose folder…</button>
    </div>
  </aside>

  <section class="main">
    {#if selected}
      <header>
        <span class="name">{selected}</span>
        <div class="actions">
          <button onclick={() => run(true)} disabled={!canRun} title="Run without applying the changes">Dry run</button>
          <button class="primary" onclick={() => run(false)} disabled={!canRun}>Run</button>
          {#if runner.running}
            <button onclick={() => runner.cancel()} disabled={runner.applying}>Cancel</button>
          {/if}
        </div>
      </header>

      {#if !store.book}
        <p class="hint">Open an EPUB to run this script on it.</p>
      {:else if runner.running}
        <p class="hint">Running on {store.title}. The window stays usable while it runs.</p>
      {:else}
        <p class="hint">Runs on {store.title}. Changes become unsaved edits, so you can review them before saving.</p>
      {/if}

      <pre class="source">{source}</pre>

      <div class="log-head">
        <span class="label">Log</span>
        {#if runner.log.length > 0}
          <button onclick={() => (runner.log = [])} disabled={runner.running}>Clear</button>
        {/if}
      </div>
      <div class="log" aria-live="polite">
        {#each runner.log as line, i (i)}
          <div class="line {line.level}">{line.text}</div>
        {:else}
          <div class="line muted">Nothing has run yet.</div>
        {/each}
      </div>
    {:else}
      <p class="hint">Choose a script on the left. Scripts are TypeScript files; edit them in your own editor, and the Run button uses the saved file.</p>
    {/if}

    {#if error}
      <p class="error" role="alert">{error}</p>
    {/if}
  </section>
</div>

<style>
  .scripts {
    flex: 1;
    min-width: 0;
    display: flex;
    background: #1e1e1e;
    color: #d4d4d4;
  }

  .list {
    width: 240px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    border-right: 1px solid #3c3c3c;
    background: #252526;
  }

  .main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    padding: 12px 14px;
    gap: 8px;
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .list header {
    padding: 10px 10px 6px;
  }

  .label {
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: #9d9d9d;
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 4px 6px;
    flex: 1;
    overflow: auto;
  }

  .item {
    width: 100%;
    text-align: left;
    border: 1px solid transparent;
    background: transparent;
    padding: 4px 6px;
    font-family: Consolas, monospace;
    font-size: 12px;
  }

  .item.active {
    border-color: #007acc;
    background: #37373d;
  }

  .empty {
    color: #858585;
    font-size: 12px;
    padding: 6px;
  }

  .new {
    display: flex;
    gap: 4px;
    padding: 6px 8px;
    border-top: 1px solid #3c3c3c;
  }

  .new input {
    flex: 1;
    min-width: 0;
  }

  .folder {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px 8px 10px;
    border-top: 1px solid #3c3c3c;
    font-size: 12px;
  }

  .folder code {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: #9d9d9d;
  }

  .name {
    font-family: Consolas, monospace;
    font-size: 14px;
  }

  .actions {
    display: flex;
    gap: 6px;
  }

  .hint {
    margin: 0;
    color: #9d9d9d;
    font-size: 12px;
  }

  .source {
    flex: 1;
    min-height: 120px;
    margin: 0;
    overflow: auto;
    padding: 10px;
    background: #181818;
    border: 1px solid #3c3c3c;
    border-radius: 4px;
    font-family: Consolas, monospace;
    font-size: 12px;
    line-height: 1.5;
    white-space: pre;
  }

  .log-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .log {
    height: 190px;
    overflow: auto;
    padding: 8px 10px;
    background: #181818;
    border: 1px solid #3c3c3c;
    border-radius: 4px;
    font-family: Consolas, monospace;
    font-size: 12px;
  }

  .line {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .line.error {
    color: #f48771;
  }

  .muted {
    color: #858585;
  }

  .error {
    margin: 0;
    color: #f48771;
    font-size: 12px;
  }
</style>
