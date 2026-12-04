<script lang="ts">
  import { ui, type View } from "./ui.svelte";

  interface Item {
    view: View;
    label: string;
    icon: string;
  }

  // Simple outline icons (24x24 viewBox, stroke-based).
  const main: Item[] = [
    { view: "metadata", label: "Metadata", icon: "M4 6h16M4 12h16M4 18h10" },
    { view: "reader", label: "Reader", icon: "M4 5a2 2 0 0 1 2-2h12v16H6a2 2 0 0 0-2 2zM4 19a2 2 0 0 1 2-2h12" },
    { view: "files", label: "Files", icon: "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" },
    { view: "find", label: "Find & Replace", icon: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4.2-4.2" },
    { view: "scripts", label: "Scripts", icon: "M8 6l-4 6 4 6M16 6l4 6-4 6M14 4l-4 16" },
  ];
  const settings: Item = {
    view: "settings",
    label: "Settings",
    icon: "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z",
  };
</script>

{#snippet button(item: Item)}
  <button
    class="rail-button"
    class:active={ui.view === item.view}
    title={item.label}
    aria-label={item.label}
    aria-current={ui.view === item.view ? "page" : undefined}
    onclick={() => ui.setView(item.view)}
  >
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path d={item.icon} />
    </svg>
  </button>
{/snippet}

<nav class="rail" aria-label="Views">
  {#each main as item (item.view)}
    {@render button(item)}
  {/each}
  <div class="spacer"></div>
  {@render button(settings)}
</nav>

<style>
  .rail {
    width: 48px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    padding: 6px 0;
    background: #181818;
    border-right: 1px solid #3c3c3c;
  }

  .spacer {
    flex: 1;
  }

  .rail-button {
    width: 36px;
    height: 36px;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    border: 1px solid transparent;
    border-radius: 6px;
    background: transparent;
    color: #858585;
  }

  .rail-button:hover {
    color: #d4d4d4;
    background: #2a2d2e;
  }

  .rail-button.active {
    color: #ffffff;
    border-color: #007acc;
    background: #252526;
  }

  .rail-button:focus-visible {
    outline: 2px solid #007acc;
    outline-offset: 1px;
  }

  svg {
    width: 20px;
    height: 20px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
