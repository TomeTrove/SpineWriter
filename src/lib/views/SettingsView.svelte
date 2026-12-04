<script lang="ts">
  import { ui, type SettingsPage } from "../ui.svelte";
  import FormattingSettings from "./settings/FormattingSettings.svelte";
  import GeneralSettings from "./settings/GeneralSettings.svelte";
  import MetadataSettings from "./settings/MetadataSettings.svelte";
  import ReaderSettings from "./settings/ReaderSettings.svelte";

  const PAGES: { id: SettingsPage; label: string }[] = [
    { id: "general", label: "General" },
    { id: "formatting", label: "Formatting" },
    { id: "reader", label: "Reader" },
    { id: "metadata", label: "Metadata" },
  ];
</script>

<div class="shell">
  <nav class="pages" aria-label="Settings pages">
    {#each PAGES as page (page.id)}
      <button
        type="button"
        class:active={ui.settingsPage === page.id}
        aria-current={ui.settingsPage === page.id ? "page" : undefined}
        onclick={() => (ui.settingsPage = page.id)}>{page.label}</button
      >
    {/each}
  </nav>

  <div class="page">
    {#if ui.settingsPage === "formatting"}
      <FormattingSettings />
    {:else if ui.settingsPage === "reader"}
      <ReaderSettings />
    {:else if ui.settingsPage === "metadata"}
      <MetadataSettings />
    {:else}
      <GeneralSettings />
    {/if}
  </div>
</div>

<style>
  .shell {
    flex: 1;
    min-width: 0;
    display: flex;
    background: #1e1e1e;
    color: #d4d4d4;
  }

  .pages {
    width: 200px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 12px 8px;
    background: #252526;
    border-right: 1px solid #3c3c3c;
  }

  .pages button {
    padding: 6px 10px;
    border: 1px solid transparent;
    border-radius: 3px;
    background: transparent;
    color: #cccccc;
    text-align: left;
    font: inherit;
    font-size: 13px;
  }

  .pages button:hover {
    background: #2a2d2e;
  }

  .pages button.active {
    background: #37373d;
    border-color: #007acc;
    color: #ffffff;
  }

  .page {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    overflow: auto;
  }
</style>
