<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { store } from "../state.svelte";
  import { reader, type Extra } from "../reader.svelte";
  import { media } from "../media.svelte";
  import { api, type BookInfo, type EntryInfo, type Par } from "../api";
  import type { TocEntry } from "../reader/toc.ts";
  import { baseName, epubUrl, isVideoPath } from "../util";
  import AudioStage from "./AudioStage.svelte";
  import AudioSheet from "./AudioSheet.svelte";
  import { settings } from "../settings.svelte";
  import { appearanceCss } from "../reader/appearance.ts";
  import ReaderAppearance from "../reader/ReaderAppearance.svelte";

  /** One entry in the reader: a text page, or an audio item (from the EPUB or a file). */
  interface Item {
    id: string;
    kind: "text" | "audio";
    label: string;
    /** Spine entry name (text pages, and audio that is part of the EPUB). */
    entry?: string;
    /** Standalone file path (File > Open). */
    path?: string;
    /** Text page with a read-aloud (media overlay). */
    overlay: boolean;
    /** Audio item that is a video. */
    video?: boolean;
  }

  /**
   * The reader's items in the working book's order: its reading order (with unsaved chapters
   * and removals applied), then the standalone files opened this session.
   */
  function buildItems(
    book: BookInfo | null,
    spineNow: string[],
    entries: EntryInfo[],
    extras: Extra[],
    titles: Record<string, string>,
  ): Item[] {
    const spine: Item[] = [];
    if (book) {
      const kinds = new Map(entries.map((e) => [e.name, e.kind]));
      for (const name of spineNow) {
        const kind = kinds.get(name);
        const saved = store.archiveName(name);
        spine.push({
          id: name,
          kind: kind === "audio" || kind === "video" ? "audio" : "text",
          label: titles[name] ?? baseName(name),
          entry: name,
          video: kind === "video",
          // Read-aloud belongs to the saved chapter, so a chapter not saved yet has none.
          overlay: saved !== null && Object.hasOwn(book.overlays, saved),
        });
      }
    }
    const files: Item[] = extras.map((x) => ({
      id: `file:${x.path}`,
      kind: "audio",
      label: titles[`file:${x.path}`] ?? x.title,
      path: x.path,
      video: isVideoPath(x.path),
      overlay: false,
    }));
    return [...spine, ...files];
  }

  const items = $derived(buildItems(store.book, store.spineNow, store.entries, reader.extras, reader.titles));
  const index = $derived(Math.min(reader.selected, Math.max(items.length - 1, 0)));
  const current = $derived(items[index]);
  const count = $derived(items.length);

  let spineOpen = $state(true);
  /** The Aa popover with the reading appearance controls. */
  let aaOpen = $state(false);
  let spineList: HTMLElement | undefined = $state();
  // The book's table of contents (empty when it has none, or it could not be read).
  let toc = $state<TocEntry[]>([]);
  // A fragment to open the next page at, from a Contents entry such as "ch1.xhtml#s2".
  let anchor = $state<string | null>(null);
  // The href of the Contents entry that was clicked, so the right one is highlighted when
  // several entries point at the same file.
  let clicked = $state<string | null>(null);
  // The iframe's address. Only set when the reader loads a page itself.
  let src = $state<string | null>(null);
  let loadId = 0;
  let iframe = $state<HTMLIFrameElement>();
  let error = $state<string | null>(null);
  // The audio sheet can be hidden to a mini bar while an audio item is selected.
  let sheetCollapsed = $state(false);
  let lastBookPath: string | null = null;
  const parsCache = new Map<string, Par[]>();

  const overlayPage = $derived(current?.kind === "text" && current.overlay);
  // A read-aloud chapter is the one whose sentences are loaded in the media engine.
  const overlayOn = $derived(
    overlayPage && media.overlay !== null && media.overlay[0]?.text_entry === savedName(current),
  );
  const sheetMode = $derived.by<"full" | "compact" | "mini" | null>(() => {
    if (current?.kind === "audio") return sheetCollapsed ? "mini" : "full";
    if (overlayOn) return "compact";
    if (media.source) return "mini";
    return null;
  });

  /** The saved name of a text item's file (null for a chapter that is not saved yet). */
  function savedName(item: Item | undefined): string | null {
    return item?.entry ? store.archiveName(item.entry) : null;
  }

  /** The page address. The reading appearance travels in it, so the first paint already has it. */
  function pageUrl(item: Item): string {
    const css = appearanceCss(settings.current.reader);
    const appearance = css ? `&ra=${encodeURIComponent(css)}` : "";
    const hash = anchor ? `#${anchor}` : "";
    return `${epubUrl(item.entry ?? "")}?n=${++loadId}${appearance}${hash}`;
  }

  // Changes to the appearance reach the open chapter at once, without reloading it.
  $effect(() => {
    toPage({ type: "appearance", css: appearanceCss(settings.current.reader) });
  });

  /** Sends a message to the read-aloud script in the page frame. */
  function toPage(message: Record<string, unknown>): void {
    iframe?.contentWindow?.postMessage(message, "*");
  }

  async function overlayPars(item: Item): Promise<Par[]> {
    const entry = item.entry ?? "";
    const cached = parsCache.get(entry);
    if (cached) return cached;
    const saved = savedName(item);
    const smil = saved !== null ? store.book?.overlays[saved] : undefined;
    const pars = smil ? await api.readOverlay(smil) : [];
    parsCache.set(entry, pars);
    return pars;
  }

  /** Makes an audio item the loaded audio, unless it already is. */
  async function loadAudio(item: Item): Promise<void> {
    const bookPath = store.book?.path ?? "";
    if (item.path) {
      if (media.source?.key !== item.path) await media.openFile(item.path);
    } else if (item.entry) {
      if (media.source?.key !== `${bookPath}::${item.entry}`) await media.openEntry(bookPath, item.entry);
      reader.setTitle(item.id, media.info?.title ?? baseName(item.entry));
    }
    media.ownerId = item.id;
  }

  /** Selects an item. Read-aloud and audio items start playing when `play` is set. */
  async function select(i: number, options: { play?: boolean } = {}): Promise<void> {
    const item = items[i];
    if (!item) return;
    reader.select(i);
    error = null;
    try {
      if (item.kind === "audio") {
        sheetCollapsed = false;
        media.clearOverlay();
        await loadAudio(item);
        if (options.play) media.play();
        return;
      }
      if (item.overlay) {
        const pars = await overlayPars(item);
        const bookPath = store.book?.path ?? "";
        if (pars.length > 0) {
          await media.setOverlay(bookPath, pars);
          media.ownerId = item.id;
        } else {
          media.clearOverlay();
        }
        src = pageUrl(item);
        if (options.play && media.overlay) media.play();
        return;
      }
      // A video is paused when the reader moves on to text; audio keeps playing.
      media.pauseIfVideo();
      media.clearOverlay();
      src = pageUrl(item);
    } catch (e) {
      error = String(e);
    }
  }

  /** Previous / Next / list click. Audio keeps playing across text chapters. */
  function go(i: number, fragment: string | null = null): void {
    const item = items[i];
    if (!item) return;
    anchor = fragment;
    void select(i, { play: media.playing && (item.kind === "audio" || item.overlay) });
  }

  /** A Contents entry: opens its file at the entry's fragment, if it has one. */
  function openEntry(entry: TocEntry, at: number): void {
    const hash = entry.href.indexOf("#");
    clicked = entry.href;
    go(at, hash >= 0 ? entry.href.slice(hash + 1) : null);
  }

  /** Every Contents entry in order, with its depth and its index in the item list (-1 if absent). */
  const tocRows = $derived.by(() => {
    const rows: { entry: TocEntry; depth: number; at: number }[] = [];
    const walk = (list: TocEntry[], depth: number) => {
      for (const entry of list) {
        const at = items.findIndex((i) => i.kind === "text" && i.entry === entry.path);
        rows.push({ entry, depth, at });
        walk(entry.children, depth + 1);
      }
    };
    walk(toc, 0);
    return rows;
  });

  /** The Contents row to highlight: the clicked one if it fits this file, else the first for it. */
  const activeRow = $derived.by(() => {
    const path = current?.kind === "text" ? current.entry : undefined;
    if (!path) return -1;
    const exact = tocRows.findIndex((r) => r.entry.href === clicked && r.entry.path === path);
    return exact >= 0 ? exact : tocRows.findIndex((r) => r.entry.path === path);
  });

  /** Standalone audio files, listed under Contents so they stay reachable. */
  const fileRows = $derived(items.map((item, at) => ({ item, at })).filter((r) => r.item.path !== undefined));

  /** After audio or read-aloud ends, continue into the next audio or read-aloud item only. */
  function advance(): void {
    const next = items[index + 1];
    if (next && (next.kind === "audio" || next.overlay)) void select(index + 1, { play: true });
  }

  /** Brings the mini bar's audio back into view as the selected item. */
  function openOwner(): void {
    const at = items.findIndex((i) => i.id === media.ownerId);
    if (at >= 0) void select(at);
    sheetCollapsed = false;
  }

  // Keep the engine's callbacks pointed at the current reader state.
  media.onSentence = (par) => {
    const cls = store.book?.media_active_class ?? undefined;
    toPage({ type: "active", id: par?.fragment ?? "", cls });
  };
  media.onPlayingChange = (playing) => {
    if (!media.overlay) return;
    toPage({ type: "playing", playing, cls: store.book?.media_playback_class ?? undefined });
  };
  media.onOverlayEnd = () => advance();
  media.onEnded = () => advance();

  // Before showing a book, the unsaved text is sent to Rust so the reader matches the editor.
  $effect(() => {
    const book = store.book;
    void store.revision;
    if (!book) return;
    // A newly opened book (possibly while this view is already showing) selects its first
    // item, which sets up its audio, video or read-aloud. Other changes just reload the page.
    const newBook = book.path !== lastBookPath;
    if (newBook) {
      lastBookPath = book.path;
      parsCache.clear();
      reader.resetSelection();
    }
    let cancelled = false;
    store
      .syncWorking()
      .then(() => {
        if (cancelled) return;
        if (newBook) void select(0);
        else if (current?.kind === "text") src = pageUrl(current);
      })
      .catch((e) => {
        if (!cancelled) error = String(e);
      });
    return () => {
      cancelled = true;
    };
  });

  // The table of contents, read from the book's current text (so edits to the nav show up).
  $effect(() => {
    const book = store.book;
    void store.revision;
    if (!book) {
      toc = [];
      return;
    }
    let cancelled = false;
    const opfPath = book.opf_path;
    void (async () => {
      try {
        const { readToc } = await import("../reader/toc.ts");
        const opf = await store.currentText(opfPath);
        const list = await readToc(opf, opfPath, (path) => store.currentText(path));
        if (!cancelled) toc = list;
      } catch {
        if (!cancelled) toc = [];
      }
    })();
    return () => {
      cancelled = true;
    };
  });

  onMount(() => {
    const unlistenPage = listen<string>("reader-page", (event) => {
      // Link clicks inside the book: follow them in the highlight, without reloading.
      const at = items.findIndex((i) => i.kind === "text" && i.entry === event.payload);
      if (at >= 0 && at !== index) {
        // A different file than the one showing: any fragment or clicked entry no longer applies.
        anchor = null;
        clicked = null;
        reader.select(at);
      }
    });

    const onMessage = (event: MessageEvent) => {
      if (!iframe || event.source !== iframe.contentWindow) return;
      const data = event.data as { type?: string; id?: string } | null;
      if (data?.type === "ready") {
        // The page loaded: re-apply the appearance, the highlight and the playing state.
        toPage({ type: "appearance", css: appearanceCss(settings.current.reader) });
        const par = media.currentPar;
        toPage({ type: "active", id: par?.fragment ?? "", cls: store.book?.media_active_class ?? undefined });
        toPage({
          type: "playing",
          playing: media.playing,
          cls: store.book?.media_playback_class ?? undefined,
        });
      } else if (data?.type === "click" && typeof data.id === "string") {
        const par = media.overlay?.find((p) => p.fragment === data.id);
        if (par) {
          void media.seekToPar(par);
          media.play();
        }
      }
    };
    window.addEventListener("message", onMessage);

    void select(index);

    return () => {
      unlistenPage.then((fn) => fn());
      window.removeEventListener("message", onMessage);
    };
  });

  // Keep the selected item visible in the list.
  $effect(() => {
    void index;
    void activeRow;
    void spineOpen;
    void reader.sidebar;
    spineList?.querySelector<HTMLElement>("button.active")?.scrollIntoView({ block: "nearest" });
  });
