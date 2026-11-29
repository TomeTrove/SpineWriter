<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import type { EntryInfo } from "./api";
  import { store } from "./state.svelte";
  import { dialogs } from "./dialogs.svelte";
  import { runner } from "./scripts/runner.svelte";
  import { notify } from "./notify.svelte";
  import { baseName } from "./util";
  import { dirOf, isChapterPath, joinPath, validatePath } from "./files/paths";

  interface Folder {
    dir: string;
    files: string[];
  }

  type Row = { kind: "folder"; dir: string } | { kind: "file"; name: string };

  // Folders with their files in reading order (spine first, then by name).
  function groupByFolder(entries: EntryInfo[], spine: string[], emptyFolders: string[]): Folder[] {
    const order = new Map(spine.map((name, i) => [name, i]));
    const folders = new Map<string, string[]>();
    for (const entry of entries) {
      const dir = dirOf(entry.name);
      folders.set(dir, [...(folders.get(dir) ?? []), entry.name]);
    }
    for (const dir of emptyFolders) if (!folders.has(dir)) folders.set(dir, []);
    return [...folders]
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([dir, files]) => ({
        dir,
        files: files.sort((a, b) => {
          const oa = order.get(a) ?? Infinity;
          const ob = order.get(b) ?? Infinity;
          return oa - ob || a.localeCompare(b);
        }),
      }));
  }

  const folders = $derived(groupByFolder(store.entries, store.spineNow, store.emptyFolders));
  const spine = $derived(new Set(store.spineNow));
  const rows = $derived(
    folders.flatMap((folder): Row[] => {
      const out: Row[] = [{ kind: "folder", dir: folder.dir }];
      if (!collapsed[folder.dir]) for (const name of folder.files) out.push({ kind: "file", name });
      return out;
    }),
  );
  const fileNames = $derived(rows.flatMap((row) => (row.kind === "file" ? [row.name] : [])));
  const hasBook = $derived(store.book !== null);
  const structural = $derived(store.files !== null || store.emptyFolders.length > 0);

  let collapsed = $state<Record<string, boolean>>({});
  const selected = new SvelteSet<string>();
  let anchor: string | null = null;
  let dragging: string[] = [];
  let dropTarget = $state<string | null>(null);
  let menu = $state<{ x: number; y: number } | null>(null);

  // ---------------------------------------------------------------- selection

  function selectOnly(name: string): void {
    selected.clear();
    selected.add(name);
    anchor = name;
  }

  function toggle(name: string): void {
    if (selected.has(name)) selected.delete(name);
    else selected.add(name);
    anchor = name;
  }

  function selectRange(to: string): void {
    const from = anchor ?? to;
    const a = fileNames.indexOf(from);
    const b = fileNames.indexOf(to);
    if (a < 0 || b < 0) return selectOnly(to);
    selected.clear();
    for (const name of fileNames.slice(Math.min(a, b), Math.max(a, b) + 1)) selected.add(name);
  }

  function onFileClick(event: MouseEvent, name: string): void {
    if (event.shiftKey) selectRange(name);
    else if (event.ctrlKey || event.metaKey) toggle(name);
    else {
      selectOnly(name);
      store.openFile(name);
    }
  }

  /** Ctrl+click on a folder selects every file in it. A plain click opens or closes it. */
  function onFolderClick(event: MouseEvent, folder: Folder): void {
    if (event.ctrlKey || event.metaKey) {
      selected.clear();
      for (const name of folder.files) selected.add(name);
      anchor = folder.files[0] ?? null;
    } else {
      collapsed[folder.dir] = !collapsed[folder.dir];
    }
  }

  function onFileContext(event: MouseEvent, name: string): void {
    event.preventDefault();
    if (!selected.has(name)) selectOnly(name);
    menu = { x: event.clientX, y: event.clientY };
  }

  /** Right-click anywhere in the tree (folders and empty space too) opens the menu. */
  function onTreeContext(event: MouseEvent): void {
    event.preventDefault();
    menu = { x: event.clientX, y: event.clientY };
  }

  /** Folder that new files go into: the selected file's folder, else the package folder. */
  function currentDir(): string {
    const first = [...selected][0];
    if (first) return dirOf(first);
    return dirOf(store.book?.opf_path ?? "");
  }

  function busy(): boolean {
    if (runner.running) {
      notify.warning("Wait for the script to finish before changing files.");
      return true;
    }
    return false;
  }

  // ---------------------------------------------------------------- actions

  async function moveSelected(): Promise<void> {
    if (busy() || selected.size === 0) return;
    const names = [...selected];
    if (names.length === 1) {
      const to = await dialogs.prompt(
        "Rename or move",
        "New path in the book. Folders that do not exist yet are created.",
        names[0],
        "Move",
      );
      if (to === null || to === names[0]) return;
      await store.moveFiles(new Map([[names[0], to]]));
      return;
    }
    const folder = await dialogs.prompt(
      `Move ${names.length} files`,
      "Destination folder in the book (blank for the top level).",
      dirOf(names[0]),
      "Move",
    );
    if (folder === null) return;
    let dir = "";
    if (folder.trim() !== "") {
      const checked = validatePath(folder);
      if (!checked.ok) {
        notify.warning(checked.error);
        return;
      }
      dir = checked.path;
    }
    await store.moveFiles(new Map(names.map((name) => [name, joinPath(dir, baseName(name))])));
  }

  async function deleteSelected(): Promise<void> {
    if (busy() || selected.size === 0) return;
    const names = [...selected];
    const links = await store.linksTo(names);
    const detail = [
      ...names.filter((n) => store.dirty.has(n)).map((n) => `Unsaved edits to ${baseName(n)} are lost.`),
      ...links.map((link) => `${link.file} links to "${link.href}"`),
    ];
    const title = names.length === 1 ? `Delete ${baseName(names[0])}?` : `Delete ${names.length} files?`;
    const message =
      links.length > 0
        ? `${links.length} link(s) in other files will be left broken:`
        : "The files are removed when you save.";
    const ok = await dialogs.confirm(title, message, detail, "Delete", true);
    if (!ok) return;
    if (await store.deleteFiles(names, { confirmed: true })) selected.clear();
  }

  async function newChapter(): Promise<void> {
    if (busy()) return;
    const dir = currentDir();
    const number = fileNames.filter((n) => isChapterPath(n)).length + 1;
    const path = await dialogs.prompt(
      "New chapter",
      "Path of the new chapter. It is added to the reading order and linked to the stylesheet.",
      joinPath(dir, `chapter-${number}.xhtml`),
      "Create",
    );
    if (path === null) return;
    await store.createChapter(path);
  }

  async function newFile(): Promise<void> {
    if (busy()) return;
    const path = await dialogs.prompt(
      "New file",
      "Path of the new text file (any extension, such as .css or .xhtml).",
      joinPath(currentDir(), "new-file.css"),
      "Create",
    );
    if (path === null) return;
    await store.createText(path, "", isChapterPath(path));
  }

  async function newFolder(): Promise<void> {
    if (busy()) return;
    const path = await dialogs.prompt("New folder", "Folder path in the book.", currentDir(), "Create");
    if (path === null) return;
    store.createFolder(path);
  }

  async function addFiles(): Promise<void> {
    if (busy() || !hasBook) return;
    const { open } = await import("@tauri-apps/plugin-dialog");
    const picked = await open({ multiple: true, title: "Add files to the book" });
    const paths = Array.isArray(picked) ? picked : typeof picked === "string" ? [picked] : [];
    if (paths.length === 0) return;
    const folder = await dialogs.prompt(
      "Add to folder",
      "Folder in the book for the new files (blank for the top level).",
      currentDir(),
      "Add",
    );
    if (folder === null) return;
    await store.addFromDisk(paths, folder);
  }

  async function moveInto(names: string[], dir: string): Promise<void> {
    const moves = new Map(
      names.filter((n) => dirOf(n) !== dir).map((n) => [n, joinPath(dir, baseName(n))] as [string, string]),
    );
    if (moves.size > 0) await store.moveFiles(moves);
  }

  async function discardAll(): Promise<void> {
    const ok = await dialogs.confirm(
      "Discard all unsaved changes?",
      "This reopens the book as it is on disk. Text edits and file changes are lost.",
      [],
      "Discard",
      true,
    );
    if (ok) await store.discardAll();
  }

  // ------------------------------------------------------------ drag and drop

  function onDragStart(event: DragEvent, name: string): void {
    if (!selected.has(name)) selectOnly(name);
    dragging = [...selected];
    event.dataTransfer?.setData("text/plain", dragging.join("\n"));
    if (event.dataTransfer) event.dataTransfer.effectAllowed = "move";
  }

  function onDragEnd(): void {
    dragging = [];
    dropTarget = null;
  }

  function onFolderDragOver(event: DragEvent, dir: string): void {
    if (dragging.length === 0) return;
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "move";
    dropTarget = dir;
  }

  function onFolderDrop(event: DragEvent, dir: string): void {
    event.preventDefault();
    const names = dragging;
    onDragEnd();
    if (busy()) return;
    void moveInto(names, dir);
  }

  // ---------------------------------------------------------------- keys and menus

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === "Delete") {
      event.preventDefault();
      void deleteSelected();
    } else if (event.key === "F2") {
      event.preventDefault();
      void moveSelected();
    } else if (event.key === "Escape") {
      menu = null;
    } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "a") {
      event.preventDefault();
      selected.clear();
      for (const name of fileNames) selected.add(name);
    }
  }

  function runFromMenu(action: () => void): void {
    menu = null;
    action();
  }

  /** How a file differs from the saved book, for its tree marker. */
  function pendingMark(name: string): { mark: string; title: string } | null {
    const origin = store.files?.[name];
    if (!origin) return null;
    if (origin.kind === "text") return { mark: "+", title: "New, not saved yet" };
    if (origin.kind === "disk") return { mark: "+", title: `From ${origin.path}, copied on save` };
    if (origin.name !== name) return { mark: "→", title: `Moved from ${origin.name}` };
    return null;
  }
