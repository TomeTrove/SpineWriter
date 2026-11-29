<script lang="ts">
  import { notify, type Toast } from "./notify.svelte";

  const icons: Record<Toast["kind"], string> = {
    info: "i",
    success: "✓",
    warning: "!",
    error: "×",
  };
</script>

<!-- Non-blocking messages in the corner. Errors are announced assertively; the rest politely. -->
<div class="toasts" aria-live="polite">
  {#each notify.toasts as toast (toast.id)}
    <div class="toast {toast.kind}" role={toast.kind === "error" ? "alert" : "status"}>
      <span class="icon" aria-hidden="true">{icons[toast.kind]}</span>
      <div class="body">
        <p>{toast.message}</p>
        {#if toast.progress !== null}
          <div class="bar" aria-hidden="true"><div style="width: {Math.round(toast.progress * 100)}%"></div></div>
        {/if}
        {#if toast.actions.length > 0}
          <div class="actions">
            {#each toast.actions as action (action.label)}
              <button type="button" onclick={() => action.run()}>{action.label}</button>
            {/each}
          </div>
        {/if}
      </div>
      <button type="button" class="close" onclick={() => notify.dismiss(toast.id)} aria-label="Dismiss">×</button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    right: 14px;
    bottom: 14px;
    z-index: 50;
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: min(360px, calc(100vw - 28px));
    pointer-events: none;
  }

  .toast {
    pointer-events: auto;
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 10px 10px 12px;
    background: #252526;
    border: 1px solid #3c3c3c;
    border-left: 4px solid #6e6e6e;
    border-radius: 6px;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.45);
    color: #d4d4d4;
    font-size: 13px;
  }

  .toast.info {
    border-left-color: #007acc;
  }

  .toast.success {
    border-left-color: #4ec9b0;
  }

  .toast.warning {
    border-left-color: #cca700;
  }

  .toast.error {
    border-left-color: #f48771;
    color: #f4b6aa;
  }

  .icon {
    flex-shrink: 0;
    width: 18px;
    height: 18px;
    line-height: 18px;
    text-align: center;
    border-radius: 9px;
    font-weight: 700;
    font-size: 12px;
    background: #3c3c3c;
  }

  .body {
    flex: 1;
    min-width: 0;
  }

  p {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .bar {
    margin-top: 8px;
    height: 4px;
    background: #3c3c3c;
    border-radius: 2px;
    overflow: hidden;
  }

  .bar div {
    height: 100%;
    background: #007acc;
    transition: width 0.2s;
  }

  .actions {
    display: flex;
    gap: 6px;
    margin-top: 8px;
  }

  .actions button,
  .close {
    padding: 2px 8px;
    font-size: 12px;
  }

  .close {
    border: none;
    background: transparent;
    color: #9d9d9d;
    padding: 0 4px;
    font-size: 16px;
    line-height: 1;
  }
</style>
