<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../../api";
  import { notify } from "../../notify.svelte";
  import { settings } from "../../settings.svelte";
  import { store } from "../../state.svelte";

  let folder = $state("");
  let error = $state<string | null>(null);
  let settingsError = $state<string | null>(null);

  /** Opens settings.json as a tab in the Files editor. */
  async function openSettings(): Promise<void> {
    try {
      await store.openExternal(settings.path);
      settingsError = null;
    } catch (e) {
      settingsError = String(e);
    }
  }

  onMount(async () => {
    try {
      folder = await api.scriptsDir();
    } catch (e) {
      error = String(e);
    }
  });

  /** Points the Scripts tab at another folder. Its scripts are listed the next time the tab opens. */
  async function chooseFolder(): Promise<void> {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const picked = await open({ directory: true, multiple: false });
    if (typeof picked !== "string") return;
    try {
      folder = await api.setScriptsDir(picked);
      error = null;
      notify.success("Scripts folder changed.");
    } catch (e) {
      error = String(e);
    }
  }
</script>

<div class="general">
  <header>
    <h2>General</h2>
  </header>

  <section>
    <h3>Scripts</h3>
    <p class="hint">
      Scripts are TypeScript files in this folder. Run them from the Scripts tab. Edit them in any editor.
    </p>
    <div class="folder">
      <span class="label">Folder</span>
      <code title={folder}>{folder || "…"}</code>
    </div>
    <div class="actions">
      <button type="button" onclick={chooseFolder}>Choose folder…</button>
    </div>
    <div class="chrome">
      <label class="check">
        <input
          type="checkbox"
          checked={settings.current.scripts.allowChrome}
          onchange={(e) => {
            const on = (e.currentTarget as HTMLInputElement).checked;
            settings.update((d) => (d.scripts.allowChrome = on));
          }}
        />
        Allow scripts to control Chrome
      </label>
      <p class="hint">
        Scripts can open web pages in Chrome, for example to scrape them. Each run asks before it first uses
        Chrome. Chrome that a script starts is closed when the run ends.
      </p>
      <label class="field">
        <span>Chrome location (leave blank to find it)</span>
        <input
          type="text"
          value={settings.current.scripts.chromePath}
          onchange={(e) => {
            const path = (e.currentTarget as HTMLInputElement).value;
            settings.update((d) => (d.scripts.chromePath = path));
          }}
        />
      </label>
    </div>
    {#if error}
      <p class="error" role="alert">{error}</p>
    {/if}
  </section>

  <section>
    <h3>Settings file</h3>
    <p class="hint">
      Formatting and other settings are kept in settings.json. Open its folder to back it up, share it, or edit it in any editor.
    </p>
    <div class="folder">
      <span class="label">File</span>
      <code title={settings.path}>{settings.path || "…"}</code>
    </div>
    <div class="actions">
      <button type="button" onclick={openSettings} disabled={!settings.path}>Edit settings.json</button>
    </div>
    {#if settingsError}
      <p class="error" role="alert">{settingsError}</p>
    {/if}
  </section>
</div>

<style>
  .general {
    flex: 1;
    max-width: 880px;
    margin: 0 auto;
    padding: 24px 28px;
    display: flex;
    flex-direction: column;
    gap: 18px;
    color: #d4d4d4;
  }

  h2 {
    margin: 0;
    font-size: 16px;
  }

  h3 {
    margin: 0 0 6px;
    font-size: 13px;
    color: #cccccc;
  }

  .hint {
    margin: 0 0 10px;
    color: #9d9d9d;
    font-size: 12px;
  }

  .label {
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: #9d9d9d;
  }

  .folder {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
  }

  .folder code {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: #d4d4d4;
  }

  .actions {
    margin-top: 10px;
  }

  .chrome {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 14px;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .chrome .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
  }

  .chrome input[type="text"] {
    font: inherit;
    color: #d4d4d4;
    background: #3c3c3c;
    border: 1px solid #3c3c3c;
    border-radius: 3px;
    padding: 6px 8px;
  }

  .error {
    margin: 8px 0 0;
    color: #f48771;
    font-size: 12px;
  }
</style>
