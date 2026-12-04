<script lang="ts">
  import { onMount, tick } from "svelte";
  import type { EditorView } from "@codemirror/view";
  import { api } from "../api";
  import { store } from "../state.svelte";
  import { runner } from "../scripts/runner.svelte";
  import { notify } from "../notify.svelte";
  import { dialogs } from "../dialogs.svelte";
  import { createView, makeScriptState } from "../cm";
  import { entryFor, loadGraph } from "../scripts/modules";

  let names = $state<string[]>([]);
  let selected = $state<string | null>(null);
  /** The script's text as it is on disk, and as it is in the editor now. */
  let saved = $state("");
  let current = $state("");

  /** One line of the scripts tree: a folder, or a script. `path` is its path in the scripts folder. */
  type TreeNode = { name: string; path: string; folder: boolean; children: TreeNode[] };

  /** The scripts as a nested tree: folders first, then files, each sorted by name. */
  const tree = $derived.by(() => {
    const root: TreeNode = { name: "", path: "", folder: true, children: [] };
    for (const name of names) {
      const parts = name.split("/");
      let parent = root;
      parts.slice(0, -1).forEach((part, i) => {
        const path = parts.slice(0, i + 1).join("/");
        let folder = parent.children.find((c) => c.folder && c.name === part);
        if (!folder) {
          folder = { name: part, path, folder: true, children: [] };
          parent.children.push(folder);
        }
        parent = folder;
      });
      parent.children.push({ name: parts[parts.length - 1], path: name, folder: false, children: [] });
    }
    const sort = (node: TreeNode): void => {
      node.children.sort((a, b) => (a.folder === b.folder ? a.name.localeCompare(b.name) : a.folder ? -1 : 1));
      node.children.forEach(sort);
    };
    sort(root);
    return root.children;
  });

  /** Folders the user has opened or closed, by path. Until then, plain folders start open and packages start closed. */
  let toggled = $state<Record<string, boolean>>({});

  /** A folder is a package when it holds a main.ts. */
  const isPackage = (node: TreeNode): boolean => node.children.some((c) => !c.folder && c.name === "main.ts");

  /** Whether a folder's contents are hidden. */
  const isCollapsed = (node: TreeNode): boolean => toggled[node.path] ?? isPackage(node);

  const toggle = (node: TreeNode): void => {
    toggled[node.path] = !isCollapsed(node);
  };

  /** The rows to show, top to bottom, with each row's depth. Collapsed folders hide what is inside. */
  const rows = $derived.by(() => {
    const out: { node: TreeNode; depth: number }[] = [];
    const walk = (nodes: TreeNode[], depth: number): void => {
      for (const node of nodes) {
        out.push({ node, depth });
        if (node.folder && !isCollapsed(node)) walk(node.children, depth + 1);
      }
    };
    walk(tree, 0);
    return out;
  });
  let error = $state<string | null>(null);
  /** The editor's element, and its view (created while the element is shown). */
  let host = $state<HTMLElement | undefined>();
  let view: EditorView | undefined;

  /** The file Run starts for the selected file: itself, its package's main.ts, or null for a module. */
  const entry = $derived(selected ? entryFor(selected, names) : null);
  const canRun = $derived(store.book !== null && !runner.running && entry !== null);
  const dirty = $derived(selected !== null && current !== saved);

  // Creates the editor when its element appears, and removes it when the element goes.
  $effect(() => {
    const element = host;
    if (!element) return;
    const created = createView(element);
    view = created;
    return () => {
      created.destroy();
      if (view === created) view = undefined;
    };
  });

  async function refresh(): Promise<void> {
    try {
      names = await api.listScripts();
      if (selected && !names.includes(selected)) selected = null;
      error = null;
    } catch (e) {
      error = String(e);
    }
  }

  /** Asks before throwing away edits that were not saved. True when it is safe to go on. */
  async function keepEditsOrDiscard(): Promise<boolean> {
    if (!dirty) return true;
    return (await dialogs.confirm(
      "Discard changes?",
      `"${selected}" has changes that were not saved.`,
      [],
      "Discard",
      true,
    ));
  }

  /** Shows a script in the editor, with its text from disk. */
  async function select(name: string): Promise<void> {
    if (name !== selected && !(await keepEditsOrDiscard())) return;
    selected = name;
    await load(name);
  }

  /** Reads a script from disk into the editor. */
  async function load(name: string): Promise<void> {
    try {
      const text = await api.readScript(name);
      saved = text;
      current = text;
      await tick();
      const state = await makeScriptState(text, (s) => (current = s.doc.toString()), () => void save());
      view?.setState(state);
      error = null;
    } catch (e) {
      error = String(e);
    }
  }

  /** Writes the editor's text to the script file. Returns false if it could not be saved. */
  async function save(): Promise<boolean> {
    if (!selected) return false;
    try {
      await api.writeScript(selected, current);
      saved = current;
      error = null;
      notify.success(`Saved ${selected}`);
      return true;
    } catch (e) {
      error = String(e);
      notify.error(`Could not save ${selected}: ${e}`);
      return false;
    }
  }

  /** Throws away the editor's changes and shows the script as it is on disk. */
  async function revert(): Promise<void> {
    if (!selected || !dirty) return;
    if (!(await dialogs.confirm("Revert?", `Discard the changes to "${selected}" and show the saved script?`, [], "Revert", true))) {
      return;
    }
    await load(selected);
  }

  /** Saves any changes first, so the run uses exactly the text shown. */
  async function run(dryRun: boolean): Promise<void> {
    if (!selected || !entry) return;
    if (dirty && !(await save())) return;
    try {
      // The entry and every module it imports, as they are on disk after the save.
      const graph = await loadGraph(entry, api.readScript);
      runner.start(graph.entry, graph.modules, dryRun);
    } catch (e) {
      error = String(e);
    }
  }

  /** The folder the selected script is in ("" for the top level, or when nothing is selected). */
  const selectedFolder = $derived(selected && selected.includes("/") ? selected.slice(0, selected.lastIndexOf("/")) : "");

  /**
   * The right-click menu: the folder it was opened on ("" for the top level), the script it was
   * opened on (null when it was not a script), and where it sits.
   */
  let menu = $state<{ folder: string; script: string | null; x: number; y: number } | null>(null);

  function openMenu(event: MouseEvent, folder: string, script: string | null = null): void {
    event.preventDefault();
    event.stopPropagation();
    menu = { folder, script, x: event.clientX, y: event.clientY };
  }

  /** Asks before deleting a script file, then deletes it. Folders and other scripts are kept. */
  async function deleteScript(name: string): Promise<void> {
    menu = null;
    const confirmed = await dialogs.confirm(
      "Delete script",
      `Delete "${name}"? This cannot be undone.`,
      [],
      "Delete",
      true,
    );
    if (!confirmed) return;
    try {
      await api.deleteScript(name);
      if (selected === name) {
        selected = null;
        saved = "";
        current = "";
      }
      await refresh();
    } catch (e) {
      error = String(e);
    }
  }

  /** Asks for a name, then creates a one-off script in the folder (folder/name). */
  async function newScript(folder: string): Promise<void> {
    menu = null;
    const name = await dialogs.prompt(
      "New script",
      "Name of the new script. Use a name ending in .ts (the .ts is added if missing).",
      folder ? `${folder}/` : "",
      "Create",
    );
    if (name === null || name.trim() === "") return;
    try {
      const created = await api.newScript(name.trim());
      await refresh();
      await select(created);
    } catch (e) {
      error = String(e);
    }
  }

  /** Asks for a name, then creates a package (a folder with a main.ts) in the folder. */
  async function newPackage(folder: string): Promise<void> {
    menu = null;
    const name = await dialogs.prompt(
      "New package",
      "Name of the new package folder. Its main.ts is created inside it.",
      folder ? `${folder}/` : "",
      "Create",
    );
    if (name === null || name.trim() === "") return;
    try {
      const created = await api.newPackage(name.trim());
      await refresh();
      await select(created);
    } catch (e) {
      error = String(e);
    }
  }

  onMount(refresh);
