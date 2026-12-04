<script lang="ts">
  import { store } from "../state.svelte";
  import { api, type Metadata } from "../api";
  import { formatText } from "../format/format.ts";
  import { settings } from "../settings.svelte";
  import SubjectInput from "./SubjectInput.svelte";
  import LinkList from "./LinkList.svelte";
  import { readBookMetadata } from "./load";
  import { coverImage } from "./cover.svelte";
  import MetadataLookup from "./MetadataLookup.svelte";
  import { freeCoverName } from "./lookup";

  /** Whether the Find online dialog is open. */
  let lookupOpen = $state(false);

  let meta = $state<Metadata | null>(null);
  /** Authors and contributors as one list, each with a role. Split back into the fields on save. */
  type Person = { name: string; role: string };
  /**
   * The roles offered for a person: those in the settings. A role the book uses that the settings
   * no longer list is still offered (under its own code), so the book's value is not lost.
   */
  function roleOptions(current: string): { code: string; label: string }[] {
    const roles = settings.current.roles;
    if (!current || roles.some((r) => r.code === current)) return roles;
    return [...roles, { code: current, label: current }];
  }
  let people = $state<Person[]>([]);
  let error = $state<string | null>(null);
  /** The book's cover: the path of its image in the working book. */
  let cover = $state<{ path: string } | null>(null);
  /** The cover as an image URL, saved or not (the window's CSP only allows blob: images). */
  const coverUrl = coverImage(() => cover?.path ?? null);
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
      const loaded = await readBookMetadata(opfPath);
      meta = loaded.meta;
      people = peopleFrom(loaded.meta);
      cover = loaded.coverPath === null ? null : { path: loaded.coverPath };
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

  /**
   * Applies what the user ticked in Find online: the fields go through the same save as any form edit,
   * and a ticked cover is kept in the book's images and made the cover.
   */
  async function applyFound(found: {
    metadata: Metadata;
    cover: { bytes: Uint8Array; ext: "jpg" | "png" | "gif" | "webp" } | null;
  }): Promise<void> {
    lookupOpen = false;
    if (!meta) return;
    meta = found.metadata;
    people = peopleFrom(meta);
    await commit();
    if (found.cover) {
      try {
        const name = freeCoverName(
          store.entries.map((entry) => entry.name),
          found.cover.ext,
        );
        const kept = await api.stashCover(name, found.cover.bytes);
        await store.setCover(kept);
      } catch (e) {
        error = String(e);
      }
    }
  }

  async function removeCover() {
    await store.clearCover();
  }

  /** Writes the form back into the OPF as an ordinary edit. Called when a field is committed. */
  /** The OPF text formatted with the XML settings. If the formatter cannot run, the text is kept as it is. */
  async function formatOpf(text: string, path: string): Promise<string> {
    const result = await formatText(text, path, "xml", settings.formatFor("xml"));
    return "text" in result ? result.text : text;
  }

  async function commit() {
    if (!meta || !store.book) return;
    const path = store.book.opf_path;
    try {
      const opf = await store.currentText(path);
      const updated = await api.applyMetadata(opf, $state.snapshot(meta) as Metadata);
      // The package file is formatted as XML after every metadata edit, using the XML settings.
      const formatted = await formatOpf(updated, path);
      if (formatted !== opf) {
        writing = true;
        try {
          await store.setText(path, formatted);
        } finally {
          writing = false;
        }
      }
      error = null;
    } catch (e) {
      error = String(e);
    }
  }

  /** The authors and contributors of a book as one list: authors first, then the other roles. */
  function peopleFrom(m: Metadata): Person[] {
    return [
      ...m.creators.map((name): Person => ({ name, role: "aut" })),
      ...m.contributors.map((c): Person => ({ name: c.name, role: c.role })),
    ];
  }

  /** Writes the people list back into the metadata fields (authors apart from the rest), then saves. */
  function changePeople() {
    if (!meta) return;
    meta.creators = people.filter((p) => p.role === "aut").map((p) => p.name);
    meta.contributors = people.filter((p) => p.role !== "aut").map((p) => ({ name: p.name, role: p.role }));
    commit();
  }

  function addPerson() {
    people.push({ name: "", role: "aut" });
  }

  function removePerson(index: number) {
    people.splice(index, 1);
    changePeople();
  }

  function addCollection() {
    meta!.collections.push({ name: "", kind: "set", position: "" });
  }

  function addSubject() {
    meta!.subjects.push({ label: "", authority: "", term: "" });
  }

  function removeRow<T>(list: T[], index: number) {
    list.splice(index, 1);
    commit();
  }
