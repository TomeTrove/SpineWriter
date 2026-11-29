<script lang="ts">
  import { baseName, epubUrl } from "../util";

  let { name, size }: { name: string; size: number } = $props();
</script>

<div class="audio">
  <h2>{baseName(name)}</h2>
  <p class="meta">{name} · {size.toLocaleString()} bytes</p>
  <!-- The epub:// protocol serves audio in byte ranges, so seeking and duration work. -->
  <audio controls preload="metadata" src={epubUrl(name)}>
    Your system cannot play this audio format.
  </audio>
</div>

<style>
  .audio {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    padding: 24px;
    color: #d4d4d4;
    text-align: center;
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

  audio {
    width: min(560px, 100%);
  }
</style>
