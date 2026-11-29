<script lang="ts">
  import { store } from "../state.svelte";
  import { api } from "../api";
  import { baseName, epubUrl } from "../util";

  let index = $state(0);
  // Bumped after unsaved text is pushed to Rust; the iframe reloads when it changes.
  let version = $state(0);
  let ready = $state(false);
  let error = $state<string | null>(null);
  let lastBookPath: string | null = null;

  const spine = $derived(store.book?.spine ?? []);
  const count = $derived(spine.length);
  const current = $derived(Math.min(index, Math.max(count - 1, 0)));
  const src = $derived(
    ready && count > 0 ? `${epubUrl(spine[current])}?v=${version}` : null,
  );

  // Before showing the book, send its unsaved text to Rust so the reader matches the editor.
  $effect(() => {
    const book = store.book;
    void store.revision;
    if (!book) {
      ready = false;
      return;
    }
    if (book.path !== lastBookPath) {
      lastBookPath = book.path;
      index = 0;
    }
    let cancelled = false;
    api
      .setOverlay(store.pendingChanges())
      .then(() => {
        if (cancelled) return;
        ready = true;
        version++;
        error = null;
      })
      .catch((e) => {
        if (!cancelled) error = String(e);
      });
    return () => {
      cancelled = true;
    };
  });

  function go(i: number) {
    if (i >= 0 && i < count) index = i;
  }
</script>

{#if !store.book}
  <div class="empty">Open an EPUB from the File menu to read it.</div>
{:else if count === 0}
  <div class="empty">This book has no reading order (spine) to show.</div>
{:else}
  <div class="reader">
    <section class="stage">
      <div class="toolbar">
        <button type="button" onclick={() => go(current - 1)} disabled={current === 0}>Previous</button>
        <span class="position">{current + 1} of {count}</span>
        <button type="button" onclick={() => go(current + 1)} disabled={current >= count - 1}>Next</button>
      </div>

      {#if error}
        <div class="empty error">{error}</div>
      {:else if src}
        <iframe title="Book preview: {baseName(spine[current])}" class="page" sandbox="" {src}></iframe>
      {/if}
    </section>

    <aside class="spine" aria-label="Reading order">
      <div class="spine-head">Spine</div>
      <ol>
        {#each spine as name, i (name)}
          <li>
            <button
              type="button"
              class:active={i === current}
              aria-current={i === current ? "true" : undefined}
              title={name}
              onclick={() => go(i)}
            >
              <span class="num">{i + 1}</span>
              <span class="label">{baseName(name)}</span>
            </button>
          </li>
        {/each}
      </ol>
    </aside>
  </div>
{/if}

<style>
  .empty {
    margin: auto;
    color: #6e6e6e;
  }

  .error {
    color: #f48771;
  }

  .reader {
    flex: 1;
    display: flex;
    min-width: 0;
    min-height: 0;
  }

  .stage {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    background: #2b2b2b;
  }

  .toolbar {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 6px 8px;
    background: #252526;
    border-bottom: 1px solid #3c3c3c;
  }

  .toolbar button {
    padding: 3px 10px;
  }

  .position {
    min-width: 90px;
    text-align: center;
    color: #9d9d9d;
  }

  .page {
    flex: 1;
    width: 100%;
    min-height: 0;
    border: none;
    background: #ffffff;
  }

  .spine {
    width: 220px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    background: #252526;
    border-left: 1px solid #3c3c3c;
  }

  .spine-head {
    padding: 8px 10px;
    text-transform: uppercase;
    font-size: 11px;
    letter-spacing: 0.05em;
    color: #9d9d9d;
  }

  ol {
    margin: 0;
    padding: 0;
    list-style: none;
    overflow: auto;
  }

  .spine button {
    width: 100%;
    display: flex;
    gap: 8px;
    align-items: baseline;
    padding: 4px 10px;
    border: none;
    border-radius: 0;
    background: transparent;
    text-align: left;
    color: #d4d4d4;
  }

  .spine button:hover {
    background: #2a2d2e;
  }

  .spine button.active {
    background: #37373d;
    color: #ffffff;
  }

  .num {
    width: 2em;
    flex-shrink: 0;
    text-align: right;
    color: #6e6e6e;
  }

  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
