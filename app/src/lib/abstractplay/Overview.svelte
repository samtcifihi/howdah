<script lang="ts">
  // The abstractplay.com homepage: the user's games, open games, who's
  // online, live games and games that just finished. The rest of each
  // list is a panel (Players, Watch, Finished games).
  import Icon from '../Icon.svelte';
  import type { ApChallengeView } from '../bindings/ApChallengeView';
  import type { ApFinishedView } from '../bindings/ApFinishedView';
  import type { ApGameView } from '../bindings/ApGameView';
  import { abstractplay, ratingLabel } from './store.svelte';

  const LIVE_SHOWN = 6;
  const RECENT_SHOWN = 5;
  const ONLINE_SHOWN = 24;

  const lobby = $derived(abstractplay.lobby);
  const busy = $derived(abstractplay.busy);
  const signedIn = $derived(abstractplay.user != null);

  function meta(parts: (string | null | false | undefined)[]): string {
    return parts.filter((p): p is string => !!p).join(' · ');
  }

  function gameMeta(g: ApGameView): string {
    const turn = g.goldToMove == null ? null : g.goldToMove ? 'Gold to move' : 'Silver to move';
    const clocks = [g.goldClock, g.silverClock].filter(Boolean).join(' / ');
    return meta([g.live ? 'Live' : 'Correspondence', g.variants, turn, g.moves ? `${g.moves} moves` : null, clocks]);
  }

  function challengeMeta(c: ApChallengeView): string {
    return meta([
      c.clock,
      c.variants,
      c.seating,
      c.rated ? 'Rated' : 'Unrated',
      c.hard ? 'Hard time' : null,
      c.noExplore ? 'No exploration' : null,
      c.teaching ? 'Teaching' : null,
      c.standing ? (c.duration === 0 ? 'Open' : `Open ×${c.duration}`) : c.opponent ? `For ${c.opponent}` : 'Closed',
    ]);
  }

  function finishedMeta(g: ApFinishedView): string {
    return meta([
      g.result,
      g.variants,
      g.moves ? `${g.moves} moves` : null,
      g.end && g.end !== g.result ? g.end : null,
    ]);
  }

  function canAnswer(c: ApChallengeView): boolean {
    return signedIn && (c.standing || c.opponent?.toLowerCase() === abstractplay.user?.toLowerCase());
  }
</script>

