<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import { api, type ClipboardFile, type EntryInfo } from "./api";
  import { store } from "./state.svelte";
  import { dialogs } from "./dialogs.svelte";
  import { runner } from "./scripts/runner.svelte";
  import { notify } from "./notify.svelte";
  import { baseName } from "./util";
  import { dirOf, freeCopyName, freeFolderCopy, isChapterPath, isInside, joinPath, pastedName, validatePath } from "./files/paths";

  /** A folder in the nested tree: its path, its subfolders, and the files directly inside it. */
  interface TreeNode {
    path: string;
    children: Map<string, TreeNode>;
    files: string[];
  }

  /** One line of the tree as shown: a folder or a file, indented by its depth. */
  type VisibleRow =
    | { kind: "folder"; path: string; name: string; depth: number }
    | { kind: "file"; name: string; depth: number };

  /** One selected thing: a file, or a folder (its path prefix). */
  type Item = { kind: "file" | "folder"; path: string };

  /** Builds the nested folder tree from the book's files and the empty folders. */
  function buildTree(entries: EntryInfo[], emptyFolders: string[]): TreeNode {
    const root: TreeNode = { path: "", children: new Map(), files: [] };
    const folderNode = (dir: string): TreeNode => {
      let node = root;
      let path = "";
      for (const segment of dir === "" ? [] : dir.split("/")) {
        path = path ? `${path}/${segment}` : segment;
        let child = node.children.get(segment);
        if (!child) {
          child = { path, children: new Map(), files: [] };
          node.children.set(segment, child);
        }
        node = child;
      }
      return node;
    };
    for (const entry of entries) folderNode(dirOf(entry.name)).files.push(entry.name);
    for (const dir of emptyFolders) folderNode(dir);
    return root;
  }

  /**
   * The rows to show, top to bottom: each folder, then its subfolders and files (files in
   * reading order, spine first). Collapsed folders hide what is inside them.
   */
  function visibleRows(root: TreeNode, spineOrder: Map<string, number>, closed: Record<string, boolean>): VisibleRow[] {
    const out: VisibleRow[] = [];
    const walk = (node: TreeNode, depth: number) => {
      out.push({ kind: "folder", path: node.path, name: node.path === "" ? "/" : baseName(node.path), depth });
      if (closed[node.path]) return;
      const subfolders = [...node.children.values()].sort((a, b) => baseName(a.path).localeCompare(baseName(b.path)));
      for (const child of subfolders) walk(child, depth + 1);
      const files = [...node.files].sort((a, b) => {
        const oa = spineOrder.get(a) ?? Infinity;
        const ob = spineOrder.get(b) ?? Infinity;
        return oa - ob || a.localeCompare(b);
      });
      for (const name of files) out.push({ kind: "file", name, depth: depth + 1 });
    };
    walk(root, 0);
    return out;
  }

  let collapsed = $state<Record<string, boolean>>({});
  const spineOrder = $derived(new Map(store.spineNow.map((name, i) => [name, i])));
  const tree = $derived(buildTree(store.entries, store.emptyFolders));
  const spine = $derived(new Set(store.spineNow));
  const visible = $derived(visibleRows(tree, spineOrder, collapsed));
  const fileNames = $derived(visible.flatMap((row) => (row.kind === "file" ? [row.name] : [])));
  const hasBook = $derived(store.book !== null);
  const structural = $derived(store.files !== null || store.emptyFolders.length > 0);

  const selected = new SvelteSet<string>();
  const selectedFolders = new SvelteSet<string>();
  let anchor: string | null = null;
  let dragging: Item[] = [];
  let dropTarget = $state<string | null>(null);
  let menu = $state<{ x: number; y: number } | null>(null);
  /** The row being renamed in place, or null. */
  let renaming = $state<Item | null>(null);
  let renameValue = $state("");
  /** The tree element; keyboard shortcuts only work while it has focus. */
  let treeEl = $state<HTMLElement | undefined>();

  // ---------------------------------------------------------------- selection

  function clearSelection(): void {
    selected.clear();
    selectedFolders.clear();
  }

  function selectOnly(name: string): void {
    clearSelection();
    selected.add(name);
    anchor = name;
  }

  function selectFolderOnly(dir: string): void {
    clearSelection();
    selectedFolders.add(dir);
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
    clearSelection();
    for (const name of fileNames.slice(Math.min(a, b), Math.max(a, b) + 1)) selected.add(name);
  }

  function onFileClick(event: MouseEvent, name: string): void {
    if (event.shiftKey) selectRange(name);
    else if (event.ctrlKey || event.metaKey) {
      selectedFolders.clear();
      toggle(name);
    } else {
      selectOnly(name);
      store.openFile(name);
    }
  }

  /** Clicking a folder's name selects it (Ctrl+click adds it to the selection). The chevron opens and closes it. */
  function onFolderNameClick(event: MouseEvent, dir: string): void {
    if (dir === "") return;
    if (event.ctrlKey || event.metaKey) {
      if (selectedFolders.has(dir)) selectedFolders.delete(dir);
      else selectedFolders.add(dir);
    } else {
      selectFolderOnly(dir);
    }
  }

  function toggleFolder(dir: string): void {
    collapsed[dir] = !collapsed[dir];
  }

  function onFileContext(event: MouseEvent, name: string): void {
    event.preventDefault();
    if (!selected.has(name)) selectOnly(name);
    menu = { x: event.clientX, y: event.clientY };
  }

  function onFolderContext(event: MouseEvent, dir: string): void {
    event.preventDefault();
    if (dir !== "" && !selectedFolders.has(dir)) selectFolderOnly(dir);
    menu = { x: event.clientX, y: event.clientY };
  }

  /** Right-click anywhere in the tree (empty space too) opens the menu. */
  function onTreeContext(event: MouseEvent): void {
    event.preventDefault();
    menu = { x: event.clientX, y: event.clientY };
  }

  /** The selection as items: selected files, and selected folders. */
  function selectedItems(): Item[] {
    return [
      ...[...selected].map((path): Item => ({ kind: "file", path })),
      ...[...selectedFolders].map((path): Item => ({ kind: "folder", path })),
    ];
  }

  /** Every file the selection covers: the selected files plus all files inside selected folders. */
  function selectedFiles(): string[] {
    const names = new Set<string>(selected);
    for (const dir of selectedFolders) {
      for (const name of store.entries.map((e) => e.name)) if (isInside(name, dir)) names.add(name);
    }
    return [...names];
  }

  /** Folder that new files go into: the selected file's or folder's, else the package folder. */
  function currentDir(): string {
    const first = selectedItems()[0];
    if (first) return first.kind === "folder" ? first.path : dirOf(first.path);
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

  /** Renames the one selected item in place: its row becomes a text box. */
  function startRename(): void {
    if (busy()) return;
    const items = selectedItems();
    if (items.length !== 1) {
      notify.info("Select one item to rename, or use Move to….");
      return;
    }
    renaming = items[0];
    renameValue = baseName(items[0].path);
  }

  function cancelRename(): void {
    renaming = null;
    renameValue = "";
    keepFocus();
  }

  /** Puts keyboard focus back on the tree, e.g. after a rename box or a dialog has closed. */
  function keepFocus(): void {
    queueMicrotask(() => treeEl?.focus());
  }

  /** Commits the in-place rename. A refused name keeps the text box open so it can be fixed. */
  async function commitRename(): Promise<void> {
    if (!renaming) return;
    const item = renaming;
    const name = renameValue.trim();
    if (name === "" || name === baseName(item.path)) {
      cancelRename();
      return;
    }
    if (/[\\/]/.test(name)) {
      notify.warning("A name cannot contain / or \\. Use Move to… to put it in another folder.");
      return;
    }
    const to = joinPath(dirOf(item.path), name);
    const ok =
      item.kind === "file"
        ? await store.moveFiles(new Map([[item.path, to]]))
        : await store.moveFolders(new Map([[item.path, to]]));
    if (!ok) return;
    cancelRename();
    if (item.kind === "file") selectOnly(to);
    else selectFolderOnly(to);
  }

  /** Focuses the rename box and selects the file name without its extension. */
  function focusStem(node: HTMLInputElement, stem: number) {
    node.focus();
    node.setSelectionRange(0, stem);
  }

  function stemLength(name: string): number {
    const dot = name.lastIndexOf(".");
    return dot > 0 ? dot : name.length;
  }

  /** Moves the given items into `dir`, keeping each one's last name. */
  async function moveItems(items: Item[], dir: string): Promise<void> {
    const folderItems = items.filter((i) => i.kind === "folder");
    const fileItems = items.filter((i) => i.kind === "file");
    for (const folder of folderItems) {
      if (isInside(dir, folder.path)) {
        notify.warning(`"${baseName(folder.path)}" cannot be moved into itself.`);
        return;
      }
    }
    // Files inside a moved folder move with it, so they are left out of the file moves.
    const looseFiles = fileItems.filter((f) => !folderItems.some((d) => isInside(f.path, d.path)));
    const fileMoves = new Map(
      looseFiles
        .filter((f) => dirOf(f.path) !== dir)
        .map((f): [string, string] => [f.path, joinPath(dir, baseName(f.path))]),
    );
    const folderMovesMap = new Map(
      folderItems
        .filter((d) => dirOf(d.path) !== dir)
        .map((d): [string, string] => [d.path, joinPath(dir, baseName(d.path))]),
    );
    if (folderMovesMap.size > 0) await store.moveFolders(folderMovesMap);
    if (fileMoves.size > 0) await store.moveFiles(fileMoves);
    clearSelection();
  }

  /** Moves the selection to a folder the user types (blank = top level). */
  async function moveSelected(): Promise<void> {
    if (busy()) return;
    const items = selectedItems();
    if (items.length === 0) return;
    const folder = await dialogs.prompt(
      items.length === 1 ? `Move ${baseName(items[0].path)}` : `Move ${items.length} items`,
      "Destination folder in the book (blank for the top level).",
      dirOf(items[0].path),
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
    await moveItems(items, dir);
    keepFocus();
  }

  async function deleteSelected(): Promise<void> {
    if (busy()) return;
    const items = selectedItems();
    if (items.length === 0) return;
    const names = selectedFiles();
    const folderPaths = [...selectedFolders];
    if (folderPaths.includes("")) {
      notify.warning("The top level cannot be deleted.");
      return;
    }
    const links = names.length > 0 ? await store.linksTo(names) : [];
    const detail = [
      ...names.filter((n) => store.dirty.has(n)).map((n) => `Unsaved edits to ${baseName(n)} are lost.`),
      ...links.map((link) => `${link.file} links to "${link.href}"`),
    ];
    const title =
      items.length === 1
        ? `Delete ${baseName(items[0].path)}?`
        : `Delete ${items.length} items?`;
    const message =
      links.length > 0
        ? `${links.length} link(s) in other files will be left broken:`
        : names.length > 0
          ? `${names.length} file(s) are removed when you save.`
          : "The empty folders are removed.";
    const ok = await dialogs.confirm(title, message, detail, "Delete", true);
    if (!ok) return;
    if (names.length > 0) await store.deleteFiles(names, { confirmed: true });
    store.forgetFolders(folderPaths);
    clearSelection();
    keepFocus();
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

  // -------------------------------------------------------------- copy and paste

  /** Whether a name is taken in the book: a file, a folder, or one of the names `extra` holds. */
  function takenPath(extra: Set<string>): { has(path: string): boolean } {
    const names = new Set(store.entries.map((e) => e.name));
    return { has: (path: string) => names.has(path) || extra.has(path) || store.folderExists(path) };
  }

  /** The files on the system clipboard (copied in Explorer or Finder); none when they cannot be read. */
  async function systemFiles(): Promise<ClipboardFile[]> {
    try {
      return await api.clipboardFiles();
    } catch {
      return [];
    }
  }

  /** Copy: remembers the selection, and the system clipboard's files, so Paste can tell which is newer. */
  async function copySelected(): Promise<void> {
    const items = selectedItems();
    if (items.length === 0) return;
    if (items.some((i) => i.kind === "folder" && i.path === "")) {
      notify.warning("The top level cannot be copied.");
      return;
    }
    const osFiles = (await systemFiles()).map((f) => f.path);
    store.treeClipboard = { items, osFiles };
    notify.info(`Copied ${items.length === 1 ? baseName(items[0].path) : `${items.length} items`}. Paste into a folder with Ctrl+V.`);
  }

  /** Paste: the files copied in Explorer if they are newer than the tree's copy, else the tree's copy. */
  async function pasteHere(): Promise<void> {
    if (busy() || !hasBook) return;
    const dir = currentDir();
    const osFiles = await systemFiles();
    const clip = store.treeClipboard;
    const key = (paths: string[]) => [...paths].sort().join("\n");
    const newerOnSystem = osFiles.length > 0 && (!clip || key(clip.osFiles) !== key(osFiles.map((f) => f.path)));
    if (newerOnSystem) {
      await pasteSystemFiles(osFiles, dir);
      return;
    }
    if (!clip || clip.items.length === 0) {
      notify.info("Nothing to paste. Copy files in the tree or in Explorer first.");
      return;
    }
    const planned = new Set<string>();
    const taken = takenPath(planned);
    const fileCopies = new Map<string, string>();
    const folderCopies = new Map<string, string>();
    for (const item of clip.items.filter((i) => i.kind === "file")) {
      const to = pastedName(item.path, dir, taken);
      planned.add(to);
      fileCopies.set(item.path, to);
    }
    for (const item of clip.items.filter((i) => i.kind === "folder")) {
      const own = joinPath(dir, baseName(item.path));
      const to = taken.has(own) ? freeFolderCopy(item.path, dir, taken) : own;
      planned.add(to);
      folderCopies.set(item.path, to);
    }
    await copyPlanned(fileCopies, folderCopies);
  }

  /** Duplicate: copies the selection beside itself, under copy names. */
  async function duplicateSelected(): Promise<void> {
    if (busy()) return;
    const items = selectedItems();
    if (items.length === 0) return;
    if (items.some((i) => i.kind === "folder" && i.path === "")) {
      notify.warning("The top level cannot be copied.");
      return;
    }
    const planned = new Set<string>();
    const taken = takenPath(planned);
    const fileCopies = new Map<string, string>();
    const folderCopies = new Map<string, string>();
    for (const item of items) {
      if (item.kind === "file") {
        const to = freeCopyName(baseName(item.path), dirOf(item.path), taken);
        planned.add(to);
        fileCopies.set(item.path, to);
      } else {
        const to = freeFolderCopy(item.path, dirOf(item.path), taken);
        planned.add(to);
        folderCopies.set(item.path, to);
      }
    }
    await copyPlanned(fileCopies, folderCopies);
  }

  /** Copies the planned files and folders, then selects what was made. Stops at the first refusal. */
  async function copyPlanned(fileCopies: Map<string, string>, folderCopies: Map<string, string>): Promise<void> {
    const created: string[] = [];
    if (fileCopies.size > 0) {
      const names = await store.copyFiles(fileCopies);
      if (names === null) return;
      created.push(...names);
    }
    if (folderCopies.size > 0) {
      const names = await store.copyFolders(folderCopies);
      if (names === null) return;
      created.push(...names);
    }
    selectCreated(created);
  }

  /** Pastes files copied in the system's file manager into `dir`. A folder is renamed if its name is taken. */
  async function pasteSystemFiles(osFiles: ClipboardFile[], dir: string): Promise<void> {
    const planned = new Set<string>();
    const taken = takenPath(planned);
    const newTop = new Map<string, string>();
    const files = osFiles.map((file) => {
      const slash = file.relative.indexOf("/");
      if (slash < 0) return { disk: file.path, rel: file.relative };
      const top = file.relative.slice(0, slash);
      if (!newTop.has(top)) {
        const own = joinPath(dir, top);
        const name = taken.has(own) ? baseName(freeFolderCopy(top, dir, taken)) : top;
        planned.add(joinPath(dir, name));
        newTop.set(top, name);
      }
      return { disk: file.path, rel: `${newTop.get(top)}${file.relative.slice(slash)}` };
    });
    const names = await store.pasteFromDisk(files, dir);
    if (names !== null) selectCreated(names);
  }

  /** Selects the given files (the copies just made) and gives the tree the keyboard again. */
  function selectCreated(names: string[]): void {
    clearSelection();
    for (const name of names) selected.add(name);
    keepFocus();
  }

  // ------------------------------------------------------------ drag and drop

  function startDrag(event: DragEvent, item: Item): void {
    const isSelected = item.kind === "file" ? selected.has(item.path) : selectedFolders.has(item.path);
    if (!isSelected) {
      if (item.kind === "file") selectOnly(item.path);
      else selectFolderOnly(item.path);
    }
    dragging = selectedItems();
    event.dataTransfer?.setData("text/plain", dragging.map((i) => i.path).join("\n"));
    if (event.dataTransfer) event.dataTransfer.effectAllowed = "move";
  }

  function endDrag(): void {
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
    const items = dragging;
    endDrag();
    if (busy()) return;
    void moveItems(items, dir);
  }

  // ---------------------------------------------------------------- keys and menus

  function onKeydown(event: KeyboardEvent): void {
    // While a row is being renamed, its text box handles the keys.
    if (renaming) return;
    if ((event.ctrlKey || event.metaKey) && !event.altKey) {
      const key = event.key.toLowerCase();
      if (key === "c" || key === "v" || key === "d") {
        event.preventDefault();
        if (key === "c") void copySelected();
        else if (key === "v") void pasteHere();
        else void duplicateSelected();
        return;
      }
    }
    if (event.key === "Delete") {
      event.preventDefault();
      void deleteSelected();
    } else if (event.key === "F2") {
      event.preventDefault();
      startRename();
    } else if (event.key === "Escape") {
      menu = null;
    } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "a") {
      event.preventDefault();
      clearSelection();
      for (const name of fileNames) selected.add(name);
    }
  }

  function onRenameKeydown(event: KeyboardEvent): void {
    if (event.key === "Enter") {
      event.preventDefault();
      void commitRename();
    } else if (event.key === "Escape") {
      event.preventDefault();
      cancelRename();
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

  const selectionCount = $derived(selected.size + selectedFolders.size);
  const canRename = $derived(selectionCount === 1);
  const canChangeSelection = $derived(selectionCount > 0 && !selectedFolders.has(""));
  /** Whether a folder row is the one being renamed. */
  function isRenamingFolder(dir: string): boolean {
    return renaming?.kind === "folder" && renaming.path === dir;
  }
  function isRenamingFile(name: string): boolean {
    return renaming?.kind === "file" && renaming.path === name;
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
  bind:this={treeEl}
  class="tree"
  aria-label="Files in EPUB"
  tabindex="0"
  onkeydown={onKeydown}
  oncontextmenu={onTreeContext}
>
  {#each visible as row (row.kind + ":" + (row.kind === "folder" ? row.path : row.name))}
    {#if row.kind === "folder"}
      {#if isRenamingFolder(row.path)}
        <div class="row editing folder" style="--depth: {row.depth}">
          <span class="chevron">{collapsed[row.path] ? "▸" : "▾"}</span>
          <input
            class="rename"
            aria-label="New folder name"
            bind:value={renameValue}
            onkeydown={onRenameKeydown}
            onblur={() => void commitRename()}
            use:focusStem={baseName(row.path).length}
          />
        </div>
      {:else}
        <button
          class="folder"
          style="--depth: {row.depth}"
          class:selected={selectedFolders.has(row.path)}
          class:drop={dropTarget === row.path}
          draggable={row.path !== "" ? "true" : "false"}
          title={row.path || "/"}
          onclick={(e) => onFolderNameClick(e, row.path)}
          ondblclick={() => toggleFolder(row.path)}
          oncontextmenu={(e) => onFolderContext(e, row.path)}
          ondragstart={(e) => startDrag(e, { kind: "folder", path: row.path })}
          ondragend={endDrag}
          ondragover={(e) => onFolderDragOver(e, row.path)}
          ondragleave={() => (dropTarget = null)}
          ondrop={(e) => onFolderDrop(e, row.path)}
        >
          <span
            class="chevron"
            role="presentation"
            onclick={(e) => {
              e.stopPropagation();
              toggleFolder(row.path);
            }}>{collapsed[row.path] ? "▸" : "▾"}</span
          >
          {row.name}
        </button>
      {/if}
    {:else}
      {@const name = row.name}
      {@const pending = pendingMark(name)}
      {#if isRenamingFile(name)}
        <div class="row editing file" style="--depth: {row.depth}">
          <span class="spine-mark">{spine.has(name) ? "•" : ""}</span>
          <input
            class="rename"
            aria-label="New file name"
            bind:value={renameValue}
            onkeydown={onRenameKeydown}
            onblur={() => void commitRename()}
            use:focusStem={stemLength(baseName(name))}
          />
        </div>
      {:else}
        <button
          class="file"
          style="--depth: {row.depth}"
          class:active={store.active === name}
          class:selected={selected.has(name)}
          class:dirty={store.dirty.has(name)}
          title={name}
          draggable="true"
          onclick={(e) => onFileClick(e, name)}
          oncontextmenu={(e) => onFileContext(e, name)}
          ondragstart={(e) => startDrag(e, { kind: "file", path: name })}
          ondragend={endDrag}
        >
          <span class="spine-mark">{spine.has(name) ? "•" : ""}</span>
          <span class="name">{baseName(name)}</span>
          {#if pending}
            <span class="pending-mark" title={pending.title}>{pending.mark}</span>
          {/if}
        </button>
      {/if}
    {/if}
  {/each}
</div>

{#if menu}
  <div class="menu" style="left: {menu.x}px; top: {menu.y}px" role="menu">
    <button type="button" role="menuitem" disabled={!canRename} onclick={() => runFromMenu(startRename)}>
      Rename <kbd>F2</kbd>
    </button>
    <button type="button" role="menuitem" disabled={!canChangeSelection} onclick={() => runFromMenu(copySelected)}>
      Copy <kbd>Ctrl C</kbd>
    </button>
    <button type="button" role="menuitem" disabled={!hasBook} onclick={() => runFromMenu(pasteHere)}>
      Paste <kbd>Ctrl V</kbd>
    </button>
    <button type="button" role="menuitem" disabled={!canChangeSelection} onclick={() => runFromMenu(duplicateSelected)}>
      Duplicate <kbd>Ctrl D</kbd>
    </button>
    <button type="button" role="menuitem" disabled={!canChangeSelection} onclick={() => runFromMenu(moveSelected)}>
      Move to…
    </button>
    <button
      type="button"
      role="menuitem"
      class="danger"
      disabled={!canChangeSelection}
      onclick={() => runFromMenu(deleteSelected)}
    >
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

  .row.editing {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
  }

  /* Indentation follows the folder depth; the rules are scoped so they beat .tree button. */
  .tree .folder {
    padding-left: calc(8px + var(--depth, 0) * 14px);
  }

  .tree .file,
  .tree .row.editing {
    padding-left: calc(8px + var(--depth, 0) * 14px);
  }

  .rename {
    flex: 1;
    min-width: 0;
    font: inherit;
    font-size: 13px;
    padding: 1px 4px;
    color: #ffffff;
    background: #3c3c3c;
    border: 1px solid #007acc;
    border-radius: 2px;
  }

  .folder {
    font-weight: 600;
    color: #cccccc;
  }

  .folder.selected {
    background: #04395e;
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
