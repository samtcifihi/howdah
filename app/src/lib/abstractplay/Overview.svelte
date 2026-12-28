<script lang="ts">
  import Icon from '../Icon.svelte';
  import GameRow from './GameRow.svelte';
  import TableRow from './TableRow.svelte';
  import ChallengeRow from './ChallengeRow.svelte';
  import { abstractplay as ap, ratingLabel } from './store.svelte';

  const lobby = $derived(ap.lobby);
  const openCount = $derived(ap.openChallenges.length + ap.openTables.length);
  const table = $derived(ap.myTable && !ap.yours.games.some((g) => g.id === ap.myTable?.id) ? ap.myTable : null);
  const onlineShown = 24;
  const liveShown = 6;
  const liveCount = $derived(ap.liveGames.length + ap.liveTables.length);
</script>

<div class="columns">
  <div class="column">
    <section class="card" aria-labelledby="ap-mine-title">
      <div class="card-head">
        <h2 id="ap-mine-title">Your games</h2>
        <span class="spacer"></span>
        <button class="primary icon" onclick={() => ap.invite()} disabled={!ap.user || ap.busy}
          ><Icon name="plus" size={16} /> New game</button
        >
      </div>
      {#if !ap.user}<p class="empty">Log in to see your games and to start one.</p>
      {:else if !lobby}<p class="empty">…</p>
      {:else if !ap.yours.games.length && !ap.yours.challenges.length && !table}
        <p class="empty">No games in progress. Create a challenge or accept an open game below.</p>
      {:else}
        <ul class="list" aria-label="Your games and invitations">
          {#if table}<TableRow {table} />{/if}
          {#each ap.yours.games.filter((g) => g.live) as game (game.id)}<GameRow {game} mine />{/each}
          {#each ap.incoming as c (c.id)}<ChallengeRow challenge={c} incoming />{/each}
          {#each ap.yours.games.filter((g) => !g.live) as game (game.id)}<GameRow {game} mine />{/each}
          {#each ap.outgoing as c (c.id)}<ChallengeRow challenge={c} outgoing />{/each}
        </ul>
        {#if ap.yours.games.length}<p class="hint">
            Play sends your committed moves. Review opens a copy of the record.
          </p>{/if}
      {/if}
    </section>
    <section class="card" aria-labelledby="ap-open-title">
      <div class="card-head">
        <h2 id="ap-open-title">
          Open games {#if lobby}<span class="count">{openCount}</span>{/if}
        </h2>
      </div>
      {#if !lobby}<p class="empty">…</p>
      {:else if !openCount}<p class="empty">Nobody is waiting for an opponent.</p>
      {:else}
        <ul class="list scroll" aria-label="Open games">
          {#each ap.openTables as t (t.id)}<TableRow table={t} />{/each}
          {#each ap.openChallenges as challenge (challenge.id)}<ChallengeRow {challenge} />{/each}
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
        <button class="icon" onclick={() => (ap.discord = true)}><Icon name="chat" size={16} /> Chat room</button>
        <button class="icon" onclick={() => ap.show('players')}><Icon name="users" size={16} /> Players</button>
      </div>
      {#if !lobby}<p class="empty">…</p>
      {:else if !lobby.online.length}<p class="empty">No Arimaa players seen in the last ten minutes.</p>
      {:else}
        <ul class="chips" aria-label="Players online">
          {#each lobby.online.slice(0, onlineShown) as p (p.id)}
            {@const me = ap.isMe(p.id, p.name)}
            {@const invite = !!ap.user && !me}
            <li class="chip" class:me class:invite>
              <button onclick={() => ap.showProfile(p)} title="{p.name}'s page"
                >{p.name}{#if p.rating != null}<span class="rating">{ratingLabel(p.rating, p.rd)}</span>{/if}</button
              >
              {#if invite}<button
                  class="plus"
                  aria-label="Invite {p.name}"
                  title="Invite {p.name}"
                  disabled={ap.busy}
                  onclick={() => ap.invite(p)}><Icon name="plus" size={12} /></button
                >{/if}
            </li>
          {/each}
          {#if lobby.online.length > onlineShown}<li class="chip">
              <button onclick={() => ap.show('players')}>+{lobby.online.length - onlineShown}</button>
            </li>{/if}
        </ul>
      {/if}
      {#if lobby && !lobby.ratingsKnown}<p class="hint">Daily ratings unavailable. Players are listed by name.</p>{/if}
    </section>
    <section class="card" aria-labelledby="ap-live-title">
      <div class="card-head">
        <h2 id="ap-live-title">
          Live now {#if lobby}<span class="count">{liveCount}</span>{/if}
        </h2>
        <span class="spacer"></span>
        <button class="icon" onclick={() => ap.show('watch')}
          ><Icon name="eye" size={16} /> Live and postal games</button
        >
      </div>
      {#if !lobby}<p class="empty">…</p>
      {:else if !liveCount}<p class="empty">No live games are being played.</p>
      {:else}
        <ul class="list" aria-label="Live games">
          {#each ap.liveTables.slice(0, liveShown) as t (t.id)}<TableRow table={t} watchOnly />{/each}
          {#each ap.liveGames.slice(0, Math.max(0, liveShown - ap.liveTables.length)) as game (game.id)}<GameRow
              {game}
            />{/each}
        </ul>
        {#if liveCount > liveShown}<button class="subtle" onclick={() => ap.show('watch')}
            >All {liveCount} live games</button
          >{/if}
      {/if}
    </section>
    <section class="card" aria-labelledby="ap-recent-title">
      <div class="card-head">
        <h2 id="ap-recent-title">Recently finished</h2>
        <span class="spacer"></span>
        <button class="icon" onclick={() => ap.show('finished')}
          ><Icon name="record" size={16} /> More, and a player's games</button
        >
      </div>
      {#if !lobby}<p class="empty">…</p>
      {:else if !lobby.recent.length}<p class="empty">No finished Arimaa games in the last three weeks.</p>
      {:else}
        <ul class="list" aria-label="Recently finished games">
          {#each lobby.recent.slice(0, 5) as game (game.id)}<GameRow {game} />{/each}
        </ul>
      {/if}
    </section>
  </div>
</div>

<style>
  .columns {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 360px), 1fr));
    gap: 16px;
    align-items: start;
  }
  .column {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-width: 0;
  }
  .hint {
    margin-top: 8px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    list-style: none;
    padding: 0;
    margin: 0;
  }
  .chip {
    display: inline-flex;
    border: 1px solid color-mix(in srgb, var(--border), var(--text) 20%);
    border-radius: 12px;
    overflow: hidden;
  }
  .chip.me {
    border-style: dashed;
  }
  .chip.me button {
    font-weight: 600;
  }
  .chip.invite {
    border-color: var(--accent);
  }
  .chip button {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    background: none;
    border: 0;
    border-radius: 0;
    padding: 2px 8px;
    font-size: 12px;
  }
  .chip button.plus {
    padding: 2px 6px;
    border-left: 1px solid var(--accent);
    color: var(--accent);
  }
</style>
