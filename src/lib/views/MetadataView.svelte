<script lang="ts">
  import { store } from "../state.svelte";
  import { api, type Metadata } from "../api";
  import { coverPath } from "../files/opf";
  import { mimeFor } from "../util";
  import SubjectInput from "../metadata/SubjectInput.svelte";

  let meta = $state<Metadata | null>(null);
  let error = $state<string | null>(null);
  /** The book's cover: its path, and the saved file to preview (null until saved). */
  let cover = $state<{ path: string; archive: string | null } | null>(null);
  /** Object URL of the saved cover image (the window's CSP only allows blob: images). */
  let coverUrl = $state<string | null>(null);

  $effect(() => {
    const archive = cover?.archive ?? null;
    if (!archive) {
      coverUrl = null;
      return;
    }
    let cancelled = false;
    let objectUrl: string | null = null;
    store
      .readBytes(archive)
      .then((bytes) => {
        if (cancelled) return;
        objectUrl = URL.createObjectURL(new Blob([bytes as BlobPart], { type: mimeFor(archive) }));
        coverUrl = objectUrl;
      })
      .catch(() => (coverUrl = null));
    return () => {
      cancelled = true;
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  });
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
      const opf = await store.currentText(opfPath);
      meta = await api.parseMetadata(opf);
      const path = coverPath(opf, opfPath);
      cover = path === undefined ? null : { path, archive: store.archiveName(path) };
      error = null;
    } catch (e) {
      error = String(e);
    }
  }

  async function chooseCover() {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const picked = await open({
      multiple: false,
      filters: [{ name: "Images", extensions: ["jpg", "jpeg", "png", "gif", "webp", "svg"] }],
    });
    if (typeof picked === "string") await store.setCover(picked);
  }

  async function removeCover() {
    await store.clearCover();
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
  <div class="scroller">
  <form class="form" onsubmit={(e) => e.preventDefault()}>
    <h2>Metadata</h2>

    <section class="cover">
      <div class="frame">
        {#if coverUrl}
          <img src={coverUrl} alt="Cover" />
        {:else if cover}
          <span>New cover. It appears here after you save.</span>
        {:else}
          <span>No cover</span>
        {/if}
      </div>
      <div class="cover-actions">
        <button type="button" onclick={chooseCover}>{cover ? "Change cover…" : "Add cover…"}</button>
        {#if cover}
          <button type="button" onclick={removeCover}>Remove cover</button>
        {/if}
      </div>
    </section>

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
          <SubjectInput
            bind:value={meta.subjects[i]}
            ariaLabel="Subject {i + 1}"
            taken={meta.subjects.filter((_, j) => j !== i)}
            onCommit={commit}
          />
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
  </div>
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

  /* The full-width area scrolls, so its scrollbar sits at the window edge. */
  .scroller {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow: auto;
  }

  /* The content is centred and kept to a readable width inside the scroll area. */
  .form {
    max-width: 640px;
    margin: 0 auto;
    padding: 24px 28px;
    box-sizing: border-box;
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

  .cover {
    display: flex;
    gap: 16px;
    align-items: flex-start;
  }

  .frame {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 150px;
    height: 220px;
    flex-shrink: 0;
    background: #252526;
    border: 1px dashed #3c3c3c;
    border-radius: 3px;
    color: #858585;
    font-size: 12px;
    text-align: center;
    padding: 8px;
    box-sizing: border-box;
    overflow: hidden;
  }

  .frame img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
  }

  .cover-actions {
    display: flex;
    flex-direction: column;
    gap: 6px;
    align-items: flex-start;
  }

  .two-up {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 14px;
  }
</style>
