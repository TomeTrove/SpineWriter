<script lang="ts">
  import { store } from "../state.svelte";
  import { isEditable } from "../util";
  import Tree from "../Tree.svelte";
  import Tabs from "../Tabs.svelte";
  import Editor from "../Editor.svelte";
  import ImageView from "../ImageView.svelte";
  import AudioView from "./AudioView.svelte";
  import VideoView from "./VideoView.svelte";
  import { isExternalName } from "../files/external";
</script>

<div class="files">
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
      {#if store.active !== null && isExternalName(store.active)}
        <Editor />
      {:else if !store.book}
        <div class="empty">Open an EPUB from the File menu to start editing.</div>
      {:else if store.activeEntry}
        {@const entry = store.activeEntry}
        {@const saved = store.archiveName(entry.name)}
        {#if isEditable(entry.kind)}
          <Editor />
        {:else if entry.kind === "image"}
          <ImageView name={entry.name} />
        {:else if !saved && (entry.kind === "audio" || entry.kind === "video")}
          <div class="empty">Save to preview this file.</div>
        {:else if entry.kind === "audio" && saved}
          <AudioView name={saved} size={entry.size} />
        {:else if entry.kind === "video" && saved}
          <VideoView name={saved} size={entry.size} />
        {:else}
          <div class="empty">Binary file · {entry.size.toLocaleString()} bytes · not editable</div>
        {/if}
      {:else}
        <div class="empty">Select a file in the sidebar.</div>
      {/if}
    </div>
  </section>
</div>

<style>
  .files {
    flex: 1;
    display: flex;
    min-width: 0;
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
</style>
