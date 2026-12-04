<script lang="ts">
  import { settings, LANGUAGES, type FormatOptions, type LanguageId } from "../../settings.svelte";
  import { formatText } from "../../format/format.ts";

  type Field = { key: keyof FormatOptions; label: string; kind: "number" | "boolean" | "select"; options?: string[] };

  const FIELDS: Field[] = [
    { key: "printWidth", label: "Print width", kind: "number" },
    { key: "tabWidth", label: "Indent width", kind: "number" },
    { key: "useTabs", label: "Indent with tabs", kind: "boolean" },
    { key: "endOfLine", label: "Line endings", kind: "select", options: ["lf", "crlf"] },
    { key: "insertFinalNewline", label: "End file with a newline", kind: "boolean" },
    { key: "singleAttributePerLine", label: "One attribute per line", kind: "boolean" },
    { key: "bracketSameLine", label: "Closing bracket on the same line", kind: "boolean" },
    { key: "blankLineBetweenParagraphs", label: "Blank line between paragraphs (XHTML, HTML)", kind: "boolean" },
    { key: "xmlWhitespaceSensitivity", label: "XML whitespace", kind: "select", options: ["strict", "ignore"] },
    { key: "htmlWhitespaceSensitivity", label: "HTML whitespace", kind: "select", options: ["css", "strict", "ignore"] },
    { key: "singleQuote", label: "Single quotes (CSS, JavaScript)", kind: "boolean" },
    { key: "proseWrap", label: "Markdown text wrapping", kind: "select", options: ["preserve", "always", "never"] },
  ];

  const SAMPLES: Record<LanguageId, { path: string; text: string }> = {
    xhtml: {
      path: "sample.xhtml",
      text: `<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>Sample</title><link rel="stylesheet" href="../style.css"/></head><body><h1>Chapter 1</h1><p>Some <em>text</em> with a <br/> break, and a long line that keeps going past the print width so the wrapping shows.</p><p>A second paragraph follows the first.</p></body></html>`,
    },
    xml: { path: "sample.opf", text: `<package version="3.0"><metadata><title>Book</title></metadata></package>` },
    html: { path: "sample.html", text: `<div><p class="a">Hello <b>world</b></p><img src="x.png" alt=""></div>` },
    css: { path: "sample.css", text: `body{margin:0;color:#333}h1,h2{font-weight:bold}` },
    json: { path: "sample.json", text: `{"title":"Book","tags":["a","b"],"n":1}` },
    markdown: { path: "sample.md", text: `# Title\n\nSome   text with *emphasis*.\n` },
    javascript: { path: "sample.js", text: `const add=(a,b)=>a+b;export default add` },
    yaml: { path: "sample.yaml", text: `title:   Book\ntags: [a,   b]\n` },
  };

  let language = $state<LanguageId>("xhtml");
  let preview = $state("");
  const override = $derived(settings.current.overrides[language] ?? {});

  // The preview shows the sample for the chosen language with the current settings.
  $effect(() => {
    const lang = language;
    const sample = SAMPLES[lang];
    const options = settings.formatFor(lang);
    formatText(sample.text, sample.path, lang, options).then((result) => {
      if (lang === language) preview = "error" in result ? `Could not format: ${result.error}` : result.text;
    });
  });

  function setGlobal(key: keyof FormatOptions, value: string | number | boolean) {
    settings.update((draft) => {
      (draft.format as unknown as Record<string, unknown>)[key] = value;
    });
  }

  /** Turns a language's own value for one option on or off. Off means "use the global value". */
  function setOverride(key: keyof FormatOptions, on: boolean) {
    settings.update((draft) => {
      const current = (draft.overrides[language] ?? {}) as Record<string, unknown>;
      if (on) current[key] = draft.format[key];
      else delete current[key];
      if (Object.keys(current).length === 0) delete draft.overrides[language];
      else draft.overrides[language] = current as never;
    });
  }

  function setOverrideValue(key: keyof FormatOptions, value: string | number | boolean) {
    settings.update((draft) => {
      const current = (draft.overrides[language] ?? {}) as Record<string, unknown>;
      current[key] = value;
      draft.overrides[language] = current as never;
    });
  }

  function valueOf(field: Field, source: Partial<FormatOptions> | FormatOptions): string | number | boolean {
    return (source as Record<string, unknown>)[field.key] as string | number | boolean;
  }

  function fromInput(field: Field, target: HTMLInputElement | HTMLSelectElement): string | number | boolean {
    if (field.kind === "boolean") return (target as HTMLInputElement).checked;
    if (field.kind === "number") return Number(target.value);
    return target.value;
  }
</script>

