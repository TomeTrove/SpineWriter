<script lang="ts">
  import { media } from "../media.svelte";
  import { formatTime } from "../util";

  /**
   * - full: an audio item is selected; seek, transport and the chapter list.
   * - compact: a read-aloud chapter is shown; sentence controls and speed.
   * - mini: another page is shown while audio is loaded; one row.
   */
  let {
    mode,
    onCollapse,
    onExpand,
    onOpenOwner,
    onMiniPlay,
  }: {
    mode: "full" | "compact" | "mini";
    onCollapse?: () => void;
    onExpand?: () => void;
    onOpenOwner?: () => void;
    /** Mini bar play: a paused video returns to its item and plays from there. */
    onMiniPlay?: () => void;
  } = $props();

  function miniPlay(): void {
    if (media.source?.isVideo && media.element.paused) {
      onMiniPlay?.();
    } else {
      media.toggle();
    }
  }

  let chapterList: HTMLElement | undefined = $state();
  $effect(() => {
    void media.chapterIndex;
    if (mode === "full") {
      chapterList?.querySelector<HTMLElement>("button.active")?.scrollIntoView({ block: "nearest" });
    }
  });

  const sentenceCount = $derived(media.overlay?.length ?? 0);
</script>

{#if mode === "mini"}
  <div class="mini">
    <button type="button" class="round" onclick={miniPlay} aria-label={media.playing ? "Pause" : "Play"}>
      {media.playing ? "❚❚" : "▶"}
    </button>
    <button type="button" class="title" onclick={() => onOpenOwner?.()} title="Show this audio">
      {media.info?.title ?? "Audio"}
    </button>
    <span class="time">{formatTime(media.position)} / {formatTime(media.duration)}</span>
    <button type="button" onclick={() => onExpand?.()} aria-label="Show player controls">▴</button>
  </div>
{:else}
  <div class="sheet" class:compact={mode === "compact"}>
    <div class="top">
      <div class="seek">
        <span class="time">{formatTime(media.position)}</span>
        <input
          type="range"
          min="0"
          max={media.duration || 0}
          step="0.1"
          value={media.position}
          disabled={!media.duration}
          aria-label="Seek"
          oninput={(e) => media.seek(Number((e.currentTarget as HTMLInputElement).value))}
        />
        <span class="time">{formatTime(media.duration)}</span>
      </div>
      {#if onCollapse}
        <button type="button" onclick={() => onCollapse?.()} aria-label="Hide player">▾</button>
      {/if}
    </div>

    <div class="controls">
      {#if mode === "full"}
        <button type="button" onclick={() => media.previousChapter()} aria-label="Previous chapter">⏮</button>
        <button type="button" onclick={() => media.skip(-15)} aria-label="Back 15 seconds">−15s</button>
        <button type="button" class="play" onclick={() => media.toggle()} aria-label={media.playing ? "Pause" : "Play"}>
          {media.playing ? "Pause" : "Play"}
        </button>
        <button type="button" onclick={() => media.skip(30)} aria-label="Forward 30 seconds">+30s</button>
        <button type="button" onclick={() => media.nextChapter()} aria-label="Next chapter">⏭</button>
        {#if media.source?.isVideo}
          <button type="button" onclick={() => void media.element.requestFullscreen?.()} aria-label="Full screen">⛶</button>
        {/if}
      {:else}
        <button type="button" onclick={() => media.previousSentence()} aria-label="Previous sentence">◂ Sentence</button>
        <button type="button" class="play" onclick={() => media.toggle()} aria-label={media.playing ? "Pause" : "Play"}>
          {media.playing ? "Pause" : "Play"}
        </button>
        <button type="button" onclick={() => media.nextSentence()} aria-label="Next sentence">Sentence ▸</button>
        <span class="count">{media.sentence + 1} of {sentenceCount}</span>
        <button type="button" onclick={() => media.cycleSpeed()} aria-label="Playback speed">{media.rate}×</button>
      {/if}
    </div>

    {#if mode === "full"}
      <div class="chapters">
        {#if media.info && media.info.chapters.length > 0}
          <ol bind:this={chapterList}>
            {#each media.info.chapters as chapter, i (i)}
              <li>
                <button
                  type="button"
                  class:active={i === media.chapterIndex}
                  aria-current={i === media.chapterIndex ? "true" : undefined}
                  onclick={() => media.jumpToChapter(i)}
                >
                  <span class="time">{formatTime(chapter.start_ms / 1000)}</span>
                  <span class="name">{chapter.title || `Chapter ${i + 1}`}</span>
                </button>
              </li>
            {/each}
          </ol>
        {:else}
          <p class="none">This file has no chapters.</p>
        {/if}
      </div>
    {/if}
  </div>
{/if}

<style>
  .sheet {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 12px;
    background: #252526;
    border-top: 1px solid #3c3c3c;
    color: #d4d4d4;
    max-height: 45%;
  }

  .sheet.compact {
    max-height: none;
  }

  .top {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .seek {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .seek input {
    flex: 1;
  }

  .time {
    font-variant-numeric: tabular-nums;
    color: #9d9d9d;
    font-size: 12px;
    min-width: 3.5em;
  }

  .controls {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
  }

  .controls .play {
    min-width: 84px;
  }

  .count {
    color: #9d9d9d;
    font-size: 12px;
    min-width: 6em;
    text-align: center;
  }

  .chapters {
    overflow: auto;
    min-height: 0;
    border-top: 1px solid #3c3c3c;
  }

  .none {
    margin: 0;
    padding: 6px 0;
    color: #6e6e6e;
  }

  ol {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .chapters button {
    width: 100%;
    display: flex;
    gap: 10px;
    align-items: baseline;
    padding: 4px 6px;
    border: none;
    border-radius: 0;
    background: transparent;
    text-align: left;
    color: #d4d4d4;
  }

  .chapters button:hover {
    background: #2a2d2e;
  }

  .chapters button.active {
    background: #37373d;
    color: #ffffff;
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mini {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 10px;
    background: #252526;
    border-top: 1px solid #3c3c3c;
    color: #d4d4d4;
  }

  .mini .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    text-align: left;
    border: none;
    background: transparent;
  }

  .round {
    width: 30px;
    height: 30px;
    padding: 0;
    border-radius: 15px;
  }
</style>
