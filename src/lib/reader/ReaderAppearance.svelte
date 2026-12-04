<script lang="ts">
  import { settings } from "../settings.svelte";
  import {
    DEFAULT_READER,
    READER_ALIGNS,
    READER_FONTS,
    READER_MARGINS,
    READER_SIZE,
    READER_SPACINGS,
    READER_THEMES,
    READER_WIDTHS,
    type ReaderSettings,
  } from "../format/options.ts";

  const reader = $derived(settings.current.reader);

  const LABELS: Record<string, string> = {
    book: "Book default",
    light: "Light",
    sepia: "Sepia",
    dark: "Dark",
    serif: "Serif",
    sans: "Sans-serif",
    mono: "Monospace",
    narrow: "Narrow",
    medium: "Medium",
    wide: "Wide",
    left: "Left",
    justify: "Justified",
    small: "Small",
    large: "Large",
  };

  function set<K extends keyof ReaderSettings>(key: K, value: ReaderSettings[K]): void {
    settings.update((draft) => {
      draft.reader[key] = value;
    });
  }

  function changeSize(delta: number): void {
    const next = reader.textSize + delta;
    set("textSize", Math.min(READER_SIZE.max, Math.max(READER_SIZE.min, next)));
  }

  function reset(): void {
    settings.update((draft) => {
      draft.reader = { ...DEFAULT_READER };
    });
  }
</script>

<div class="appearance">
  <div class="row">
    <span class="label">Theme</span>
    <div class="themes" role="group" aria-label="Theme">
      {#each READER_THEMES as theme (theme)}
        <button
          type="button"
          class="theme {theme}"
          class:active={reader.theme === theme}
          aria-pressed={reader.theme === theme}
          onclick={() => set("theme", theme)}>{LABELS[theme]}</button
        >
      {/each}
    </div>
  </div>

  <label class="row">
    <span class="label">Font</span>
    <select value={reader.font} onchange={(e) => set("font", e.currentTarget.value as ReaderSettings["font"])}>
      {#each READER_FONTS as font (font)}
        <option value={font}>{LABELS[font]}</option>
      {/each}
    </select>
  </label>

  <div class="row">
    <span class="label">Text size</span>
    <div class="size">
      <button type="button" onclick={() => changeSize(-READER_SIZE.step)} disabled={reader.textSize <= READER_SIZE.min} aria-label="Smaller text">−</button>
      <span class="value">{reader.textSize}%</span>
      <button type="button" onclick={() => changeSize(READER_SIZE.step)} disabled={reader.textSize >= READER_SIZE.max} aria-label="Larger text">+</button>
    </div>
  </div>

  <label class="row">
    <span class="label">Line spacing</span>
    <select
      value={String(reader.lineSpacing)}
      onchange={(e) => set("lineSpacing", Number(e.currentTarget.value) as ReaderSettings["lineSpacing"])}
    >
      {#each READER_SPACINGS as spacing (spacing)}
        <option value={String(spacing)}>{spacing === 0 ? "Book default" : spacing.toFixed(1)}</option>
      {/each}
    </select>
  </label>

  <label class="row">
    <span class="label">Page width</span>
    <select value={reader.width} onchange={(e) => set("width", e.currentTarget.value as ReaderSettings["width"])}>
      {#each READER_WIDTHS as width (width)}
        <option value={width}>{LABELS[width]}</option>
      {/each}
    </select>
  </label>

  <label class="row">
    <span class="label">Margins</span>
    <select value={reader.margins} onchange={(e) => set("margins", e.currentTarget.value as ReaderSettings["margins"])}>
      {#each READER_MARGINS as margins (margins)}
        <option value={margins}>{LABELS[margins]}</option>
      {/each}
    </select>
  </label>

  <label class="row">
    <span class="label">Alignment</span>
    <select value={reader.align} onchange={(e) => set("align", e.currentTarget.value as ReaderSettings["align"])}>
      {#each READER_ALIGNS as align (align)}
        <option value={align}>{LABELS[align]}</option>
      {/each}
    </select>
  </label>

  <div class="actions">
    <button type="button" onclick={reset}>Reset to book defaults</button>
  </div>
</div>

<style>
  .appearance {
    display: flex;
    flex-direction: column;
    gap: 10px;
    font-size: 12px;
    color: #d4d4d4;
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .label {
    color: #9d9d9d;
    flex-shrink: 0;
  }

  select {
    min-width: 140px;
    font: inherit;
    font-size: 12px;
  }

  .themes {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    justify-content: flex-end;
  }

  .theme {
    padding: 3px 8px;
    border: 1px solid #454545;
    border-radius: 3px;
    font-size: 12px;
  }

  .theme.active {
    border-color: #007acc;
    box-shadow: inset 0 0 0 1px #007acc;
  }

  .theme.light {
    background: #ffffff;
    color: #1a1a1a;
  }

  .theme.sepia {
    background: #f4ecd8;
    color: #3b2f1e;
  }

  .theme.dark {
    background: #1e1e1e;
    color: #d4d4d4;
  }

  .size {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .size button {
    width: 26px;
    padding: 2px 0;
  }

  .value {
    min-width: 46px;
    text-align: center;
  }

  .actions {
    display: flex;
    justify-content: flex-end;
  }
</style>
