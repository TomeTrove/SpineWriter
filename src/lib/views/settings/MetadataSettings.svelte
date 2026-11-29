<script lang="ts">
  import { settings } from "../../settings.svelte";
  import type { Settings } from "../../format/options.ts";
  import { DEFAULT_NEW_BOOK, DEFAULT_ROLES, DEFAULT_SUBJECT_SCHEMES, defaultSubjects } from "../../format/options.ts";
  import ComboInput from "../../metadata/ComboInput.svelte";

  // Each change goes through settings.update, which checks it and saves it shortly after. A row
  // whose value is left blank is dropped by that check, so blank values remove the row.
  function change(edit: (draft: Settings) => void): void {
    settings.update(edit);
  }

  function value(event: Event): string {
    return (event.currentTarget as HTMLInputElement).value;
  }

  /** A role code that no existing role uses. */
  function freshRoleCode(): string {
    const letters = "abcdefghijklmnopqrstuvwxyz";
    const used = settings.current.roles.map((r) => r.code);
    for (const a of letters) {
      for (const b of letters) {
        const code = `x${a}${b}`;
        if (!used.includes(code)) return code;
      }
    }
    return "xxx";
  }
</script>

<div class="metadata-settings">
  <header>
    <h2>Metadata</h2>
    <p class="hint">
      These choices are used in the Metadata tab. Changes are saved to settings.json as you make them. Open
      the file from the General page to back it up or share it.
    </p>
  </header>

  <section>
    <h3>New book</h3>
    <p class="hint">Filled in when you create a book.</p>
    <div class="row">
      <label class="field">
        <span>Language</span>
        <input
          type="text"
          placeholder="en"
          value={settings.current.newBook.language}
          onchange={(e) => {
            const v = value(e);
            change((d) => (d.newBook.language = v));
          }}
        />
      </label>
      <label class="field wide">
        <span>Rights</span>
        <input
          type="text"
          value={settings.current.newBook.rights}
          onchange={(e) => {
            const v = value(e);
            change((d) => (d.newBook.rights = v));
          }}
        />
      </label>
    </div>
    <div class="actions">
      <button type="button" onclick={() => change((d) => (d.newBook = { ...DEFAULT_NEW_BOOK }))}>Reset</button>
    </div>
  </section>

  <section>
    <h3>Contributor roles</h3>
    <p class="hint">
      The roles offered for people in the Metadata tab. A role is its MARC relator code (three lowercase
      letters, such as <code>edt</code> for editor) and a label. Authors are always offered.
    </p>
    {#each settings.current.roles as role, i (i)}
      <div class="row">
        <input
          type="text"
          class="code"
          maxlength="3"
          aria-label="Role code {i + 1}"
          value={role.code}
          disabled={role.code === "aut"}
          onchange={(e) => {
            const v = value(e).trim().toLowerCase();
            change((d) => (d.roles[i].code = v));
          }}
        />
        <input
          type="text"
          aria-label="Role label {i + 1}"
          value={role.label}
          onchange={(e) => {
            const v = value(e);
            change((d) => (d.roles[i].label = v));
          }}
        />
        <button
          type="button"
          aria-label="Remove role"
          disabled={role.code === "aut"}
          onclick={() => change((d) => d.roles.splice(i, 1))}>×</button
        >
      </div>
    {/each}
    <div class="actions">
      <button type="button" onclick={() => change((d) => d.roles.push({ code: freshRoleCode(), label: "New role" }))}>
        Add role
      </button>
      <button type="button" onclick={() => change((d) => (d.roles = DEFAULT_ROLES.map((r) => ({ ...r }))))}>
        Reset to built-in roles
      </button>
    </div>
  </section>

  <section>
    <h3>Subject schemes</h3>
    <p class="hint">
      The schemes offered for a subject, such as BISAC. A scheme can also be a web address.
    </p>
    {#each settings.current.subjectSchemes as scheme, i (i)}
      <div class="row">
        <input
          type="text"
          aria-label="Scheme {i + 1}"
          value={scheme}
          onchange={(e) => {
            const v = value(e);
            change((d) => (d.subjectSchemes[i] = v));
          }}
        />
        <button type="button" aria-label="Remove scheme" onclick={() => change((d) => d.subjectSchemes.splice(i, 1))}>×</button>
      </div>
    {/each}
    <div class="actions">
      <button type="button" onclick={() => change((d) => d.subjectSchemes.push("New scheme"))}>Add scheme</button>
      <button type="button" onclick={() => change((d) => (d.subjectSchemes = [...DEFAULT_SUBJECT_SCHEMES]))}>
        Reset to built-in list
      </button>
    </div>
  </section>

  <section>
    <h3>Subject suggestions</h3>
    <p class="hint">
      Suggested when you type a subject. A suggestion with a scheme also fills in the scheme and code. Any
      subject can still be typed.
    </p>
    {#each settings.current.subjects as subject, i (i)}
      <div class="row">
        <input
          type="text"
          aria-label="Suggestion {i + 1}"
          value={subject.label}
          onchange={(e) => {
            const v = value(e);
            change((d) => (d.subjects[i].label = v));
          }}
        />
        <ComboInput
          ariaLabel="Scheme for suggestion {i + 1}"
          placeholder="Scheme"
          options={settings.current.subjectSchemes}
          value={subject.authority ?? ""}
          onCommit={(v) =>
            change((d) => {
              if (v.trim()) d.subjects[i].authority = v.trim();
              else {
                delete d.subjects[i].authority;
                delete d.subjects[i].term;
              }
            })}
        />
        <input
          type="text"
          aria-label="Code for suggestion {i + 1}"
          placeholder="Code"
          value={subject.term ?? ""}
          disabled={!subject.authority}
          onchange={(e) => {
            const v = value(e);
            change((d) => (d.subjects[i].term = v));
          }}
        />
        <button type="button" aria-label="Remove suggestion" onclick={() => change((d) => d.subjects.splice(i, 1))}>×</button>
      </div>
    {/each}
    <div class="actions">
      <button type="button" onclick={() => change((d) => d.subjects.push({ label: "New subject" }))}>Add suggestion</button>
      <button type="button" onclick={() => change((d) => (d.subjects = defaultSubjects()))}>
        Reset to built-in list
      </button>
    </div>
  </section>
</div>

<style>
  .metadata-settings {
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

  .row {
    display: flex;
    gap: 6px;
    align-items: center;
    margin-bottom: 6px;
  }

  .row input {
    flex: 1;
    min-width: 0;
  }

  .row input.code {
    flex: 0 0 90px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    flex: 0 0 160px;
    font-size: 12px;
  }

  .field.wide {
    flex: 1;
  }

  input {
    font: inherit;
    color: #d4d4d4;
    background: #3c3c3c;
    border: 1px solid #3c3c3c;
    border-radius: 3px;
    padding: 6px 8px;
    box-sizing: border-box;
  }

  input:disabled {
    color: #6e6e6e;
  }

  input:focus {
    outline: 1px solid #007acc;
    border-color: #007acc;
  }

  .actions {
    display: flex;
    gap: 8px;
    margin-top: 8px;
  }

  code {
    font-size: 12px;
  }
</style>
