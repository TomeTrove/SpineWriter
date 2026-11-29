<script lang="ts">
  import { media } from "../media.svelte";
  import { baseName } from "../util";

  let { fallbackTitle }: { fallbackTitle: string } = $props();

  // The video element is always in the page (see the engine). While a video item is shown,
  // it is placed over this frame and follows its position; otherwise it is hidden.
  let frame: HTMLDivElement | undefined = $state();
  $effect(() => {
    if (!frame || !media.source?.isVideo || media.preparing) {
      media.placeAt(null);
      return;
    }
    const element = frame;
    const place = () => media.placeAt(element.getBoundingClientRect());
    place();
    const observer = new ResizeObserver(place);
    observer.observe(element);
    window.addEventListener("scroll", place, true);
    window.addEventListener("resize", place);
    return () => {
      observer.disconnect();
      window.removeEventListener("scroll", place, true);
      window.removeEventListener("resize", place);
      media.placeAt(null);
    };
  });

  const progress = $derived(
    media.preparing && media.preparing.total > 0
      ? Math.floor((media.preparing.done / media.preparing.total) * 100)
      : null,
  );
</script>

<div class="stage">
  {#if media.source?.isVideo}
    <div class="picture">
      <div class="frame" bind:this={frame}></div>
      {#if media.preparing}
        <div class="preparing" role="status">
          <span>Preparing video{progress !== null ? ` · ${progress}%` : "…"}</span>
          <div class="bar"><div style="width: {progress ?? 0}%"></div></div>
        </div>
      {/if}
    </div>
  {:else}
    <div class="cover">
      {#if media.coverUrl}
        <img src={media.coverUrl} alt="Cover art" />
      {:else}
        <div class="no-cover" aria-hidden="true">♪</div>
      {/if}
    </div>
  {/if}
  <h2>{media.info?.title ?? baseName(fallbackTitle)}</h2>
  {#if media.info && (media.info.artist || media.info.album)}
    <p class="sub">{[media.info.artist, media.info.album].filter(Boolean).join(" · ")}</p>
  {/if}
  {#if media.error}
    <p class="error" role="alert">{media.error}</p>
  {/if}
</div>

<style>
  .stage {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 16px 24px;
    color: #d4d4d4;
    text-align: center;
    overflow: auto;
  }

  .picture {
    position: relative;
    flex: 1;
    min-height: 0;
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    background: #000;
  }

  .frame {
    width: 100%;
    height: 100%;
    min-height: 120px;
  }

  .preparing {
    position: absolute;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    width: min(320px, 80%);
    padding: 12px 14px;
    background: rgba(20, 20, 20, 0.9);
    border-radius: 6px;
    color: #d4d4d4;
    font-size: 13px;
  }

  .bar {
    margin-top: 8px;
    height: 4px;
    background: #3c3c3c;
    border-radius: 2px;
    overflow: hidden;
  }

  .bar div {
    height: 100%;
    background: #007acc;
    transition: width 0.2s;
  }

  .cover {
    width: min(240px, 50%);
    aspect-ratio: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    background: #2d2d2d;
    border-radius: 6px;
    overflow: hidden;
  }

  .cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .no-cover {
    font-size: 64px;
    color: #4d4d4d;
  }

  h2 {
    margin: 0;
    font-size: 18px;
    font-weight: 600;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sub {
    margin: 0;
    color: #9d9d9d;
  }

  .error {
    margin: 0;
    color: #f48771;
  }
</style>
