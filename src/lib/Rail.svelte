<script lang="ts">
  import { ui, type View } from "./ui.svelte";

  interface Item {
    view: View;
    label: string;
    icon: string;
  }

  // Simple outline icons (24x24 viewBox, stroke-based).
  const main: Item[] = [
    { view: "reader", label: "Reader", icon: "M4 5a2 2 0 0 1 2-2h12v16H6a2 2 0 0 0-2 2zM4 19a2 2 0 0 1 2-2h12" },
    { view: "metadata", label: "Metadata", icon: "M4 6h16M4 12h16M4 18h10" },
    { view: "files", label: "Files", icon: "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" },
    { view: "find", label: "Find & Replace", icon: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4.2-4.2" },
    { view: "scripts", label: "Scripts", icon: "M8 6l-4 6 4 6M16 6l4 6-4 6M14 4l-4 16" },
    { view: "claude", label: "Claude", icon: "M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z" },
  ];
  const settings: Item = {
    view: "settings",
    label: "Settings",
    icon: "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM4 12h2m12 0h2M12 4v2m0 12v2",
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
  <img class="brand" src="/favicon.svg" alt="SpineWriter" width="30" height="30" />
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

  .brand {
    width: 30px;
    height: 30px;
    margin: 2px 0 6px;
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