</script>

<svelte:window onclick={() => (menu = null)} onkeydown={(e) => e.key === "Escape" && (menu = null)} />

{#if menu}
  <div class="menu" style:left="{menu.x}px" style:top="{menu.y}px" role="menu">
    {#if menu.script !== null}
      <button type="button" role="menuitem" class="danger" onclick={() => deleteScript(menu!.script!)}>Delete script…</button>
    {:else}
      <button type="button" role="menuitem" onclick={() => newScript(menu!.folder)}>New script…</button>
      <button type="button" role="menuitem" onclick={() => newPackage(menu!.folder)}>New package…</button>
    {/if}
  </div>
{/if}

<div class="scripts">
  <aside class="list">
    <header>
      <span class="label">Scripts</span>
      <button onclick={refresh} title="Reload the list">Refresh</button>
    </header>

    <ul class="tree" oncontextmenu={(e) => openMenu(e, selectedFolder)}>
      {#each rows as { node, depth } (node.path + (node.folder ? "/" : ""))}
        {#if node.folder && isPackage(node)}
          <li>
            <div
              role="group"
              aria-label={node.name}
              class="package-row"
              class:active={selected === `${node.path}/main.ts`}
              style:padding-left="{6 + depth * 14}px"
              oncontextmenu={(e) => openMenu(e, node.path)}
            >
              <button
                type="button"
                class="toggle"
                aria-label={`${isCollapsed(node) ? "Expand" : "Collapse"} ${node.name}`}
                aria-expanded={!isCollapsed(node)}
                onclick={() => toggle(node)}
              >
                <span aria-hidden="true">{isCollapsed(node) ? "▸" : "▾"}</span>
              </button>
              <button
                type="button"
                class="package-name"
                title="Open main.ts"
                onclick={() => select(`${node.path}/main.ts`)}
              >
                <span class="folder-name">{node.name}</span>
                <span class="badge" title="Package: runs its main.ts">package</span>
              </button>
            </div>
          </li>
        {:else if node.folder}
          <li>
            <button
              type="button"
              class="folder-row"
              style:padding-left="{6 + depth * 14}px"
              aria-expanded={!isCollapsed(node)}
              oncontextmenu={(e) => openMenu(e, node.path)}
              onclick={() => toggle(node)}
            >
              <span class="chevron" aria-hidden="true">{isCollapsed(node) ? "▸" : "▾"}</span>
              <span class="folder-name">{node.name}</span>
            </button>
          </li>
        {:else}
          <li>
            <button
              class="item"
              class:active={selected === node.path}
              style:padding-left="{22 + depth * 14}px"
              oncontextmenu={(e) => openMenu(e, selectedFolder, node.path)}
              onclick={() => select(node.path)}
            >{node.name}</button>
          </li>
        {/if}
      {/each}
      {#if names.length === 0}
        <li class="empty">No scripts yet.</li>
      {/if}
    </ul>

  </aside>
  <section class="main">
    {#if selected}
      <header>
        <span class="name">{selected}{dirty ? " •" : ""}</span>
        <div class="actions">
          <button onclick={() => save()} disabled={!dirty} title="Save the script (Ctrl+S)">Save</button>
          <button onclick={revert} disabled={!dirty} title="Show the script as it is saved">Revert</button>
          <button onclick={() => run(true)} disabled={!canRun} title="Run without applying the changes">Dry run</button>
          <button class="primary" onclick={() => run(false)} disabled={!canRun}>Run</button>
          {#if runner.running}
            <button onclick={() => runner.cancel()} disabled={runner.applying}>Cancel</button>
          {/if}
        </div>
      </header>

      {#if entry === null}
        <p class="hint">This file is a module. It runs through its folder's main.ts, so open that file to run it.</p>
      {:else if !store.book}
        <p class="hint">No book is open, so a run is not available. You can still edit and save the script.</p>
      {:else if runner.running}
        <p class="hint">Running on {store.title}. The window stays usable while it runs.</p>
      {:else}
        <p class="hint">Runs on {store.title}. Changes become unsaved edits, so you can review them before saving.</p>
      {/if}

      <div class="editor" bind:this={host}></div>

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
      <p class="hint">Choose a script on the left to edit it here. Ctrl+S saves it, and Run saves it before running.</p>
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

  .menu {
    position: fixed;
    z-index: 50;
    display: flex;
    flex-direction: column;
    min-width: 170px;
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

  .menu button:hover {
    background: #04395e;
    color: #ffffff;
  }

  .menu button.danger {
    color: #f48771;
  }

  .menu button.danger:hover {
    background: #5a1d1d;
    color: #ffffff;
  }

  .folder-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 4px;
    border: none;
    background: transparent;
    padding: 3px 6px;
    text-align: left;
    color: #cccccc;
    font-size: 12px;
  }

  .folder-row:hover {
    background: #2a2d2e;
  }

  .chevron {
    width: 10px;
    color: #9d9d9d;
  }

  .folder-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .package-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 2px;
    box-sizing: border-box;
    padding-right: 6px;
    border: 1px solid transparent;
    color: #cccccc;
    font-size: 12px;
  }

  .package-row:hover {
    background: #2a2d2e;
  }

  .package-row.active {
    border-color: #007acc;
    background: #37373d;
  }

  .package-row .toggle {
    flex-shrink: 0;
    border: none;
    background: transparent;
    padding: 3px 4px;
    color: #9d9d9d;
    font-size: 12px;
  }

  .package-name {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    border: none;
    background: transparent;
    padding: 3px 0;
    text-align: left;
    color: inherit;
    font: inherit;
    font-size: 12px;
  }

  .badge {
    padding: 0 5px;
    border-radius: 3px;
    background: #094771;
    color: #cfe8ff;
    font-size: 10px;
    text-transform: lowercase;
  }

  .tree .item {
    display: block;
  }

  .empty {
    color: #858585;
    font-size: 12px;
    padding: 6px;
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

  .editor {
    flex: 1;
    min-height: 160px;
    display: flex;
    overflow: hidden;
    border: 1px solid #3c3c3c;
    border-radius: 4px;
  }

  .editor :global(.cm-editor) {
    flex: 1;
    min-width: 0;
    height: 100%;
    font-family: Consolas, monospace;
    font-size: 12px;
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