<div class="settings">
  <header>
    <h2>Formatting</h2>
    <p class="file">Saved in <code>{settings.path || "settings.json"}</code>. Edit it by hand and press Reload to apply.</p>
  </header>

  {#if settings.problem}
    <p class="problem" role="alert">{settings.problem}</p>
  {/if}

  <section>
    <h3>Formatting</h3>
    <p class="hint">These apply to every language unless a language overrides them below.</p>
    <div class="grid">
      {#each FIELDS as field (field.key)}
        <label>
          <span>{field.label}</span>
          {#if field.kind === "boolean"}
            <input
              type="checkbox"
              checked={valueOf(field, settings.current.format) as boolean}
              onchange={(e) => setGlobal(field.key, fromInput(field, e.currentTarget))}
            />
          {:else if field.kind === "number"}
            <input
              type="number"
              min="1"
              max="1000"
              value={valueOf(field, settings.current.format)}
              onchange={(e) => setGlobal(field.key, fromInput(field, e.currentTarget))}
            />
          {:else}
            <select onchange={(e) => setGlobal(field.key, fromInput(field, e.currentTarget))}>
              {#each field.options ?? [] as option (option)}
                <option value={option} selected={valueOf(field, settings.current.format) === option}>{option}</option>
              {/each}
            </select>
          {/if}
        </label>
      {/each}
    </div>
  </section>

  <section>
    <h3>Per-language overrides</h3>
    <label class="language">
      <span>Language</span>
      <select bind:value={language}>
        {#each LANGUAGES as lang (lang)}
          <option value={lang}>{lang}</option>
        {/each}
      </select>
    </label>
    <p class="hint">Tick an option to give {language} its own value. Unticked options use the global value.</p>
    <div class="grid">
      {#each FIELDS as field (field.key)}
        {@const own = field.key in override}
        <div class="override" class:own>
          <label class="tick">
            <input type="checkbox" checked={own} onchange={(e) => setOverride(field.key, e.currentTarget.checked)} />
            <span>{field.label}</span>
          </label>
          {#if field.kind === "boolean"}
            <input
              type="checkbox"
              disabled={!own}
              checked={valueOf(field, own ? override : settings.current.format) as boolean}
              onchange={(e) => setOverrideValue(field.key, fromInput(field, e.currentTarget))}
            />
          {:else if field.kind === "number"}
            <input
              type="number"
              min="1"
              max="1000"
              disabled={!own}
              value={valueOf(field, own ? override : settings.current.format)}
              onchange={(e) => setOverrideValue(field.key, fromInput(field, e.currentTarget))}
            />
          {:else}
            <select disabled={!own} onchange={(e) => setOverrideValue(field.key, fromInput(field, e.currentTarget))}>
              {#each field.options ?? [] as option (option)}
                <option value={option} selected={valueOf(field, own ? override : settings.current.format) === option}>{option}</option>
              {/each}
            </select>
          {/if}
        </div>
      {/each}
    </div>
  </section>

  <section>
    <h3>Preview ({language})</h3>
    <pre class="preview">{preview}</pre>
  </section>

  <section class="actions">
    <button type="button" onclick={() => settings.reload()}>Reload from file</button>
    <button type="button" class="danger" onclick={() => settings.reset()}>Reset to defaults</button>
  </section>
</div>

<style>
  .settings {
    flex: 1;
    max-width: 880px;
    margin: 0 auto;
    padding: 24px 28px;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 18px;
    color: #d4d4d4;
  }

  h2 {
    margin: 0 0 4px;
    font-size: 16px;
  }

  h3 {
    margin: 0 0 6px;
    font-size: 13px;
    color: #cccccc;
  }

  .file,
  .hint {
    margin: 0;
    color: #9d9d9d;
    font-size: 12px;
  }

  .problem {
    margin: 0;
    padding: 8px 10px;
    background: #5a1d1d;
    color: #f4b6aa;
    border-radius: 4px;
    font-size: 12px;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
    gap: 10px 16px;
  }

  label {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
  }

  label span {
    color: #9d9d9d;
  }

  input[type="number"],
  select {
    width: 100%;
    box-sizing: border-box;
  }

  .language {
    max-width: 240px;
    margin-bottom: 6px;
  }

  .override {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px;
    border: 1px solid #3c3c3c;
    border-radius: 4px;
    opacity: 0.8;
  }

  .override.own {
    border-color: #007acc;
    opacity: 1;
  }

  .tick {
    flex-direction: row;
    align-items: center;
    gap: 6px;
  }

  .preview {
    margin: 0;
    padding: 10px;
    min-height: 120px;
    background: #181818;
    border: 1px solid #3c3c3c;
    border-radius: 4px;
    font-family: Consolas, monospace;
    font-size: 12px;
    white-space: pre;
    overflow: auto;
  }

  .actions {
    flex-direction: row;
    gap: 8px;
  }

  .danger {
    color: #f48771;
  }
</style>
