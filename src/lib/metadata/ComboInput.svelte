<script lang="ts">
  // A text field with suggestions drawn in the app's style, the same list the subject headings use.
  // Typing any value is still allowed. onCommit runs when a value is picked, or the field loses focus.
  let {
    value = $bindable(""),
    ariaLabel,
    options = [],
    placeholder = "",
    width,
    onCommit,
  }: {
    value: string;
    ariaLabel: string;
    options?: string[];
    placeholder?: string;
    width?: string;
    onCommit: (value: string) => void;
  } = $props();

  const listId = `combo-${Math.random().toString(36).slice(2)}`;
  let open = $state(false);
  let active = $state(-1);

  const suggestions = $derived.by(() => {
    const query = value.trim().toLowerCase();
    return options
      .filter((o) => o.toLowerCase().includes(query) && o.toLowerCase() !== query)
      .sort((a, b) => a.localeCompare(b));
  });

  function pick(option: string) {
    value = option;
    open = false;
    active = -1;
    onCommit(option);
  }

  function onKeydown(event: KeyboardEvent) {
    if (!open && event.key === "ArrowDown" && suggestions.length > 0) {
      open = true;
      active = 0;
      event.preventDefault();
    } else if (open && suggestions.length > 0 && event.key === "ArrowDown") {
      active = (active + 1) % suggestions.length;
      event.preventDefault();
    } else if (open && suggestions.length > 0 && event.key === "ArrowUp") {
      active = (active - 1 + suggestions.length) % suggestions.length;
      event.preventDefault();
    } else if (open && event.key === "Enter" && active >= 0) {
      event.preventDefault();
      pick(suggestions[active]);
    } else if (event.key === "Escape") {
      open = false;
      active = -1;
    }
  }

  function onBlur() {
    open = false;
    active = -1;
    onCommit(value);
  }
</script>

<div class="combo" style:width style:flex={width ? `0 0 ${width}` : undefined}>
  <input
    type="text"
    role="combobox"
    aria-label={ariaLabel}
    aria-expanded={open && suggestions.length > 0}
    aria-autocomplete="list"
    aria-controls={listId}
    {placeholder}
    bind:value
    onfocus={() => (open = true)}
    oninput={() => {
      open = true;
      active = -1;
    }}
    onkeydown={onKeydown}
    onblur={onBlur}
  />
  {#if open && suggestions.length > 0}
    <!-- mousedown on the list (including its scrollbar) keeps focus in the field, so it stays open -->
    <ul class="suggestions" id={listId} role="listbox" onmousedown={(e) => e.preventDefault()}>
      {#each suggestions as option, i (option)}
        <li role="option" aria-selected={i === active}>
          <button
            type="button"
            class:active={i === active}
            onmousedown={(e) => {
              e.preventDefault();
              pick(option);
            }}>{option}</button
          >
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .combo {
    position: relative;
    flex: 1 1 auto;
    min-width: 0;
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

  .suggestions {
    position: absolute;
    top: 100%;
    left: 0;
    right: 0;
    z-index: 30;
    margin: 2px 0 0;
    padding: 4px 0;
    list-style: none;
    max-height: 240px;
    overflow: auto;
    background: #252526;
    border: 1px solid #454545;
    border-radius: 3px;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.45);
  }

  .suggestions button {
    display: block;
    width: 100%;
    padding: 5px 10px;
    border: none;
    border-radius: 0;
    background: transparent;
    color: #d4d4d4;
    text-align: left;
    font: inherit;
    font-size: 13px;
    font-weight: 400;
    cursor: pointer;
  }

  .suggestions button:hover,
  .suggestions button.active {
    background: #04395e;
    color: #ffffff;
  }
</style>
