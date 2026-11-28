<script lang="ts">
  import { store } from "./state.svelte";
  import { baseName } from "./util";
  import type { EntryInfo } from "./api";

  interface Folder {
    dir: string;
    files: EntryInfo[];
  }

  // Groups entries by folder. Spine files come first within each folder, in reading order.
  function groupByFolder(entries: EntryInfo[], spine: string[]): Folder[] {
    const order = new Map(spine.map((name, i) => [name, i]));
    const folders = new Map<string, EntryInfo[]>();
    for (const entry of entries) {
      const slash = entry.name.lastIndexOf("/");
      const dir = slash < 0 ? "" : entry.name.slice(0, slash);
      const list = folders.get(dir) ?? [];
      list.push(entry);
      folders.set(dir, list);
    }
    return [...folders]
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([dir, files]) => ({
        dir,
        files: files.sort((a, b) => {
          const oa = order.get(a.name) ?? Infinity;
          const ob = order.get(b.name) ?? Infinity;
          return oa - ob || a.name.localeCompare(b.name);
        }),
      }));
  }

  const folders = $derived(groupByFolder(store.book?.entries ?? [], store.book?.spine ?? []));
  const spine = $derived(new Set(store.book?.spine ?? []));

  let collapsed = $state<Record<string, boolean>>({});
</script>

<nav class="tree" aria-label="Files in EPUB">
  {#each folders as folder (folder.dir)}
    <button class="folder" onclick={() => (collapsed[folder.dir] = !collapsed[folder.dir])}>
      <span class="chevron">{collapsed[folder.dir] ? "▸" : "▾"}</span>
      {folder.dir || "/"}
    </button>
    {#if !collapsed[folder.dir]}
      {#each folder.files as file (file.name)}
        <button
          class="file"
          class:active={store.active === file.name}
          class:dirty={store.dirty.has(file.name)}
          title={file.name}
          onclick={() => store.openFile(file.name)}
        >
          <span class="spine-mark">{spine.has(file.name) ? "•" : ""}</span>
          <span class="name">{baseName(file.name)}</span>
        </button>
      {/each}
    {/if}
  {/each}
</nav>

<style>
  .tree {
    padding: 4px 0;
  }

  button {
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

  button:hover {
    background: #2a2d2e;
  }

  .folder {
    font-weight: 600;
    color: #cccccc;
  }

  .chevron {
    width: 1em;
    color: #9d9d9d;
  }

  .file {
    padding-left: 22px;
    color: #d4d4d4;
  }

  .file.active {
    background: #37373d;
  }

  .spine-mark {
    width: 1em;
    color: #4ec9b0;
  }

  .file.dirty .name::after {
    content: " •";
    color: #e2c08d;
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
