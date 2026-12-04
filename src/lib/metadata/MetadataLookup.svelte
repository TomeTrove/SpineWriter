<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { api, type FoundBook, type LookupResult, type Metadata } from "../api";
  import { applyRows, diffMetadata, sniffImageExt, type DiffRow, type FieldKey } from "./lookup";

  type ImageExt = "jpg" | "png" | "gif" | "webp";

  let {
    current,
    hasCover,
    onApply,
    onClose,
  }: {
    /** The book's metadata now. */
    current: Metadata;
    /** Whether the book already has a cover. */
    hasCover: boolean;
    /** Called with the metadata after the ticked fields are applied, and the cover when it is ticked. */
    onApply: (result: { metadata: Metadata; cover: { bytes: Uint8Array; ext: ImageExt } | null }) => void;
    onClose: () => void;
  } = $props();

  /** What is searched for first: the ISBN when the book has one, otherwise its title and first author. */
  function firstQuery(book: Metadata): string {
    return book.isbn.trim() || [book.title, book.creators[0]].filter(Boolean).join(" ");
  }

  // Read once, when the dialog opens: the search box is not reset by later edits to the book.
  let query = $state(untrack(() => firstQuery(current)));
  let searching = $state(false);
  let error = $state<string | null>(null);
  let result = $state<LookupResult | null>(null);
  /** The book from the results that is being compared, with its details filled in. */
  let selected = $state<FoundBook | null>(null);
  let loadingDetails = $state(false);
  let rows = $state<DiffRow[]>([]);
  /** The fields that will be applied. */
  const ticked = new SvelteSet<FieldKey>();

  let coverUrl = $state<string | null>(null);
  let coverBytes = $state<Uint8Array | null>(null);
  let coverExt = $state<ImageExt | null>(null);
  let coverTicked = $state(false);

  // Each search and each pick gets a number, so a slow answer to an old one is ignored.
  let searchNo = 0;
  let pickNo = 0;

  const applyEnabled = $derived(selected !== null && (ticked.size > 0 || (coverTicked && coverBytes !== null)));

  async function search(): Promise<void> {
    const text = query.trim();
    if (text === "") return;
    const mine = ++searchNo;
    searching = true;
    error = null;
    result = null;
    selected = null;
    try {
      const found = await api.searchBooks(text);
      if (mine === searchNo) result = found;
    } catch (e) {
      if (mine === searchNo) error = String(e);
    } finally {
      if (mine === searchNo) searching = false;
    }
  }

  async function choose(book: FoundBook): Promise<void> {
    const mine = ++pickNo;
    loadingDetails = true;
    let full = book;
    try {
      full = await api.lookupDetails(book);
    } catch {
      // The search result is good enough to compare with; the details are optional.
    }
    if (mine !== pickNo) return;
    loadingDetails = false;
    selected = full;
    rows = diffMetadata(current, full);
    ticked.clear();
    for (const row of rows) if (row.ticked) ticked.add(row.key);
    coverTicked = !hasCover && full.cover_url !== "";
    loadCover(full.cover_url, mine);
  }

  /** Fetches the found cover. It is shown here, and used only when its row is ticked. */
  async function loadCover(url: string, mine: number): Promise<void> {
    dropCover();
    if (url === "") return;
    try {
      const bytes = await api.fetchCover(url);
      if (mine !== pickNo) return;
      const ext = sniffImageExt(bytes);
      if (!ext) return;
      coverBytes = bytes;
      coverExt = ext;
      const type = ext === "jpg" ? "image/jpeg" : `image/${ext}`;
      coverUrl = URL.createObjectURL(new Blob([bytes as BlobPart], { type }));
    } catch {
      // No cover: the row says so by showing nothing.
      if (mine === pickNo) coverTicked = false;
    }
  }

  function dropCover(): void {
    if (coverUrl) URL.revokeObjectURL(coverUrl);
    coverUrl = null;
    coverBytes = null;
    coverExt = null;
  }

  function toggle(key: FieldKey): void {
    if (ticked.has(key)) ticked.delete(key);
    else ticked.add(key);
  }

  function apply(): void {
    if (!selected) return;
    const metadata = applyRows(current, selected, ticked);
    const cover = coverTicked && coverBytes && coverExt ? { bytes: coverBytes, ext: coverExt } : null;
    onApply({ metadata, cover });
  }

  onDestroy(dropCover);
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onClose()} />