</script>

<svelte:window
  onclick={(e) => {
    // A click on the Aa control or inside its popover is handled there; any other click closes it.
    if (!(e.target instanceof Element && e.target.closest(".appearance"))) aaOpen = false;
  }}
  onkeydown={(e) => {
    if (e.key === "Escape") aaOpen = false;
  }}
/>

{#if items.length === 0}
  <div class="empty">Open an EPUB or an audio file from the File menu to read it.</div>
{:else}
  <div class="reader">
    <section class="stage">
      <div class="toolbar">
        <div class="nav">
          <button type="button" onclick={() => go(index - 1)} disabled={index === 0}>Previous</button>
          <span class="position">{index + 1} of {count}</span>
          <button type="button" onclick={() => go(index + 1)} disabled={index >= count - 1}>Next</button>
        </div>
        <div class="appearance">
          <button
            type="button"
            class="aa"
            class:on={aaOpen}
            aria-label="Reading appearance"
            aria-expanded={aaOpen}
            title="Reading appearance"
            onclick={() => (aaOpen = !aaOpen)}>Aa</button
          >
          {#if aaOpen}
            <div class="popover" role="dialog" aria-label="Reading appearance">
              <ReaderAppearance />
            </div>
          {/if}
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

      <div class="main">
        {#if error}
          <div class="empty error">{error}</div>
        {:else if current?.kind === "audio"}
          <AudioStage fallbackTitle={current.label} />
        {:else if src}
          <iframe
            bind:this={iframe}
            title="Book preview: {current ? baseName(current.label) : ''}"
            class="page"
            sandbox="allow-scripts"
            {src}
          ></iframe>
        {/if}
      </div>

      {#if sheetMode}
        <AudioSheet
          mode={sheetMode}
          onCollapse={() => (sheetCollapsed = true)}
          onExpand={openOwner}
          onOpenOwner={openOwner}
          onMiniPlay={() => {
            openOwner();
            media.play();
          }}
        />
      {/if}
    </section>

    {#if spineOpen}
      <aside class="spine" aria-label={reader.sidebar === "toc" ? "Contents" : "Reading order"}>
        <div class="spine-head">
          <div class="segments" role="group" aria-label="Sidebar view">
            <button
              type="button"
              class:on={reader.sidebar === "toc"}
              aria-pressed={reader.sidebar === "toc"}
              onclick={() => (reader.sidebar = "toc")}>Contents</button
            >
            <button
              type="button"
              class:on={reader.sidebar === "spine"}
              aria-pressed={reader.sidebar === "spine"}
              onclick={() => (reader.sidebar = "spine")}>Reading order</button
            >
          </div>
        </div>

        {#if reader.sidebar === "toc" && toc.length > 0}
          <ol bind:this={spineList}>
            {#each tocRows as row, n (n)}
              <li>
                <button
                  type="button"
                  class="toc-row"
                  class:active={n === activeRow}
                  aria-current={n === activeRow ? "true" : undefined}
                  disabled={row.at < 0}
                  style:padding-left="{10 + row.depth * 14}px"
                  title={row.at < 0 ? `${row.entry.path} is not in the reading order` : row.entry.href}
                  onclick={() => row.at >= 0 && openEntry(row.entry, row.at)}
                >
                  <span class="label">{row.entry.title || baseName(row.entry.path)}</span>
                </button>
              </li>
            {/each}
            {#if fileRows.length > 0}
              <li class="group">Files</li>
              {#each fileRows as row (row.item.id)}
                <li>
                  <button
                    type="button"
                    class:active={row.at === index}
                    aria-current={row.at === index ? "true" : undefined}
                    title={row.item.id}
                    onclick={() => go(row.at)}
                  >
                    <span class="label">{row.item.label}</span>
                    <span class="note" aria-label="Audio">♪</span>
                  </button>
                </li>
              {/each}
            {/if}
          </ol>
        {:else}
          {#if reader.sidebar === "toc"}
            <p class="note-text">This book has no table of contents. Showing the reading order.</p>
          {/if}
          <ol bind:this={spineList}>
            {#each items as item, i (item.id)}
              <li>
                <button
                  type="button"
                  class:active={i === index}
                  aria-current={i === index ? "true" : undefined}
                  title={item.id}
                  onclick={() => go(i)}
                >
                  <span class="num">{i + 1}</span>
                  <span class="label">{item.label}</span>
                  {#if item.video}
                    <span class="note" aria-label="Video">▶</span>
                  {:else if item.kind === "audio" || item.overlay}
                    <span class="note" aria-label="Audio">♪</span>
                  {/if}
                </button>
              </li>
            {/each}
          </ol>
        {/if}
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

  .toolbar .toggle.on {
    color: #ffffff;
    border-color: #007acc;
    background: #2d2d30;
  }

  .appearance {
    position: relative;
    flex-shrink: 0;
  }

  .toolbar .aa {
    min-width: 30px;
    height: 26px;
    padding: 0 6px;
    color: #9d9d9d;
    background: transparent;
    border-color: transparent;
    font-size: 12px;
    font-weight: 600;
  }

  .toolbar .aa.on {
    color: #ffffff;
    border-color: #007acc;
    background: #2d2d30;
  }

  .popover {
    position: absolute;
    right: 0;
    top: calc(100% + 6px);
    z-index: 30;
    width: 280px;
    padding: 12px;
    box-sizing: border-box;
    background: #252526;
    border: 1px solid #454545;
    border-radius: 4px;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.45);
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

  .position {
    min-width: 90px;
    text-align: center;
    color: #9d9d9d;
  }

  .main {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .page {
    flex: 1;
    width: 100%;
    min-height: 0;
    border: none;
    background: #ffffff;
  }

  .spine {
    width: 240px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    background: #252526;
    border-left: 1px solid #3c3c3c;
  }

  .spine-head {
    padding: 8px 10px;
  }

  .segments {
    display: flex;
    gap: 2px;
    padding: 2px;
    background: #1e1e1e;
    border-radius: 4px;
  }

  .segments button {
    flex: 1;
    padding: 3px 6px;
    font-size: 12px;
    border: none;
    border-radius: 3px;
    background: transparent;
    color: #9d9d9d;
  }

  .segments button.on {
    background: #37373d;
    color: #ffffff;
  }

  .note-text {
    margin: 0;
    padding: 6px 10px;
    font-size: 12px;
    color: #9d9d9d;
  }

  .group {
    padding: 8px 10px 2px;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: #9d9d9d;
  }

  .spine button:disabled {
    color: #6e6e6e;
    cursor: default;
    background: transparent;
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
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .note {
    color: #4ec9b0;
  }
</style>
