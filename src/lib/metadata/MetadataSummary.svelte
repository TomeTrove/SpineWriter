<script lang="ts">
  import { store } from "../state.svelte";
  import { api, type Metadata } from "../api";
  import { settings } from "../settings.svelte";
  import { reader } from "../reader.svelte";
  import { ui } from "../ui.svelte";
  import { readBookMetadata } from "./load";
  import { coverImage } from "./cover.svelte";
  import { isWebAddress } from "./links";
  import { collectionLine, contributorGroups, seriesLine } from "./summary";

  let meta = $state<Metadata | null>(null);
  let coverPath = $state<string | null>(null);
  let error = $state<string | null>(null);
  const cover = coverImage(() => coverPath);

  // Reads the book again after each change to it (an edit, an undo, a script run, a save).
  $effect(() => {
    const book = store.book;
    void store.revision;
    if (!book) {
      meta = null;
      coverPath = null;
      return;
    }
    readBookMetadata(book.opf_path)
      .then((loaded) => {
        meta = loaded.meta;
        coverPath = loaded.coverPath;
        error = null;
      })
      .catch((e) => (error = String(e)));
  });

  const people = $derived(
    meta ? contributorGroups(meta.creators, meta.contributors, settings.current.roles) : [],
  );
  const series = $derived(meta ? seriesLine(meta.series, meta.series_index) : "");
  const collections = $derived(meta ? meta.collections.filter((c) => c.name.trim() !== "") : []);
  const subjects = $derived(meta ? meta.subjects.filter((s) => s.label.trim() !== "") : []);
  const hasAnything = $derived(
    meta !== null &&
      (people.length > 0 ||
        series !== "" ||
        collections.length > 0 ||
        subjects.length > 0 ||
        meta.publisher !== "" ||
        meta.language !== "" ||
        meta.date !== "" ||
        meta.isbn !== "" ||
        meta.description !== "" ||
        meta.rights !== "" ||
        meta.links.length > 0 ||
        meta.sources.length > 0),
  );
  const subjectTitle = (s: { authority: string; term: string }) =>
    [s.authority, s.term].filter((part) => part.trim() !== "").join(" ");

  /** Opens the book in the Reader at its first item in reading order (the first chapter). */
  function readFirstChapter() {
    reader.resetSelection();
    ui.setView("reader");
  }

  async function open(url: string) {
    try {
      await api.openLink(url);
    } catch (e) {
      store.error = `Could not open the link: ${e}`;
    }
  }
</script>

{#if meta}
  <div class="scroller">
    <article class="page">
      {#if !hasAnything}
        <p class="hint">Nothing is set for this book yet. Choose Edit to add its details.</p>
      {/if}

      <section class="top">
        <div class="cover">
          {#if cover.url}
            <img src={cover.url} alt="Cover" />
          {:else}
            <span>No cover</span>
          {/if}
        </div>
        <div class="title-block">
          <h1>{meta.title || "Untitled"}</h1>
          {#each people as group (group.label)}
            <p class="people">
              <span class="group">{group.label}</span>
              {group.names.join(", ")}
            </p>
            {#if group.label === "Authors"}
              <button type="button" class="read" onclick={readFirstChapter}>Read</button>
            {/if}
          {/each}
          {#if series}
            <p class="series">{series}</p>
          {/if}
          {#each collections as collection, i (i)}
            <p class="series">{collectionLine(collection)}</p>
          {/each}
        </div>
      </section>

      {#if subjects.length > 0}
        <section>
          <h3>Subjects</h3>
          <div class="tags">
            {#each subjects as subject, i (i)}
              <span class="tag" title={subjectTitle(subject)}>{subject.label}</span>
            {/each}
          </div>
        </section>
      {/if}

      {#if meta.description}
        <section>
          <h3>Description</h3>
          <p class="description">{meta.description}</p>
        </section>
      {/if}

      {#if meta.publisher || meta.language || meta.date || meta.isbn || meta.identifier}
        <section>
          <h3>Details</h3>
          <dl>
            {#if meta.publisher}<dt>Publisher</dt><dd>{meta.publisher}</dd>{/if}
            {#if meta.date}<dt>Published</dt><dd>{meta.date}</dd>{/if}
            {#if meta.language}<dt>Language</dt><dd>{meta.language}</dd>{/if}
            {#if meta.isbn}<dt>ISBN</dt><dd>{meta.isbn}</dd>{/if}
            {#if meta.identifier}<dt>Identifier</dt><dd class="mono">{meta.identifier}</dd>{/if}
          </dl>
        </section>
      {/if}

      {#if meta.rights}
        <section>
          <h3>Rights</h3>
          <p class="description">{meta.rights}</p>
        </section>
      {/if}

      {#if meta.links.length > 0}
        <section>
          <h3>Web links</h3>
          {#each meta.links as link, i (i)}
            <div class="link-row">
              <span class="mono">{link}</span>
              {#if isWebAddress(link)}
                <button type="button" onclick={() => open(link)}>Open</button>
              {/if}
            </div>
          {/each}
        </section>
      {/if}

      {#if meta.sources.length > 0}
        <section>
          <h3>Source</h3>
          {#each meta.sources as source, i (i)}
            <div class="link-row">
              <span class="mono">{source}</span>
              {#if isWebAddress(source)}
                <button type="button" onclick={() => open(source)}>Open</button>
              {/if}
            </div>
          {/each}
        </section>
      {/if}
    </article>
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

  .scroller {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow: auto;
  }

  .page {
    max-width: 640px;
    margin: 0 auto;
    padding: 24px 28px;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 18px;
    color: #d4d4d4;
  }

  .hint {
    margin: 0;
    color: #9d9d9d;
    font-size: 12px;
  }

  .top {
    display: flex;
    gap: 18px;
    align-items: flex-start;
  }

  .cover {
    flex-shrink: 0;
    width: 120px;
    height: 170px;
    display: flex;
    align-items: center;
    justify-content: center;
    background: #2d2d2d;
    border: 1px solid #3c3c3c;
    border-radius: 3px;
    color: #6e6e6e;
    font-size: 12px;
    overflow: hidden;
  }

  .cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .title-block {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  h1 {
    margin: 0;
    font-size: 20px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  h3 {
    margin: 0 0 6px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: #9d9d9d;
  }

  .people,
  .series {
    margin: 0;
    font-size: 13px;
  }

  .group {
    color: #9d9d9d;
    margin-right: 6px;
  }

  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .tag {
    padding: 2px 8px;
    border-radius: 3px;
    background: #094771;
    color: #cfe8ff;
    font-size: 12px;
  }

  .description {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
    white-space: pre-wrap;
  }

  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 4px 16px;
    margin: 0;
    font-size: 13px;
  }

  dt {
    color: #9d9d9d;
  }

  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .mono {
    font-family: Consolas, monospace;
    font-size: 12px;
    overflow-wrap: anywhere;
  }

  .link-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 4px 0;
    border-bottom: 1px solid #2d2d2d;
  }

  .link-row button {
    flex-shrink: 0;
  }

  .read {
    align-self: flex-start;
    margin-top: 2px;
  }
</style>
