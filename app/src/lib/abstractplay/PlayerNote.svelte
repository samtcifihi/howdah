<script lang="ts">
  // A private note about one Abstract Play player. The same editor is used
  // on their page and, for each seat, under a board.
  import { api, errorMessage } from '../api';
  import { abstractplay } from './store.svelte';

  let { subjectId, name, heading = 'Player notes' }: { subjectId: string; name: string; heading?: string } = $props();

  let note = $state('');
  let noteLoaded = $state<string | null>(null);
  let noteError = $state<string | null>(null);
  let noteBusy = $state(false);
  const noteBytes = $derived(new TextEncoder().encode(note).length);
  const self = $derived(abstractplay.isMe(subjectId, name));

  $effect(() => {
    const subject = subjectId;
    const signedIn = abstractplay.user;
    note = '';
    noteLoaded = null;
    noteError = null;
    if (!subject || !signedIn || self) return;
    let gone = false;
    void api
      .abstractPlayPlayerNote(abstractplay, subject)
      .then((text) => {
        if (!gone) {
          note = text;
          noteLoaded = text;
        }
      })
      .catch((e) => {
        if (!gone) noteError = errorMessage(e);
      });
    return () => {
      gone = true;
    };
  });

  async function saveNote() {
    noteBusy = true;
    noteError = null;
    try {
      await api.abstractPlaySetPlayerNote(abstractplay, subjectId, note);
      noteLoaded = note;
    } catch (e) {
      noteError = errorMessage(e);
    } finally {
      noteBusy = false;
    }
  }
</script>

<h2>{heading}</h2>
{#if !abstractplay.user}
  <p class="empty">Log in to read or edit your private note.</p>
{:else if self}
  <p class="empty">Notes about yourself aren't kept.</p>
{:else}
  <textarea disabled={noteBusy || noteLoaded == null} bind:value={note} rows="4" aria-label="Private note about {name}"
  ></textarea>
  <p class="count" class:over={noteBytes > 2000}>{noteBytes}/2000 bytes</p>
  {#if noteError}<p class="error" role="alert">{noteError}</p>{/if}
  <button
    class="primary"
    onclick={saveNote}
    disabled={noteBusy || noteBytes > 2000 || noteLoaded == null || note === noteLoaded}
  >
    {noteBusy ? 'Saving…' : 'Save note'}
  </button>
  <p class="hint">Private to you. HTML isn't allowed. The limit is 2000 UTF-8 bytes, as on Abstract Play.</p>
{/if}

<style>
  h2 {
    margin: 0 0 8px;
    font-size: 15px;
  }
  textarea {
    box-sizing: border-box;
    width: 100%;
    resize: vertical;
  }
  .hint {
    margin: 8px 0 0;
  }
  .count {
    margin: 4px 0;
    font-size: 12px;
    color: var(--muted);
  }
  .count.over {
    color: var(--warn);
  }
</style>
