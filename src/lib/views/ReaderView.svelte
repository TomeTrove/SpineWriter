<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { store } from "../state.svelte";
  import { api } from "../api";
  import { baseName, epubUrl } from "../util";

  let index = $state(0);
  // The iframe's address. Only set when the reader loads a page itself (overlay push,
  // Previous/Next, spine click). Link clicks inside the book change the highlight only.
  let src = $state<string | null>(null);
  // Makes every explicit load a new URL, so the iframe reloads even for the same chapter.
  let loadId = 0;
  let error = $state<string | null>(null);
  let lastBookPath: string | null = null;
  let spineList: HTMLElement | undefined = $state();
  // The chapter list on the right can be collapsed to give the page more room.
  let spineOpen = $state(true);

  const spine = $derived(store.book?.spine ?? []);
  const count = $derived(spine.length);
  const current = $derived(Math.min(index, Math.max(count - 1, 0)));

  function load(i: number) {
    loadId++;
    src = `${epubUrl(spine[i])}?n=${loadId}`;
  }

  // Before showing the book, send its unsaved text to Rust so the reader matches the editor.
  $effect(() => {
    const book = store.book;
    void store.revision;
    if (!book) {
      src = null;
      return;
    }
    if (book.path !== lastBookPath) {
      lastBookPath = book.path;
      index = 0;
      src = null;
    }
    let cancelled = false;
    api
      .setOverlay(store.pendingChanges())
      .then(() => {
        if (cancelled) return;
        error = null;
        const length = store.book?.spine.length ?? 0;
        if (length > 0) load(Math.min(index, length - 1));
      })
      .catch((e) => {
        if (!cancelled) error = String(e);
      });
    return () => {
      cancelled = true;
    };
  });

  // Rust reports each chapter it serves, including ones reached by clicking a link.
  // Follow it in the highlight without reloading the frame.
  onMount(() => {
    const unlisten = listen<string>("reader-page", (event) => {
      const pos = store.book?.spine.indexOf(event.payload) ?? -1;
      if (pos >= 0) index = pos;
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  });

  // Keep the highlighted chapter visible in the spine list.
  $effect(() => {
    void current;
    void spineOpen;
    spineList?.querySelector<HTMLElement>("button.active")?.scrollIntoView({ block: "nearest" });
  });

  function go(i: number) {
    if (i >= 0 && i < count) {
      index = i;
      load(i);
    }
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
        <div class="nav">
          <button type="button" onclick={() => go(current - 1)} disabled={current === 0}>Previous</button>
          <span class="position">{current + 1} of {count}</span>
          <button type="button" onclick={() => go(current + 1)} disabled={current >= count - 1}>Next</button>
        </div>
        <button
          type="button"
          class="toggle"
          class:on={spineOpen}
          aria-label={spineOpen ? "Hide chapter list" : "Show chapter list"}
          aria-expanded={spineOpen}
          title={spineOpen ? "Hide chapter list" : "Show chapter list"}
          onclick={() => (spineOpen = !spineOpen)}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <rect x="3" y="4" width="18" height="16" rx="2" />
            <path d="M15 4v16" />
          </svg>
        </button>
      </div>

      {#if error}
        <div class="empty error">{error}</div>
      {:else if src}
        <iframe title="Book preview: {baseName(spine[current])}" class="page" sandbox="" {src}></iframe>
      {/if}
    </section>

    {#if spineOpen}
      <aside class="spine" aria-label="Reading order">
        <div class="spine-head">Spine</div>
        <ol bind:this={spineList}>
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
    {/if}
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
    gap: 12px;
    padding: 6px 8px;
    background: #252526;
    border-bottom: 1px solid #3c3c3c;
  }

  /* Navigation stays centred; the chapter-list toggle sits at the top right. */
  .nav {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 12px;
  }

  .toolbar button {
    padding: 3px 10px;
  }

  /* Scoped under .toolbar so it overrides the general toolbar button padding. */
  .toolbar .toggle {
    width: 30px;
    height: 26px;
    padding: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    color: #9d9d9d;
    background: transparent;
    border-color: transparent;
  }

  .toggle.on {
    color: #ffffff;
    border-color: #007acc;
    background: #2d2d30;
  }

  .toolbar .toggle svg {
    flex-shrink: 0;
    width: 18px;
    height: 18px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linejoin: round;
  }

  .toggle:focus-visible {
    outline: 2px solid #007acc;
    outline-offset: 1px;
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
