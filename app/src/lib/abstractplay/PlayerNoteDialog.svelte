<script lang="ts">
  // A player's private note, opened from their name on an Abstract Play board.
  import { api, errorMessage } from '../api';
  import type { Color } from '../bindings/Color';
  import PlayerNote from './PlayerNote.svelte';
  import { abstractplay } from './store.svelte';

  let { gameId, side, name, onClose }: { gameId: string; side: Color; name: string; onClose: () => void } = $props();

  let dialog: HTMLDialogElement;
  let subjectId = $state('');
  let subjectName = $state('');
  let error = $state<string | null>(null);

  $effect(() => abstractplay.start());

  $effect(() => {
    dialog.showModal();
  });

  $effect(() => {
    const id = gameId;
    const who = abstractplay.user ?? '';
    subjectId = '';
    error = null;
    if (!who) {
      error = 'Log in to read or edit your private note.';
      return;
    }
    let gone = false;
    void api
      .abstractPlayGameNotes(abstractplay, id)
      .then((notes) => {
        if (gone) return;
        subjectId = side === 'gold' ? notes.goldId : notes.silverId;
        subjectName = (side === 'gold' ? notes.gold : notes.silver) || name;
        if (!subjectId) error = 'Abstract Play did not say who that player is.';
      })
      .catch((e) => {
        if (!gone && (abstractplay.user ?? '') === who) error = errorMessage(e);
      });
    return () => {
      gone = true;
    };
  });
</script>

<dialog bind:this={dialog} onclose={onClose} aria-label="Note on {subjectName || name}">
  {#if error && !subjectId}
    <h2>Player note</h2>
    <p class="error" role="alert">{error}</p>
    <div class="buttons">
      <span class="spacer"></span>
      <button type="button" onclick={() => dialog.close()}>Close</button>
    </div>
  {:else if subjectId}
    <PlayerNote {subjectId} name={subjectName} heading="Note on {subjectName || name}" />
    <div class="buttons">
      <span class="spacer"></span>
      <button type="button" onclick={() => dialog.close()}>Close</button>
    </div>
  {:else}
    <h2>Player note</h2>
    <p>Loading…</p>
  {/if}
</dialog>

<style>
  dialog {
    width: min(440px, 90vw);
  }
  h2 {
    margin: 0 0 10px;
    font-size: 16px;
  }
  p {
    margin: 0 0 10px;
  }
  .error {
    color: var(--warn);
  }
  .buttons {
    display: flex;
    gap: 8px;
    align-items: center;
    margin-top: 12px;
  }
</style>
