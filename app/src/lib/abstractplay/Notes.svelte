<script lang="ts">
  // Notes for one Abstract Play game, under the board it belongs to.
  // The game note is private and tied to the game. Each seat has the
  // same player-note editor as that player's page.
  import { api, errorMessage } from '../api';
  import PlayerNote from './PlayerNote.svelte';
  import { abstractplay } from './store.svelte';

  let { gameId }: { gameId: string } = $props();

  let note = $state('');
  let loaded = $state<string | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let gold = $state('');
  let silver = $state('');
  let goldId = $state('');
  let silverId = $state('');
  const units = $derived(note.length);

  $effect(() => abstractplay.start());

  $effect(() => {
    const id = gameId;
    // Signing in is when the private note becomes available, so fetch again then.
    const who = abstractplay.user ?? '';
    note = '';
    loaded = null;
    error = null;
    gold = '';
    silver = '';
    goldId = '';
    silverId = '';
    let gone = false;
    void api
      .abstractPlayGameNotes(id)
      .then((notes) => {
        if (gone || (abstractplay.user ?? '') !== who) return;
        note = notes.note;
        loaded = notes.note;
        gold = notes.gold;
        silver = notes.silver;
        goldId = notes.goldId;
        silverId = notes.silverId;
      })
      .catch((e) => {
        if (!gone && (abstractplay.user ?? '') === who) error = errorMessage(e);
      });
    return () => {
      gone = true;
    };
  });

  async function save() {
    busy = true;
    error = null;
    try {
      await api.abstractPlaySetGameNote(gameId, note);
      loaded = note;
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<section class="notes" aria-label="Abstract Play notes">
  <div class="block">
    <h2>Game note</h2>
    {#if !abstractplay.user}
      <p class="empty">Log in to read or edit the note on this game.</p>
    {:else}
      <textarea bind:value={note} rows="3" aria-label="Private note on this game"></textarea>
      <p class="count" class:over={units > 250}>{units}/250</p>
      {#if error}<p class="error" role="alert">{error}</p>{/if}
      <button class="primary" onclick={save} disabled={busy || units > 250 || loaded == null || note === loaded}>
        {busy ? 'Saving…' : 'Save note'}
      </button>
      <p class="hint">
        Private to you, and tied to this game rather than to a move. It is lost when a finished game is first cleared
        from your list.
      </p>
    {/if}
  </div>
  {#if goldId}
    <div class="block">
      <PlayerNote subjectId={goldId} name={gold} heading="Note on {gold || 'Gold'}" />
    </div>
  {/if}
  {#if silverId}
    <div class="block">
      <PlayerNote subjectId={silverId} name={silver} heading="Note on {silver || 'Silver'}" />
    </div>
  {/if}
</section>

<style>
  .notes {
    display: flex;
    flex-direction: column;
    gap: 12px;
    margin-top: 8px;
  }
  .block {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  h2 {
    margin: 0;
    font-size: 14px;
  }
  textarea {
    width: 100%;
    resize: vertical;
    font: inherit;
  }
  .count {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  .count.over,
  .error {
    color: var(--warn);
  }
  .hint,
  .empty {
    margin: 0;
    color: var(--muted);
    font-size: 12px;
  }
  button {
    align-self: flex-start;
  }
</style>
