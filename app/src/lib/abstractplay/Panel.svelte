<script lang="ts">
  // Players, Watch, Finished games, and one player's page. Each is a
  // panel under abstractplay.com, opened from the homepage.
  import Icon from '../Icon.svelte';
  import { api, errorMessage } from '../api';
  import type { ApFinishedView } from '../bindings/ApFinishedView';
  import { AP_PANELS, type ApTab, abstractplay, profileId } from './store.svelte';

  let { panel, onClose }: { panel: ApTab; onClose: () => void } = $props();

  const kind = $derived(profileId(panel) ? 'profile' : panel);
  const title = $derived(
    kind === 'profile'
      ? abstractplay.profileName(profileId(panel) ?? '')
      : (AP_PANELS.find((p) => p.id === panel)?.label ?? panel),
  );

  let query = $state('');
  let note = $state('');
  let noteLoaded = $state<string | null>(null);
  let noteError = $state<string | null>(null);
  let noteBusy = $state(false);
  const noteBytes = $derived(new TextEncoder().encode(note).length);

  const id = $derived(profileId(panel));
  $effect(() => {
    const subject = id;
    note = '';
    noteLoaded = null;
    noteError = null;
    if (!subject || !abstractplay.user) return;
    let gone = false;
    void api
      .abstractPlayPlayerNote(subject)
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

  const players = $derived.by(() => {
    const lobby = abstractplay.lobby;
    if (!lobby) return [];
    const byId = new Map<string, { id: string; name: string; country: string; rating: number | null }>();
    for (const p of [...lobby.online, ...lobby.suggestions]) byId.set(p.id, p);
    const q = query.trim().toLowerCase();
    return [...byId.values()]
      .filter((p) => !q || p.name.toLowerCase().includes(q))
      .sort(
        (a, b) =>
          (b.rating ?? -1) - (a.rating ?? -1) || a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }),
      );
  });

  const watchGames = $derived(abstractplay.lobby?.current ?? []);
  const finished = $derived.by(() => {
    const rows = abstractplay.lobby?.recent ?? [];
    const q = query.trim().toLowerCase();
    if (!q) return rows;
    return rows.filter((g) => g.gold.toLowerCase().includes(q) || g.silver.toLowerCase().includes(q));
  });

  const profileGames = $derived.by(() => {
    const name = id ? abstractplay.profileName(id) : '';
    const rows = abstractplay.lobby?.recent ?? [];
    return rows.filter((g) => g.gold === name || g.silver === name);
  });

  function finishedMeta(g: ApFinishedView): string {
    return [g.result, g.variants, g.moves ? `${g.moves} moves` : null].filter(Boolean).join(' · ');
  }

  async function saveNote() {
    if (!id) return;
    noteBusy = true;
    noteError = null;
    try {
      await api.abstractPlaySetPlayerNote(id, note);
      noteLoaded = note;
    } catch (e) {
      noteError = errorMessage(e);
    } finally {
      noteBusy = false;
    }
  }
</script>

