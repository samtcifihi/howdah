<script lang="ts">
  import { onMount } from 'svelte';
  import { abstractplay as ap, ratingLabel } from './store.svelte';
  import { seat, recordFor } from './history';
  import PlayerNote from './PlayerNote.svelte';
  import GameRow from './GameRow.svelte';
  import HistoryList from './HistoryList.svelte';
  let { id }: { id: string } = $props();
  const name = $derived(ap.profileName(id));
  const player = $derived(ap.playerOf(id));
  const online = $derived(ap.lobby?.online.some((p) => p.id === id));
  const lastSeen = $derived(
    player?.lastSeenMs && player.lastSeenMs > 0 && player.lastSeenMs <= 8640000000000000
      ? new Date(player.lastSeenMs).toISOString().slice(0, 10)
      : null,
  );
  const me = $derived(ap.isMe(id, name));
  const current = $derived(ap.current.filter((g) => seat(g, id, name)).sort((a, b) => Number(b.live) - Number(a.live)));
  const record = $derived(recordFor(ap.history, id, name));
  const asGold = $derived(record.filter((r) => seat(r.game, id, name) === 'gold').length);
  const results = ['Win', 'Loss', 'Draw'];
  let filter = $state('');
  let result = $state('');
  let variant = $state('');
  const variants = $derived([...new Set(record.map((r) => r.game.variants))].sort());
  const games = $derived(
    record
      .filter(
        (r) =>
          (!result || r.result === result) &&
          (!variant || r.game.variants === variant) &&
          r.opponent.toLowerCase().includes(filter.trim().toLowerCase()),
      )
      .map((r) => r.game),
  );
  onMount(() => {
    void ap.loadArchive();
  });
</script>

<div class="columns">
  <div class="column">
    <section class="card" aria-label="Player profile">
      <div class="card-head">
        <h2>{name}</h2>
        {#if me}<span class="tag">you</span>{/if}
        {#if online}<span class="tag">online</span>{/if}
        <span class="spacer"></span>
        {#if player && ap.user && !me}<button
            class="primary"
            disabled={ap.busy}
            onclick={() => player && ap.invite(player)}>Invite</button
          >{/if}
      </div>
      {#if player?.country || (!online && lastSeen)}
        <p class="country">
          {[player?.country, !online && lastSeen ? 'Last seen ' + lastSeen : ''].filter(Boolean).join(' · ')}
        </p>
      {/if}
      <div class="facts">
        <span
          ><strong
            >{ratingLabel(player?.rating, player?.rd) ||
              (ap.lobby ? (ap.lobby.ratingsKnown ? '500 (350)' : 'Unavailable') : '—')}</strong
          >Rating</span
        >
        {#each results as value (value)}
          <span
            ><strong>{record.filter((r) => r.result === value).length}</strong>{value === 'Loss'
              ? 'Losses'
              : value + 's'}</span
          >
        {/each}
      </div>
      <p class="hint">
        Default rating from daily statistics · {ap.archive ? 'Archived games' : 'Recent games only'}{#if record.length}
          · {asGold} as Gold · {record.length - asGold} as Silver{/if}
      </p>
    </section>
    {#if current.length}
      <section class="card" aria-label="In progress">
        <div class="card-head"><h2>In progress <span class="count">{current.length}</span></h2></div>
        <ul class="list scroll">
          {#each current as game (game.id)}<GameRow {game} />{/each}
        </ul>
      </section>
    {/if}
    {#if !me}<section class="card"><PlayerNote subjectId={id} {name} /></section>{/if}
  </div>
  <section class="card" aria-labelledby="ap-history">
    <div class="card-head"><h2 id="ap-history">Finished games <span class="count">{games.length}</span></h2></div>
    <div class="fields filters">
      <input bind:value={filter} placeholder="Opponent" aria-label="Opponent" autocomplete="off" />
      <select bind:value={result} aria-label="Result"
        ><option value="">All results</option>{#each results as r (r)}<option>{r}</option>{/each}</select
      >
      <select bind:value={variant} aria-label="Variant"
        ><option value="">All variants</option>{#each variants as v (v)}<option>{v}</option>{/each}</select
      >
    </div>
    <HistoryList {games} label="Finished games" />
  </section>
</div>

<style>
  .country {
    margin: 6px 0;
    font-size: 13px;
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 18px;
    margin: 14px 0;
  }
  .facts span {
    font-size: 12px;
    color: var(--muted);
  }
  .facts strong {
    display: block;
    font-size: 17px;
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }
  .filters {
    margin-bottom: 10px;
    flex-wrap: wrap;
  }
  .filters input {
    min-width: 7em;
  }
  select {
    max-width: 100%;
  }
</style>