{#snippet person(id: string, name: string, rating: string | null)}
  {#if id}
    <button class="link name" onclick={() => abstractplay.showProfile({ id, name })}>{name}</button>
  {:else}
    <span class="name">{name}</span>
  {/if}
  {#if rating}<span class="rating">{rating}</span>{/if}
{/snippet}

<div class="columns">
  <div class="column">
    <section class="card" aria-labelledby="ap-mine-title">
      <div class="card-head">
        <h2 id="ap-mine-title">Your games</h2>
        <span class="spacer"></span>
        <button class="primary icon" onclick={() => (abstractplay.newGame = true)} disabled={!signedIn || busy}>
          <Icon name="plus" size={16} /> New game
        </button>
      </div>
      {#if !signedIn}
        <p class="empty">Log in to see your games and to start one.</p>
      {:else if abstractplay.yours.games.length === 0 && abstractplay.yours.challenges.length === 0}
        <p class="empty">No games in progress. Create a challenge, or accept one of the open games below.</p>
      {:else}
        <ul class="list" aria-label="Your games">
          {#each abstractplay.yours.games as g (g.id)}
            {@const mine = g.gold.toLowerCase() === abstractplay.user?.toLowerCase() ? 'gold' : 'silver'}
            {@const turn = g.goldToMove != null && (g.goldToMove ? 'gold' : 'silver') === mine}
            <li class:highlight={turn}>
              <span class="row-text">
                <span class="row-line">
                  {#if turn}<span class="badge">Your move</span>{/if}
                  {@render person(g.goldId, g.gold, g.goldRating)}
                  <span class="vs">vs</span>
                  {@render person(g.silverId, g.silver, g.silverRating)}
                </span>
                <span class="meta">{gameMeta(g)}</span>
              </span>
              <button class="primary" onclick={() => abstractplay.playGame(g.id)} disabled={busy}>Play</button>
              <button class="subtle" onclick={() => abstractplay.openGame(g.id, false)} disabled={busy}>Review</button>
            </li>
          {/each}
          {#each abstractplay.yours.challenges as c (c.id)}
            <li>
              <span class="row-text">
                <span class="row-line">Your challenge{c.opponent ? ` for ${c.opponent}` : ', open'}</span>
                <span class="meta">{challengeMeta(c)}</span>
                {#if c.notes}<span class="note">“{c.notes}”</span>{/if}
              </span>
            </li>
          {/each}
        </ul>
      {/if}
      <p class="hint more">
        Play sits you at the game and sends the moves you commit. Review opens the record and sends nothing.
      </p>
    </section>

    <section class="card" aria-labelledby="ap-open-title">
      <div class="card-head">
        <h2 id="ap-open-title">
          Open games {#if lobby}<span class="count">{abstractplay.openChallenges.length + lobby.tables.length}</span
            >{/if}
        </h2>
      </div>
      {#if !lobby}
        <p class="empty">…</p>
      {:else if abstractplay.openChallenges.length === 0 && lobby.tables.length === 0}
        <p class="empty">No open games.</p>
      {:else}
        <ul class="list" aria-label="Open games">
          {#each lobby.tables as t (t.id)}
            <li>
              <span class="row-text">
                <span class="row-line"><span class="badge">Live</span> {t.players.join(' vs ') || 'Open table'}</span>
                <span class="meta">{meta([t.timeControl, t.status])}</span>
              </span>
            </li>
          {/each}
          {#each abstractplay.openChallenges as c (c.id)}
            <li>
              <span class="row-text">
                <span class="row-line">
                  {@render person(c.challengerId, c.challenger, null)}
                  {#if c.opponent}<span class="vs">for</span> {c.opponent}{/if}
                </span>
                <span class="meta">{challengeMeta(c)}</span>
                {#if c.notes}<span class="note">“{c.notes}”</span>{/if}
              </span>
              {#if canAnswer(c)}
                <button class="primary" disabled={busy} onclick={() => abstractplay.respond(c, true)}>Accept</button>
                {#if !c.standing}
                  <button class="subtle" disabled={busy} onclick={() => abstractplay.respond(c, false)}>Decline</button>
                {/if}
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  </div>

  <div class="column">
    <section class="card" aria-labelledby="ap-online-title">
      <div class="card-head">
        <h2 id="ap-online-title">
          Online {#if lobby}<span class="count">{lobby.online.length}</span>{/if}
        </h2>
        <span class="spacer"></span>
        <button class="icon" onclick={() => (abstractplay.discord = true)}
          ><Icon name="chat" size={16} /> Chat room</button
        >
        <button class="icon" onclick={() => abstractplay.show('players')}
          ><Icon name="users" size={16} /> Players</button
        >
      </div>
      {#if !lobby}
        <p class="empty">…</p>
      {:else if lobby.online.length === 0}
        <p class="empty">Nobody playing Arimaa has been seen in the last ten minutes.</p>
      {:else}
        <ul class="chips" aria-label="Online players">
          {#each lobby.online.slice(0, ONLINE_SHOWN) as p (p.id)}
            {@const label = ratingLabel(p.rating, p.rd)}
            <li>
              <button class="chip" onclick={() => abstractplay.showProfile(p)}
                >{p.name}{label ? ` ${label}` : ''}</button
              >
            </li>
          {/each}
          {#if lobby.online.length > ONLINE_SHOWN}
            <li>
              <button class="more-chip" onclick={() => abstractplay.show('players')}
                >+{lobby.online.length - ONLINE_SHOWN}</button
              >
            </li>
          {/if}
        </ul>
      {/if}
      {#if lobby && !lobby.ratingsKnown}
        <p class="hint more">
          Ratings from Abstract Play's daily statistics didn't load, so these names are sorted alphabetically.
        </p>
      {:else if lobby?.ratingsKnown}
        <p class="hint more">Sorted by the default-variants rating Abstract Play shows, from the daily statistics.</p>
      {/if}
    </section>

    <section class="card" aria-labelledby="ap-live-title">
      <div class="card-head">
        <h2 id="ap-live-title">
          Live now {#if lobby}<span class="count">{abstractplay.liveGames.length + lobby.tables.length}</span>{/if}
        </h2>
        <span class="spacer"></span>
        <button class="icon" onclick={() => abstractplay.show('watch')}
          ><Icon name="eye" size={16} /> Live and postal games</button
        >
      </div>
      {#if !lobby}
        <p class="empty">…</p>
      {:else if abstractplay.liveGames.length === 0 && lobby.tables.length === 0}
        <p class="empty">No live games.</p>
      {:else}
        <ul class="list" aria-label="Live games">
          {#each lobby.tables.slice(0, LIVE_SHOWN) as t (t.id)}
            <li>
              <span class="row-text">
                <span class="row-line">{t.players.join(' vs ') || 'Open table'}</span>
                <span class="meta">{meta([t.timeControl, t.status])}</span>
              </span>
            </li>
          {/each}
          {#each abstractplay.liveGames.slice(0, LIVE_SHOWN) as g (g.id)}
            <li>
              <span class="row-text">
                <span class="row-line">
                  {@render person(g.goldId, g.gold, g.goldRating)}
                  <span class="vs">vs</span>
                  {@render person(g.silverId, g.silver, g.silverRating)}
                </span>
                <span class="meta">{gameMeta(g)}</span>
              </span>
              <button onclick={() => abstractplay.openGame(g.id, false)} disabled={busy}>Watch</button>
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    <section class="card" aria-labelledby="ap-recent-title">
      <div class="card-head">
        <h2 id="ap-recent-title">Recently finished</h2>
        <span class="spacer"></span>
        <button class="icon" onclick={() => abstractplay.show('finished')}
          ><Icon name="record" size={16} /> More, and a player's games</button
        >
      </div>
      {#if !lobby}
        <p class="empty">…</p>
      {:else if lobby.recent.length === 0}
        <p class="empty">No finished Arimaa games in the last three weeks.</p>
      {:else}
        <ul class="list" aria-label="Recently finished games">
          {#each lobby.recent.slice(0, RECENT_SHOWN) as g (g.id)}
            <li>
              <span class="row-text">
                <span class="row-line">
                  {@render person(g.goldId, g.gold, g.goldRating)}
                  <span class="vs">vs</span>
                  {@render person(g.silverId, g.silver, g.silverRating)}
                </span>
                <span class="meta">{finishedMeta(g)}</span>
              </span>
              <button onclick={() => abstractplay.openGame(g.id, true)} disabled={busy}>Open</button>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  </div>
</div>

<style>
  .columns {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(360px, 1fr));
    gap: 16px;
    align-items: start;
  }
  .column {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-width: 0;
  }
  .more {
    margin-top: 8px;
  }
  .note {
    font-size: 13px;
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .vs {
    color: var(--muted);
  }
  .rating {
    color: var(--muted);
    font-size: 12px;
    margin-left: 4px;
  }
  .chips {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip,
  .more-chip {
    font-size: 13px;
    padding: 2px 8px;
    border-radius: 12px;
  }
  button.link {
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  button.link:hover {
    text-decoration: underline;
  }
</style>
