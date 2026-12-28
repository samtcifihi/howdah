<script lang="ts">
  import type { ApPlayerView } from '../bindings/ApPlayerView';
  import PlayerNote from './PlayerNote.svelte';
  import { abstractplay as ap, ratingLabel } from './store.svelte';
  let filter = $state('');
  let query = $state('');
  let search = $state<string | null>(null);
  let note = $state<ApPlayerView | null>(null);
  let dialog: HTMLDialogElement;
  const online = $derived(
    (ap.lobby?.online ?? []).filter((p) => p.name.toLowerCase().includes(filter.trim().toLowerCase())),
  );
  const found = $derived(
    search
      ? ap.directory
          .filter((p) => p.name.toLowerCase().includes(search!))
          .sort((a, b) => (b.rating ?? 0) - (a.rating ?? 0) || a.name.localeCompare(b.name))
      : [],
  );
  function find(e: SubmitEvent) {
    e.preventDefault();
    search = query.trim().toLowerCase();
    const exact = found.filter((p) => p.name.toLowerCase() === search);
    if (exact.length === 1) ap.showProfile(exact[0]);
  }
</script>

{#snippet row(p: ApPlayerView)}
  {@const me = ap.isMe(p.id, p.name)}
  <li>
    <span class="row-text">
      <span class="row-line">
        <button class="link name player" onclick={() => ap.showProfile(p)} title="{p.name}'s page">{p.name}</button>
        {#if p.rating != null}<span class="rating">{ratingLabel(p.rating, p.rd)}</span>{/if}
        {#if me}<span class="tag">you</span>{/if}
      </span>
      {#if p.country}<span class="meta">{p.country}</span>{/if}
    </span>
    {#if ap.user && !me}
      <button
        class="subtle"
        aria-label="Note on {p.name}"
        onclick={() => {
          note = p;
          dialog.showModal();
        }}>Note</button
      >
      <button disabled={ap.busy} aria-label="Invite {p.name}" onclick={() => ap.invite(p)}>Invite</button>
    {/if}
  </li>
{/snippet}

<div class="columns">
  <section class="card" aria-labelledby="ap-online">
    <div class="card-head">
      <h2 id="ap-online">Online <span class="count">{online.length}</span></h2>
      <span class="spacer"></span>
      <input bind:value={filter} placeholder="Filter by name" aria-label="Filter players" autocomplete="off" />
    </div>
    {#if !ap.lobby}<p class="empty">…</p>
    {:else if !online.length}<p class="empty">
        {filter.trim() ? 'No player matches.' : 'No Arimaa players seen in the last ten minutes.'}
      </p>
    {:else}<ul class="list scroll" aria-label="Players online">
        {#each online as p (p.id)}{@render row(p)}{/each}
      </ul>{/if}
    {#if ap.lobby && !ap.lobby.ratingsKnown}<p class="hint">
        Daily ratings unavailable. Players are listed by name.
      </p>{/if}
  </section>
  <section class="card" aria-labelledby="ap-find">
    <div class="card-head"><h2 id="ap-find">Find a player</h2></div>
    <form class="fields" onsubmit={find}>
      <input bind:value={query} aria-label="Find a player" placeholder="Part of a player’s name" autocomplete="off" />
      <button type="submit" disabled={!query.trim() || !ap.lobby}>Search</button>
    </form>
    {#if search}
      {#if !found.length}<p class="empty">No players match.</p>
      {:else}<ul class="list scroll found" aria-label="Players found">
          {#each found as p (p.id)}{@render row(p)}{/each}
        </ul>{/if}
    {/if}
    <p class="hint">Search includes offline players. An exact name opens their page.</p>
  </section>
</div>
<dialog bind:this={dialog} aria-label="Player note" onclose={() => (note = null)}>
  {#if note}<PlayerNote subjectId={note.id} name={note.name} heading="Note on {note.name}" />{/if}
  <button class="done" onclick={() => dialog.close()}>Close</button>
</dialog>

<style>
  .found,
  .hint {
    margin-top: 10px;
  }
  .card-head input {
    width: 14em;
    max-width: 100%;
  }
  dialog {
    width: min(440px, 90vw);
  }
  .done {
    display: block;
    margin: 12px 0 0 auto;
  }
</style>
