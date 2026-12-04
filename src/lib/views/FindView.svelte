<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import { find, MAX_MATCHES } from "../find/find.svelte";
  import { store } from "../state.svelte";
  import { runner } from "../scripts/runner.svelte";
  import FindPanel from "../find/FindPanel.svelte";

  let field: HTMLInputElement | undefined = $state();
  /** Files the user collapsed in the results. */
  const collapsed = new SvelteSet<string>();

  const canUse = $derived(store.book !== null);

  // Ctrl+Shift+F (File menu) asks for focus; the counter changes each time.
  $effect(() => {
    void find.focusCount;
    field?.focus();
    field?.select();
  });

  function toggle(name: string): void {
    if (collapsed.has(name)) collapsed.delete(name);
    else collapsed.add(name);
  }

  function summary(): string {
    if (find.running) return `Searching… ${find.total} so far`;
    if (!find.hasSearched) return "Type to find text in every file in the book.";
    if (find.total === 0) return "No matches.";
    const files = find.results.length;
    const more = find.truncated ? ` Showing the first ${MAX_MATCHES}; narrow the search to see the rest.` : "";
    return `${find.total} matches in ${files} ${files === 1 ? "file" : "files"}.${more}`;
  }
</script>

<div class="find">
  <div class="sidebar">
  <form
    class="bar"
    onsubmit={(e) => {
      e.preventDefault();
      void find.search();
    }}
  >
    <div class="row">
      <input
        bind:this={field}
        placeholder="Find"
        aria-label="Find"
        bind:value={find.query}
        disabled={!canUse}
      />
      <button type="submit" disabled={!canUse || find.running || find.query === ""}>Find</button>
    </div>
    <div class="row">
      <input placeholder="Replace with" aria-label="Replace with" bind:value={find.replacement} disabled={!canUse} />
      <button
        type="button"
        class="primary"
        onclick={() => find.replaceAllFiles()}
        disabled={!canUse || find.running || find.total === 0 || runner.running}
      >
        Replace All
      </button>
    </div>
    <div class="options">
      <label><input type="checkbox" bind:checked={find.matchCase} /> Match case</label>
      <label><input type="checkbox" bind:checked={find.wholeWord} /> Whole word</label>
      <label><input type="checkbox" bind:checked={find.regex} /> Regex</label>
    </div>
  </form>

  {#if !canUse}
    <p class="hint">Open an EPUB to search it.</p>
  {/if}

  {#if find.error}
    <p class="error" role="alert">{find.error}</p>
  {/if}

  <div class="summary" aria-live="polite">
    <span>{summary()}</span>
    {#if find.stale && find.hasSearched}
      <span class="stale">
        The book has changed since this search.
        <button type="button" onclick={() => find.search()}>Search again</button>
      </span>
    {/if}
  </div>

  <div class="results">
    {#each find.results as file (file.name)}
      <section class="file">
        <header>
          <button type="button" class="toggle" onclick={() => toggle(file.name)} aria-expanded={!collapsed.has(file.name)}>
            <span class="caret">{collapsed.has(file.name) ? "▸" : "▾"}</span>
            <span class="name">{file.name}</span>
            <span class="count">{file.matches.length}</span>
          </button>
          <button type="button" onclick={() => find.replaceInFile(file.name)} disabled={runner.running}>
            Replace in file
          </button>
        </header>

        {#if !collapsed.has(file.name)}
          <ul>
            {#each file.matches as match (match.from)}
              <li>
                <button
                  type="button"
                  class="match"
                  class:active={find.selected?.name === file.name && find.selected?.from === match.from}
                  onclick={() => find.select(file.name, match)}
                  title="Show this match in the panel"
                >
                  <span class="line-no">{match.line}</span>
                  <span class="context">{match.before}<mark>{match.hit}</mark>{match.after}</span>
                </button>
                <button type="button" onclick={() => find.replaceMatch(file.name, match)} disabled={runner.running}>
                  Replace
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    {/each}
  </div>
  </div>

  <FindPanel />
</div>

<style>
  /* Two columns: the search and results on the left, the selected match's file on the right. */
  .find {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: row;
    background: #1e1e1e;
    color: #d4d4d4;
    overflow: hidden;
  }

  .sidebar {
    width: 380px;
    flex-shrink: 0;
    min-height: 0;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    border-right: 1px solid #3c3c3c;
  }

  .match.active {
    border-color: #007acc;
    background: #37373d;
  }

  .bar {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .row {
    display: flex;
    gap: 6px;
  }

  .row input {
    flex: 1;
    min-width: 0;
  }

  .options {
    display: flex;
    gap: 14px;
    font-size: 12px;
    color: #9d9d9d;
  }

  .options label {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .hint {
    margin: 0;
    color: #9d9d9d;
    font-size: 12px;
  }

  .error {
    margin: 0;
    color: #f48771;
    font-size: 12px;
  }

  .summary {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    font-size: 12px;
    color: #9d9d9d;
  }

  .stale {
    color: #cca700;
  }

  .results {
    flex: 1;
    min-height: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .file {
    border: 1px solid #3c3c3c;
    border-radius: 4px;
    background: #252526;
  }

  .file header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 4px 6px;
  }

  .toggle {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    border: none;
    background: transparent;
    text-align: left;
    padding: 2px 4px;
  }

  .name {
    font-family: Consolas, monospace;
    font-size: 12px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .count {
    margin-left: auto;
    color: #9d9d9d;
    font-size: 12px;
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0 6px 6px;
  }

  li {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 2px 0;
  }

  .match {
    flex: 1;
    min-width: 0;
    display: flex;
    gap: 8px;
    text-align: left;
    border: 1px solid transparent;
    background: transparent;
    padding: 3px 6px;
    font-family: Consolas, monospace;
    font-size: 12px;
  }

  .match:hover {
    background: #2a2d2e;
  }

  .line-no {
    flex-shrink: 0;
    width: 4em;
    text-align: right;
    color: #6e6e6e;
  }

  .context {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: pre;
  }

  mark {
    background: #613214;
    color: #ffffff;
    border-radius: 2px;
  }
</style>