</script>

<svelte:window onclick={() => (menu = null)} />

{#if structural}
  <div class="pending" role="status">
    <span>File changes are written on Save.</span>
    <button type="button" onclick={discardAll}>Discard</button>
  </div>
{/if}

<div
  role="tree"
  class="tree"
  aria-label="Files in EPUB"
  tabindex="0"
  onkeydown={onKeydown}
  oncontextmenu={onTreeContext}
>
  {#each folders as folder (folder.dir)}
    <button
      class="folder"
      class:drop={dropTarget === folder.dir}
      onclick={(e) => onFolderClick(e, folder)}
      ondragover={(e) => onFolderDragOver(e, folder.dir)}
      ondragleave={() => (dropTarget = null)}
      ondrop={(e) => onFolderDrop(e, folder.dir)}
    >
      <span class="chevron">{collapsed[folder.dir] ? "▸" : "▾"}</span>
      {folder.dir || "/"}
    </button>
    {#if !collapsed[folder.dir]}
      {#each folder.files as name (name)}
        {@const pending = pendingMark(name)}
        <button
          class="file"
          class:active={store.active === name}
          class:selected={selected.has(name)}
          class:dirty={store.dirty.has(name)}
          title={name}
          draggable="true"
          onclick={(e) => onFileClick(e, name)}
          oncontextmenu={(e) => onFileContext(e, name)}
          ondragstart={(e) => onDragStart(e, name)}
          ondragend={onDragEnd}
        >
          <span class="spine-mark">{spine.has(name) ? "•" : ""}</span>
          <span class="name">{baseName(name)}</span>
          {#if pending}
            <span class="pending-mark" title={pending.title}>{pending.mark}</span>
          {/if}
        </button>
      {/each}
    {/if}
  {/each}
</div>

{#if menu}
  <div class="menu" style="left: {menu.x}px; top: {menu.y}px" role="menu">
    <button type="button" role="menuitem" disabled={selected.size === 0} onclick={() => runFromMenu(moveSelected)}>
      Rename or move <kbd>F2</kbd>
    </button>
    <button type="button" role="menuitem" class="danger" disabled={selected.size === 0} onclick={() => runFromMenu(deleteSelected)}>
      Delete <kbd>Del</kbd>
    </button>
    <hr />
    <button type="button" role="menuitem" disabled={!hasBook} onclick={() => runFromMenu(newChapter)}>New chapter</button>
    <button type="button" role="menuitem" disabled={!hasBook} onclick={() => runFromMenu(newFile)}>New file</button>
    <button type="button" role="menuitem" disabled={!hasBook} onclick={() => runFromMenu(newFolder)}>New folder</button>
    <button type="button" role="menuitem" disabled={!hasBook} onclick={() => runFromMenu(addFiles)}>Add files from disk…</button>
  </div>
{/if}

<style>
  .pending {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 4px 8px;
    background: #3b3520;
    color: #cca700;
    font-size: 11px;
  }

  .tree {
    padding: 4px 0;
    outline: none;
  }

  .tree button {
    display: flex;
    align-items: center;
    width: 100%;
    gap: 4px;
    padding: 3px 8px;
    border: none;
    border-radius: 0;
    background: transparent;
    text-align: left;
    white-space: nowrap;
    overflow: hidden;
  }

  .tree button:hover {
    background: #2a2d2e;
  }

  .folder {
    font-weight: 600;
    color: #cccccc;
  }

  .folder.drop {
    outline: 1px dashed #007acc;
    outline-offset: -1px;
  }

  .chevron {
    width: 1em;
    color: #9d9d9d;
  }

  .file {
    padding-left: 22px;
    color: #d4d4d4;
    user-select: none;
  }

  .file.selected {
    background: #04395e;
  }

  .file.active {
    background: #37373d;
  }

  .file.active.selected {
    background: #094771;
  }

  .spine-mark {
    width: 1em;
    color: #4ec9b0;
  }

  .pending-mark {
    margin-left: auto;
    padding: 0 4px;
    color: #cca700;
  }

  .file.dirty .name::after {
    content: " •";
    color: #e2c08d;
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .menu {
    position: fixed;
    z-index: 40;
    display: flex;
    flex-direction: column;
    min-width: 180px;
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
  }

  .menu button:hover:not(:disabled) {
    background: #04395e;
  }

  .menu button:disabled {
    color: #6e6e6e;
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

  .danger {
    color: #f48771;
  }
</style>
