<script lang="ts">
  import { dialogs } from "./dialogs.svelte";

  let input = $state("");
  let field: HTMLInputElement | undefined = $state();

  // Reset the text (or the choice) each time a new prompt opens.
  $effect(() => {
    const request = dialogs.request;
    if (request?.kind === "prompt" || request?.kind === "choose") {
      input = request.value;
      if (request.kind === "prompt") {
        queueMicrotask(() => {
          field?.focus();
          field?.select();
        });
      }
    }
  });

  function accept(): void {
    const request = dialogs.request;
    if (!request) return;
    dialogs.close(request.kind === "confirm" ? true : input);
  }

  function cancel(): void {
    const request = dialogs.request;
    if (!request) return;
    dialogs.close(request.kind === "confirm" ? false : null);
  }

  function onKey(event: KeyboardEvent): void {
    if (!dialogs.request) return;
    if (event.key === "Escape") {
      event.preventDefault();
      cancel();
    } else if (event.key === "Enter" && dialogs.request.kind === "confirm") {
      event.preventDefault();
      accept();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

{#if dialogs.request}
  {@const request = dialogs.request}
  <div class="scrim" role="presentation" onmousedown={cancel}>
    <div
      class="dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="dialog-title"
      tabindex="-1"
      onmousedown={(e) => e.stopPropagation()}
    >
      <h2 id="dialog-title">{request.title}</h2>
      <p class="message">{request.message}</p>

      {#if request.detail.length > 0}
        <ul class="detail">
          {#each request.detail as line, i (i)}
            <li>{line}</li>
          {/each}
        </ul>
      {/if}

      {#if request.kind === "prompt"}
        <form
          onsubmit={(e) => {
            e.preventDefault();
            accept();
          }}
        >
          <input bind:this={field} bind:value={input} aria-label={request.title} />
        </form>
      {:else if request.kind === "choose"}
        <select bind:value={input} aria-label={request.title}>
          {#each request.options as option (option.value)}
            <option value={option.value}>{option.label}</option>
          {/each}
        </select>
      {/if}

      <div class="buttons">
        <button type="button" onclick={cancel}>Cancel</button>
        <button type="button" class={request.danger ? "danger" : "primary"} onclick={accept}>{request.okLabel}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: flex;
    align-items: center;
    justify-content: center;
    background: rgba(0, 0, 0, 0.45);
  }

  .dialog {
    width: min(460px, calc(100vw - 32px));
    padding: 16px 18px;
    background: #252526;
    border: 1px solid #3c3c3c;
    border-radius: 6px;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.5);
    color: #d4d4d4;
    font-size: 13px;
  }

  h2 {
    margin: 0 0 8px;
    font-size: 15px;
    font-weight: 600;
  }

  p {
    margin: 0 0 10px;
    overflow-wrap: anywhere;
  }

  /* A script's message can have line breaks and be long: keep the breaks, and scroll rather than grow. */
  .message {
    max-height: 40vh;
    overflow: auto;
    white-space: pre-wrap;
  }

  .detail {
    margin: 0 0 12px;
    padding: 8px 10px 8px 26px;
    max-height: 180px;
    overflow: auto;
    background: #1e1e1e;
    border: 1px solid #3c3c3c;
    border-radius: 4px;
    font-family: Consolas, monospace;
    font-size: 12px;
  }

  form {
    margin: 0 0 12px;
  }

  input,
  select {
    width: 100%;
    box-sizing: border-box;
  }

  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .danger {
    background: #8c2f2f;
    border-color: #8c2f2f;
    color: #ffffff;
  }
</style>