<div class="backdrop">
  <div class="dialog" role="dialog" aria-modal="true" aria-label="Find this book online">
    <header>
      <h2>Find this book online</h2>
      <button type="button" class="close" onclick={onClose} aria-label="Close">×</button>
    </header>

    <form
      class="search"
      onsubmit={(e) => {
        e.preventDefault();
        void search();
      }}
    >
      <input type="text" bind:value={query} placeholder="Title, author or ISBN" aria-label="Search text" />
      <button type="submit" disabled={searching || query.trim() === ""}>{searching ? "Searching…" : "Search"}</button>
    </form>
    <p class="privacy">
      The search text is sent to Open Library and Google Books. Nothing else from the book is sent.
    </p>

    {#if error}
      <p class="error" role="alert">{error}</p>
    {/if}

    {#if result}
      {#each result.notes as note (note)}
        <p class="note">{note}</p>
      {/each}
      {#if result.matches.length === 0}
        <p class="note">No matches.</p>
      {:else}
        <ul class="matches">
          {#each result.matches as match, i (i)}
            <li>
              <button
                type="button"
                class="match"
                class:active={selected !== null && selected.id === match.id && selected.source === match.source}
                onclick={() => choose(match)}
              >
                <span class="title">{match.title}</span>
                <span class="by">
                  {match.authors.join(", ")}{match.publisher ? ` · ${match.publisher}` : ""}{match.date ? ` · ${match.date}` : ""}
                </span>
                <span class="badge">{match.source}</span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}

    {#if loadingDetails}
      <p class="note">Loading the details…</p>
    {/if}

    {#if selected}
      <section class="compare">
        <h3>Compare with the book</h3>
        <table>
          <thead>
            <tr>
              <th aria-label="Apply"></th>
              <th>Field</th>
              <th>In the book</th>
              <th>Found</th>
            </tr>
          </thead>
          <tbody>
            {#each rows as row (row.key)}
              <tr>
                <td>
                  <input
                    type="checkbox"
                    checked={ticked.has(row.key)}
                    onchange={() => toggle(row.key)}
                    aria-label="Apply {row.label}"
                  />
                </td>
                <td>{row.label}</td>
                <td class="text">{row.current || "—"}</td>
                <td class="text">{row.found}</td>
              </tr>
            {:else}
              <tr><td colspan="4" class="note">The book already matches this book.</td></tr>
            {/each}
            {#if coverUrl || selected.cover_url}
              <tr>
                <td>
                  <input
                    type="checkbox"
                    bind:checked={coverTicked}
                    disabled={!coverUrl}
                    aria-label="Apply cover"
                  />
                </td>
                <td>Cover</td>
                <td>{hasCover ? "Has a cover" : "No cover"}</td>
                <td>
                  {#if coverUrl}
                    <img class="cover" src={coverUrl} alt="Found cover" />
                  {:else}
                    <span class="note">Not available</span>
                  {/if}
                </td>
              </tr>
            {/if}
          </tbody>
        </table>
      </section>
    {/if}

    <footer>
      <button type="button" onclick={onClose}>Cancel</button>
      <button type="button" class="primary" onclick={apply} disabled={!applyEnabled}>Apply selected</button>
    </footer>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: flex;
    align-items: center;
    justify-content: center;
    background: rgba(0, 0, 0, 0.5);
  }

  .dialog {
    width: min(720px, 92vw);
    max-height: 86vh;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 16px 18px;
    box-sizing: border-box;
    overflow: auto;
    background: #252526;
    color: #d4d4d4;
    border: 1px solid #454545;
    border-radius: 6px;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.5);
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }

  h3 {
    margin: 4px 0;
    font-size: 12px;
    font-weight: 600;
    color: #9d9d9d;
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  .search {
    display: flex;
    gap: 6px;
  }

  .search input {
    flex: 1;
    min-width: 0;
    font: inherit;
    color: #d4d4d4;
    background: #3c3c3c;
    border: 1px solid #3c3c3c;
    border-radius: 3px;
    padding: 6px 8px;
  }

  .privacy,
  .note {
    margin: 0;
    color: #9d9d9d;
    font-size: 12px;
  }

  .error {
    margin: 0;
    color: #f48771;
    font-size: 12px;
  }

  .matches {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 220px;
    overflow: auto;
  }

  .match {
    width: 100%;
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 2px 8px;
    text-align: left;
    padding: 6px 8px;
    border: 1px solid transparent;
    background: #1e1e1e;
    font-size: 12px;
  }

  .match:hover {
    background: #2a2d2e;
  }

  .match.active {
    border-color: #007acc;
    background: #37373d;
  }

  .match .title {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .match .by {
    grid-column: 1;
    color: #9d9d9d;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .match .badge {
    grid-column: 2;
    grid-row: 1;
    align-self: start;
    padding: 0 5px;
    border-radius: 3px;
    background: #094771;
    color: #cfe8ff;
    font-size: 10px;
  }

  .compare table {
    width: 100%;
    border-collapse: collapse;
    font-size: 12px;
  }

  th,
  td {
    padding: 4px 6px;
    border-bottom: 1px solid #3c3c3c;
    text-align: left;
    vertical-align: top;
  }

  th {
    color: #9d9d9d;
    font-weight: 500;
  }

  td.text {
    max-width: 240px;
    overflow-wrap: anywhere;
  }

  .cover {
    width: 70px;
    height: auto;
    border: 1px solid #3c3c3c;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }
</style>
