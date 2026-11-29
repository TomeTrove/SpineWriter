<script lang="ts">
  // One subject: its heading, and the scheme and code it comes from (EPUB 3 §5.5.3.2.5). The
  // heading has suggestions from settings.json, and picking one fills all three fields. The list
  // is drawn by the app, so it matches the field's width and the app's colours. Typing any
  // subject, scheme or code is still allowed.
  import { settings } from "../settings.svelte";
  import type { Subject } from "../api";
  import ComboInput from "./ComboInput.svelte";

  let {
    subject = $bindable(),
    ariaLabel,
    taken = [],
    onCommit,
  }: { subject: Subject; ariaLabel: string; taken?: Subject[]; onCommit: () => void } = $props();

  const uid = Math.random().toString(36).slice(2);
  const listId = `subject-list-${uid}`;
  let open = $state(false);
  let active = $state(-1);

  /** Identity of a subject for matching: heading (case ignored), scheme and code. */
  function keyOf(s: Subject): string {
    return JSON.stringify([s.label.trim().toLowerCase(), (s.authority ?? "").trim(), (s.term ?? "").trim()]);
  }

  const suggestions = $derived.by(() => {
    const query = subject.label.trim().toLowerCase();
    // Subjects the book already has in other rows are not offered again.
    const used = new Set(taken.map(keyOf));
    const here = keyOf(subject);
    return settings.current.subjects
      .map((s) => ({ label: s.label, authority: s.authority ?? "", term: s.term ?? "" }))
      .filter((s) => {
        const label = s.label.toLowerCase();
        if (!label.includes(query) || label === query && keyOf(s) === here) return false;
        return !used.has(keyOf(s));
      })
      .sort((a, b) => a.label.localeCompare(b.label));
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

  function pick(s: Subject) {
    subject.label = s.label;
    subject.authority = s.authority;
    subject.term = s.term;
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

  /** A scheme is needed for a code: clearing the scheme clears the code too. */
  function onScheme(value: string) {
    subject.authority = value.trim();
    if (!subject.authority) subject.term = "";
    onCommit();
  }
</script>

<div class="subject-line">
  <div class="subject-field">
    <input
      type="text"
      role="combobox"
      aria-label={ariaLabel}
      aria-expanded={open && suggestions.length > 0}
      aria-autocomplete="list"
      aria-controls={listId}
      placeholder="Type or pick a subject"
      bind:value={subject.label}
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
        {#each suggestions as s, i (`${s.label}|${s.authority}|${s.term}`)}
          <li role="option" aria-selected={i === active}>
            <button
              type="button"
              class:active={i === active}
              use:revealWhenActive={i === active}
              onmousedown={(e) => {
                e.preventDefault();
                pick(s);
              }}
            >
              {s.label}
              {#if s.authority}<span class="scheme-note">{s.authority}{s.term ? ` ${s.term}` : ""}</span>{/if}
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>

  <ComboInput
    width="130px"
    ariaLabel="Scheme for {ariaLabel}"
    placeholder="Scheme"
    options={settings.current.subjectSchemes}
    bind:value={subject.authority}
    onCommit={onScheme}
  />

  <input
    class="code"
    type="text"
    aria-label="Code for {ariaLabel}"
    placeholder="Code"
    title={subject.authority ? "" : "Set a scheme first"}
    bind:value={subject.term}
    disabled={!subject.authority}
    onchange={onCommit}
  />
</div>

<style>
  .subject-line {
    display: flex;
    gap: 6px;
    flex: 1;
    min-width: 0;
  }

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

  input:disabled {
    color: #6e6e6e;
  }

  .code {
    width: 110px;
    flex-shrink: 0;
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
    display: flex;
    justify-content: space-between;
    gap: 10px;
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

  .scheme-note {
    color: #9d9d9d;
    font-size: 12px;
    white-space: nowrap;
  }

  .suggestions button:hover,
  .suggestions button.active {
    background: #04395e;
    color: #ffffff;
  }
</style>
