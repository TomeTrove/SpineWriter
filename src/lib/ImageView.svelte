<script lang="ts">
  import { store } from "./state.svelte";
  import { mimeFor } from "./util";

  let { name }: { name: string } = $props();

  let url = $state<string | null>(null);
  let error = $state<string | null>(null);

  $effect(() => {
    const entry = name;
    let cancelled = false;
    let objectUrl: string | null = null;

    store
      .readBytes(entry)
      .then((bytes) => {
        if (cancelled) return;
        objectUrl = URL.createObjectURL(new Blob([bytes as BlobPart], { type: mimeFor(entry) }));
        url = objectUrl;
      })
      .catch((e) => {
        if (!cancelled) error = String(e);
      });

    return () => {
      cancelled = true;
      if (objectUrl) URL.revokeObjectURL(objectUrl);
      url = null;
      error = null;
    };
  });
</script>

<div class="image-view">
  {#if error}
    <p class="message">{error}</p>
  {:else if url}
    <img src={url} alt={name} />
  {/if}
</div>

<style>
  .image-view {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: auto;
    padding: 24px;
    background: repeating-conic-gradient(#2a2a2a 0% 25%, #242424 0% 50%) 50% / 24px 24px;
  }

  img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
  }

  .message {
    color: #f48771;
  }
</style>
