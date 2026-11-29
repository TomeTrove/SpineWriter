<script lang="ts">
  // A text field with suggestions from the subjects in settings.json. The list is drawn by the app, so it
  // matches the field's width and the app's colours. Typing any subject is still allowed.
  import { settings } from "../settings.svelte";

  let {
    value = $bindable(""),
    ariaLabel,
    taken = [],
    onCommit,
  }: { value: string; ariaLabel: string; taken?: string[]; onCommit: () => void } = $props();

  const listId = `subject-list-${Math.random().toString(36).slice(2)}`;
  let open = $state(false);
  let active = $state(-1);

  const suggestions = $derived.by(() => {
    const query = value.trim().toLowerCase();
    // Subjects the book already has in other rows are not offered again.
    const used = new Set(taken.map((t) => t.trim().toLowerCase()));
    return settings.current.subjects.filter(
      (s) => s.toLowerCase().includes(query) && s.toLowerCase() !== query && !used.has(s.toLowerCase()),
    ).sort((a, b) => a.localeCompare(b));
  });

  /** Scrolls the highlighted suggestion into view while the arrow keys move through the list. */
  function revealWhenActive(node: HTMLElement, isActive: boolean) {
    if (isActive) node.scrollIntoView({ block: "nearest" });
    return {
      update(nowActive: boolean) {
        if (nowActive) node.scrollIntoView({ block: "nearest" });
      },
    };
  }

  function pick(subject: string) {
    value = subject;
    open = false;
    active = -1;
    onCommit();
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
    onCommit();
  }
</script>

<div class="subject-field">
  <input
    type="text"
    role="combobox"
    aria-label={ariaLabel}
    aria-expanded={open && suggestions.length > 0}
    aria-autocomplete="list"
    aria-controls={listId}
    placeholder="Type or pick a subject"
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
      {#each suggestions as subject, i (subject)}
        <li role="option" aria-selected={i === active}>
          <button
            type="button"
            class:active={i === active}
            use:revealWhenActive={i === active}
            onmousedown={(e) => {
              e.preventDefault();
              pick(subject);
            }}>{subject}</button
          >
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .subject-field {
    position: relative;
    flex: 1;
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
