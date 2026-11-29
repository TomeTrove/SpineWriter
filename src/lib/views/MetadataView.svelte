<script lang="ts">
  import { store } from "../state.svelte";
  import { api, type Metadata } from "../api";

  let meta = $state<Metadata | null>(null);
  let error = $state<string | null>(null);
  // True while this view writes the OPF, so the form isn't reloaded over the user's input.
  let writing = false;

  $effect(() => {
    const book = store.book;
    void store.revision;
    if (!book) {
      meta = null;
      return;
    }
    if (writing) return;
    load(book.opf_path);
  });

  async function load(opfPath: string) {
    try {
      meta = await api.parseMetadata(await store.currentText(opfPath));
      error = null;
    } catch (e) {
      error = String(e);
    }
  }

  /** Writes the form back into the OPF as an ordinary edit. Called when a field is committed. */
  async function commit() {
    if (!meta || !store.book) return;
    const path = store.book.opf_path;
    try {
      const opf = await store.currentText(path);
      const updated = await api.applyMetadata(opf, $state.snapshot(meta) as Metadata);
      if (updated !== opf) {
        writing = true;
        try {
          await store.setText(path, updated);
        } finally {
          writing = false;
        }
      }
      error = null;
    } catch (e) {
      error = String(e);
    }
  }

  function addRow(list: string[]) {
    list.push("");
  }

  function removeRow(list: string[], index: number) {
    list.splice(index, 1);
    commit();
  }
</script>

{#if !store.book}
  <div class="empty">Open an EPUB from the File menu to edit its metadata.</div>
{:else if meta}
  <form class="form" onsubmit={(e) => e.preventDefault()}>
    <h2>Metadata</h2>

    <label>
      <span>Title</span>
      <input type="text" bind:value={meta.title} onchange={commit} />
    </label>

    <fieldset>
      <legend>Authors</legend>
      {#each meta.creators as _creator, i (i)}
        <div class="row">
          <input type="text" bind:value={meta.creators[i]} onchange={commit} aria-label="Author {i + 1}" />
          <button type="button" onclick={() => removeRow(meta!.creators, i)} aria-label="Remove author">×</button>
        </div>
      {/each}
      <button type="button" class="add" onclick={() => addRow(meta!.creators)}>Add author</button>
    </fieldset>

    <div class="two-up">
      <label>
        <span>Language</span>
        <input type="text" bind:value={meta.language} onchange={commit} placeholder="en" />
      </label>
      <label>
        <span>Publication date</span>
        <input type="text" bind:value={meta.date} onchange={commit} placeholder="2024-01-31" />
      </label>
    </div>

    <label>
      <span>Publisher</span>
      <input type="text" bind:value={meta.publisher} onchange={commit} />
    </label>

    <fieldset>
      <legend>Subjects</legend>
      {#each meta.subjects as _subject, i (i)}
        <div class="row">
          <input type="text" bind:value={meta.subjects[i]} onchange={commit} aria-label="Subject {i + 1}" />
          <button type="button" onclick={() => removeRow(meta!.subjects, i)} aria-label="Remove subject">×</button>
        </div>
      {/each}
      <button type="button" class="add" onclick={() => addRow(meta!.subjects)}>Add subject</button>
    </fieldset>

    <label>
      <span>Description</span>
      <textarea rows="5" bind:value={meta.description} onchange={commit}></textarea>
    </label>

    <label>
      <span>Rights</span>
      <input type="text" bind:value={meta.rights} onchange={commit} />
    </label>

    <label>
      <span>Identifier (read-only)</span>
      <input type="text" value={meta.identifier} readonly />
    </label>

    {#if error}
      <p class="error" role="alert">{error}</p>
    {/if}
  </form>
{:else if error}
  <div class="empty error">{error}</div>
{/if}

<style>
  .empty {
    margin: auto;
    color: #6e6e6e;
  }

  .error {
    color: #f48771;
  }

  .form {
    flex: 1;
    max-width: 640px;
    margin: 0 auto;
    padding: 24px 28px;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  h2 {
    margin: 0 0 4px;
    font-size: 16px;
    font-weight: 600;
  }

  label,
  fieldset {
    display: flex;
    flex-direction: column;
    gap: 4px;
    border: none;
    padding: 0;
    margin: 0;
  }

  label > span,
  legend {
    font-size: 12px;
    color: #9d9d9d;
    padding: 0;
    margin-bottom: 4px;
  }

  input,
  textarea {
    font: inherit;
    color: #d4d4d4;
    background: #3c3c3c;
    border: 1px solid #3c3c3c;
    border-radius: 3px;
    padding: 6px 8px;
    width: 100%;
    box-sizing: border-box;
  }

  input:focus,
  textarea:focus {
    outline: 1px solid #007acc;
    border-color: #007acc;
  }

  input[readonly] {
    color: #858585;
    background: #2d2d2d;
  }

  textarea {
    resize: vertical;
  }

  .row {
    display: flex;
    gap: 6px;
    margin-bottom: 6px;
  }

  .row button {
    flex-shrink: 0;
  }

  .add {
    align-self: flex-start;
  }

  .two-up {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 14px;
  }
</style>
