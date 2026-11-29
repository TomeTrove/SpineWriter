<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { api } from "../api";
  import { baseName, epubUrl } from "../util";

  let { name, size }: { name: string; size: number } = $props();

  let ready = $state(false);
  let error = $state<string | null>(null);
  let percent = $state<number | null>(null);

  // Large compressed videos are unpacked first (so they can seek); progress is shown meanwhile.
  $effect(() => {
    const entry = name;
    let cancelled = false;
    ready = false;
    error = null;
    percent = null;
    const unlisten = listen<{ name: string; done: number; total: number }>("unpack-progress", (event) => {
      if (event.payload.name === entry && event.payload.total > 0) {
        percent = Math.floor((event.payload.done / event.payload.total) * 100);
      }
    });
    api
      .prepareEntry(entry)
      .then(() => {
        if (!cancelled) ready = true;
      })
      .catch((e) => {
        if (!cancelled) error = String(e);
      });
    return () => {
      cancelled = true;
      void unlisten.then((fn) => fn());
    };
  });
</script>

<div class="video">
  <h2>{baseName(name)}</h2>
  <p class="meta">{name} · {size.toLocaleString()} bytes</p>
  {#if error}
    <p class="error" role="alert">{error}</p>
  {:else if !ready}
    <p class="meta" role="status">Preparing video{percent !== null ? ` · ${percent}%` : "…"}</p>
  {:else}
    <!-- The epub:// protocol serves video in byte ranges, so seeking works.
         Captions (<track>) are not supported yet. -->
    <!-- svelte-ignore a11y_media_has_caption -->
    <video controls preload="metadata" src={epubUrl(name)}></video>
  {/if}
</div>

<style>
  .video {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 24px;
    color: #d4d4d4;
    text-align: center;
    min-height: 0;
  }

  h2 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
  }

  .meta {
    margin: 0;
    color: #6e6e6e;
    font-size: 12px;
  }

  .error {
    margin: 0;
    color: #f48771;
  }

  video {
    width: min(900px, 100%);
    max-height: 70%;
    background: #000;
  }
</style>