</script>

{#if !store.book}
  <div class="empty">Open an EPUB from the File menu to edit its metadata.</div>
{:else if meta}
  <div class="scroller">
  <form class="form" onsubmit={(e) => e.preventDefault()}>
    <section class="cover">
      <div class="frame">
        {#if coverUrl.url}
          <img src={coverUrl.url} alt="Cover" />
        {:else if cover}
          <span>Cover image not found.</span>
        {:else}
          <span>No cover</span>
        {/if}
      </div>
      <div class="cover-actions">
        <button type="button" onclick={chooseCover}>{cover ? "Change cover…" : "Add cover…"}</button>
        <button type="button" onclick={() => (lookupOpen = true)} title="Search Open Library and Google Books for this book">
          Find online…
        </button>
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
      <legend>Authors and contributors</legend>
      {#each people as person, i (i)}
        <div class="row">
          <input type="text" bind:value={person.name} onchange={changePeople} aria-label="Person {i + 1}" />
          <select bind:value={person.role} onchange={changePeople} aria-label="Role for person {i + 1}">
            {#each roleOptions(person.role) as role (role.code)}
              <option value={role.code}>{role.label}</option>
            {/each}
          </select>
          <button type="button" onclick={() => removePerson(i)} aria-label="Remove person">×</button>
        </div>
      {/each}
      <button type="button" class="add" onclick={addPerson}>Add person</button>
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
            bind:subject={meta.subjects[i]}
            ariaLabel="Subject {i + 1}"
            taken={meta.subjects.filter((_, j) => j !== i)}
            onCommit={commit}
          />
          <button type="button" onclick={() => removeRow(meta!.subjects, i)} aria-label="Remove subject">×</button>
        </div>
      {/each}
      <button type="button" class="add" onclick={addSubject}>Add subject</button>
    </fieldset>

    <div class="two-up">
      <label>
        <span>Series</span>
        <input type="text" bind:value={meta.series} onchange={commit} placeholder="e.g. The Lantern Saga" />
      </label>
      <label>
        <span>Number in series</span>
        <input type="text" bind:value={meta.series_index} onchange={commit} placeholder="e.g. 2" />
      </label>
    </div>

    <fieldset>
      <legend>Collections</legend>
      {#each meta.collections as collection, i (i)}
        <div class="row">
          <input
            type="text"
            bind:value={collection.name}
            onchange={commit}
            placeholder="Collection name"
            aria-label="Collection {i + 1}"
          />
          <select bind:value={collection.kind} onchange={commit} aria-label="Type for collection {i + 1}">
            <option value="set">Set</option>
            {#if collection.kind && collection.kind !== "set"}
              <option value={collection.kind}>{collection.kind === "series" ? "Series" : collection.kind}</option>
            {/if}
          </select>
          <input
            type="text"
            class="position"
            bind:value={collection.position}
            onchange={commit}
            placeholder="No."
            aria-label="Number in collection {i + 1}"
          />
          <button type="button" onclick={() => removeRow(meta!.collections, i)} aria-label="Remove collection">×</button>
        </div>
      {/each}
      <button type="button" class="add" onclick={addCollection}>Add collection</button>
    </fieldset>


    <label>
      <span>Description</span>
      <textarea rows="5" bind:value={meta.description} onchange={commit}></textarea>
    </label>

    <label>
      <span>Rights</span>
      <input type="text" bind:value={meta.rights} onchange={commit} />
    </label>

    <LinkList
      bind:list={meta.links}
      legend="Web links"
      addLabel="Add link"
      onCommit={commit}
    />

    <LinkList
      bind:list={meta.sources}
      legend="Source"
      addLabel="Add source"
      onCommit={commit}
    />

    <label>
      <span>ISBN</span>
      <input type="text" bind:value={meta.isbn} onchange={commit} placeholder="978-0-306-40615-7" />
    </label>

    <label>
      <span>Identifier (read-only)</span>
      <input type="text" value={meta.identifier} readonly />
    </label>

    {#if error}
      <p class="error" role="alert">{error}</p>
    {/if}
  </form>
  {#if lookupOpen && meta}
    <MetadataLookup
      current={$state.snapshot(meta)}
      hasCover={cover !== null}
      onApply={applyFound}
      onClose={() => (lookupOpen = false)}
    />
  {/if}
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
  select,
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

  .row select {
    width: 130px;
    flex-shrink: 0;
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
