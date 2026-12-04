<script lang="ts">
  import { api } from "../api";
  import { notify } from "../notify.svelte";
  import { isWebAddress } from "./links";

  let {
    list = $bindable(),
    legend,
    addLabel,
    onCommit,
  }: {
    /** The addresses, one per row. Empty rows are dropped when the book is saved. */
    list: string[];
    legend: string;
    addLabel: string;
    onCommit: () => void;
  } = $props();

  function remove(index: number) {
    list.splice(index, 1);
    onCommit();
  }

  async function open(url: string) {
    try {
      await api.openLink(url);
    } catch (e) {
      notify.error(`Could not open the link: ${e}`);
    }
  }
</script>

<fieldset>
  <legend>{legend}</legend>
  {#each list as _link, i (i)}
    <div class="row">
      <input
        type="text"
        bind:value={list[i]}
        onchange={onCommit}
        placeholder="https://"
        aria-label="{legend} {i + 1}"
      />
      <button
        type="button"
        class="open"
        disabled={!isWebAddress(list[i])}
        onclick={() => open(list[i])}
        title={isWebAddress(list[i]) ? "Open in browser" : "Enter a web address starting with https:// to open it"}
      >Open</button>
      <button type="button" onclick={() => remove(i)} aria-label="Remove {legend.toLowerCase()} {i + 1}">×</button>
    </div>
  {/each}
  <button type="button" class="add" onclick={() => list.push("")}>{addLabel}</button>
</fieldset>

<style>
  fieldset {
    display: flex;
    flex-direction: column;
    gap: 4px;
    border: none;
    padding: 0;
    margin: 0;
  }

  legend {
    font-size: 12px;
    color: #9d9d9d;
    padding: 0;
    margin-bottom: 4px;
  }

  input {
    font: inherit;
    color: #d4d4d4;
    background: #3c3c3c;
    border: 1px solid #3c3c3c;
    border-radius: 3px;
    padding: 6px 8px;
    width: 100%;
    box-sizing: border-box;
  }

  input:focus {
    outline: 1px solid #007acc;
    border-color: #007acc;
  }

  .row {
    display: flex;
    gap: 6px;
    margin-bottom: 6px;
  }

  .row button {
    flex-shrink: 0;
  }

  .add {
    align-self: flex-start;
  }
</style>