<div class="screen">
  <header>
    <h1>{title}</h1>
    <span class="spacer"></span>
    <button onclick={onClose}>Close</button>
  </header>

  {#if kind === 'players'}
    <div class="toolbar">
      <input bind:value={query} placeholder="Filter players" aria-label="Filter players" />
    </div>
    {#if abstractplay.lobby && !abstractplay.lobby.ratingsKnown}
      <p class="hint">
        Sorted by name. Ratings aren't in Abstract Play's public lists, so this isn't the rating order yet.
      </p>
    {/if}
    {#if players.length === 0}
      <p class="empty">No players.</p>
    {:else}
      <ul class="list" aria-label="Players">
        {#each players as p (p.id)}
          <li>
            <button class="row" onclick={() => abstractplay.showProfile(p)}>
              <span class="name">{p.name}</span>
              {#if p.country}<span class="meta">{p.country}</span>{/if}
              {#if p.rating != null}<span class="rating">{p.rating}</span>{/if}
              <Icon name="user" size={16} />
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  {:else if kind === 'watch'}
    {#if !abstractplay.lobby}
      <p class="empty">…</p>
    {:else if watchGames.length === 0 && abstractplay.lobby.tables.length === 0}
      <p class="empty">No games in progress.</p>
    {:else}
      <ul class="list" aria-label="Games in progress">
        {#each abstractplay.lobby.tables as t (t.id)}
          <li>
            <span class="row-text">
              <span class="row-line"><span class="badge">Live</span> {t.players.join(' vs ') || 'Open table'}</span>
              <span class="meta">{[t.timeControl, t.status].filter(Boolean).join(' · ')}</span>
            </span>
          </li>
        {/each}
        {#each watchGames as g (g.id)}
          <li>
            <span class="row-text">
              <span class="row-line">
                {#if g.live}<span class="badge">Live</span>{/if}
                {g.gold} vs {g.silver}
              </span>
              <span class="meta">{g.variants}{g.moves ? ` · ${g.moves} moves` : ''}</span>
            </span>
            <button onclick={() => abstractplay.openGame(g.id, false)} disabled={abstractplay.busy}>
              {g.live ? 'Watch' : 'Review'}
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  {:else if kind === 'finished'}
    <div class="toolbar">
      <input bind:value={query} placeholder="Filter by player" aria-label="Filter finished games by player" />
    </div>
    {#if finished.length === 0}
      <p class="empty">No finished games{query.trim() ? ' match' : ''}.</p>
    {:else}
      <ul class="list" aria-label="Finished games">
        {#each finished as g (g.id)}
          <li>
            <span class="row-text">
              <span class="row-line">{g.gold} vs {g.silver}</span>
              <span class="meta">{finishedMeta(g)}</span>
            </span>
            <button onclick={() => abstractplay.openGame(g.id, true)} disabled={abstractplay.busy}>Open</button>
          </li>
        {/each}
      </ul>
    {/if}
    <p class="hint">
      The last three weeks, newest first, at most forty games. A player's full history isn't in this list.
    </p>
  {:else if id}
    {@const player = abstractplay.playerOf(id)}
    <section class="card">
      <h2>{abstractplay.profileName(id)}</h2>
      {#if player?.country}<p class="meta">{player.country}</p>{/if}
      {#if player?.rating != null}
        <p>Rating {player.rating}</p>
      {:else}
        <p class="hint">No default-variants Arimaa rating from the public lists.</p>
      {/if}
    </section>
    <section class="card">
      <h2>Recent games</h2>
      {#if profileGames.length === 0}
        <p class="empty">None in the recent list.</p>
      {:else}
        <ul class="list">
          {#each profileGames as g (g.id)}
            <li>
              <span class="row-text">
                <span class="row-line">{g.gold} vs {g.silver}</span>
                <span class="meta">{finishedMeta(g)}</span>
              </span>
              <button onclick={() => abstractplay.openGame(g.id, true)} disabled={abstractplay.busy}>Open</button>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
    <section class="card">
      <h2>Player notes</h2>
      {#if !abstractplay.user}
        <p class="empty">Log in to read or edit your private note.</p>
      {:else if abstractplay.user === abstractplay.profileName(id)}
        <p class="empty">Notes about yourself aren't kept.</p>
      {:else}
        <textarea bind:value={note} rows="5" aria-label="Private note about {abstractplay.profileName(id)}"></textarea>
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
    </section>
  {/if}
</div>

<style>
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 14px;
  }
  h1 {
    margin: 0;
    font-size: 20px;
  }
  h2 {
    margin: 0 0 8px;
    font-size: 15px;
  }
  .toolbar {
    margin-bottom: 10px;
  }
  .toolbar input {
    width: min(280px, 100%);
  }
  section.card {
    margin-bottom: 16px;
  }
  textarea {
    width: 100%;
    resize: vertical;
  }
  .count {
    margin: 4px 0;
    font-size: 12px;
    color: var(--muted);
  }
  .count.over {
    color: var(--warn);
  }
  button.row {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    text-align: left;
    background: none;
    border: 0;
    color: inherit;
    font: inherit;
    padding: 8px 10px;
    cursor: pointer;
  }
  button.row .name {
    font-weight: 600;
  }
  .rating {
    margin-left: auto;
    color: var(--muted);
  }
  .hint {
    margin-top: 8px;
  }
</style>
