<script lang="ts">
  import { onDestroy } from "svelte";
  import {
    confirmation,
    settleConfirmation,
    cancelConfirmation,
  } from "./confirmation";
  import Icon from "./Icon.svelte";

  let modal: HTMLDialogElement;
  let cancelButton = $state<HTMLButtonElement>();
  let shownId = 0;

  $effect(() => {
    const request = $confirmation;
    if (request && modal && !modal.open) {
      shownId = request.id;
      modal.showModal();
      cancelButton?.focus();
    } else if (!request && modal?.open) {
      modal.close();
    }
  });

  function settle(accepted: boolean) {
    // Close synchronously to restore focus before the calling action can
    // remove its trigger or close an underlying editor.
    const id = shownId;
    modal?.close();
    settleConfirmation(id, accepted);
  }

  onDestroy(cancelConfirmation);
</script>

<dialog
  bind:this={modal}
  class="confirm-dialog"
  role="alertdialog"
  aria-labelledby="confirm-title"
  aria-describedby="confirm-description"
  oncancel={(e) => {
    e.preventDefault();
    settle(false);
  }}
  onclose={() => {
    if (!modal.open) settleConfirmation(shownId, false);
  }}
>
  {#if $confirmation}
    <div class="confirm-heading">
      <span class="confirm-symbol"><Icon name="warning" size={20} /></span>
      <h2 id="confirm-title">{$confirmation.title}</h2>
    </div>
    <p id="confirm-description">{$confirmation.message}</p>
    <div class="actions confirm-actions">
      <button
        bind:this={cancelButton}
        type="button"
        onclick={() => settle(false)}
      >
        {$confirmation.cancel}
      </button>
      <button type="button" class="danger-confirm" onclick={() => settle(true)}>
        {$confirmation.accept}
      </button>
    </div>
  {/if}
</dialog>
