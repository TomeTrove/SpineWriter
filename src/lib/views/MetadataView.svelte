<script lang="ts">
  import { store } from "../state.svelte";
  import MetadataSummary from "../metadata/MetadataSummary.svelte";
  import MetadataEditor from "../metadata/MetadataEditor.svelte";

  /** False shows the book's details; true shows the form. */
  let editing = $state(false);

  // Another book (or none) shows the details again, not the form it was left on.
  let lastBook: string | null = null;
  $effect(() => {
    const path = store.book?.path ?? null;
    if (path !== lastBook) {
      lastBook = path;
      editing = false;
    }
  });
</script>

{#if !store.book}
  <div class="empty">Open an EPUB from the File menu to see its metadata.</div>
{:else}
  <div class="page">
    <header>
      <h2>Metadata</h2>
      <button type="button" class="toggle" onclick={() => (editing = !editing)}>
        {editing ? "Done" : "Edit"}
      </button>
    </header>
    <div class="body">
      {#if editing}
        <MetadataEditor />
      {:else}
        <MetadataSummary />
      {/if}
    </div>
  </div>
{/if}

<style>
  .empty {
    margin: auto;
    color: #6e6e6e;
  }

  .page {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  /* Matches the Reader's toolbar: a full-width strip, the title centred, the button at the right. */
  header {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px 8px;
    background: #252526;
    border-bottom: 1px solid #3c3c3c;
    box-sizing: border-box;
  }

  h2 {
    flex: 1;
    margin: 0;
    font-size: 13px;
    font-weight: 600;
    text-align: center;
    color: #d4d4d4;
  }

  header button {
    padding: 3px 10px;
  }

  .body {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .body > :global(.scroller) {
    flex: 1;
  }
</style>
