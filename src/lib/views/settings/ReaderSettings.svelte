<script lang="ts">
  import ReaderAppearance from "../../reader/ReaderAppearance.svelte";
  import { settings } from "../../settings.svelte";
  import { appearanceCss } from "../../reader/appearance.ts";

  /** The preview uses the same CSS as the Reader, scoped to the preview box. */
  const css = $derived(appearanceCss(settings.current.reader, ".sample"));

  // A fresh style element for each change, removed when this page closes, so the preview always shows
  // the current settings.
  $effect(() => {
    const style = document.createElement("style");
    style.textContent = css;
    document.head.appendChild(style);
    return () => style.remove();
  });
</script>

<div class="reader-settings">
  <header>
    <h2>Reader</h2>
  </header>

  <section>
    <h3>Appearance</h3>
    <p class="hint">
      How chapters look in the Reader. The same controls are in the Reader's Aa button, so you can change them while reading.
      "Book default" keeps the book's own look.
    </p>
    <ReaderAppearance />
  </section>

  <section>
    <h3>Preview</h3>
    <div class="sample">
      <p>Chapter One</p>
      <p>
        The rain had stopped by the time she reached the station, and the platform was wet and quiet. She stood under
        the clock and counted the minutes, the way she had every evening since the spring, watching the empty tracks.
      </p>
      <p>A second paragraph shows the spacing between them.</p>
    </div>
  </section>
</div>

<style>
  .reader-settings {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 18px;
    padding: 24px 28px;
    box-sizing: border-box;
    max-width: 640px;
    margin: 0 auto;
    color: #d4d4d4;
  }

  h2 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
  }

  h3 {
    margin: 0 0 6px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: #9d9d9d;
  }

  section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .hint {
    margin: 0;
    color: #9d9d9d;
    font-size: 12px;
  }

  .sample {
    padding: 18px 20px;
    border: 1px solid #3c3c3c;
    border-radius: 4px;
    background: #ffffff;
    color: #1a1a1a;
    font-size: 14px;
  }

  .sample p {
    margin: 0 0 0.8em;
  }

  .sample p:first-child {
    font-weight: 600;
  }
</style>
