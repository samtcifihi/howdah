<script lang="ts">
  import GameRow from './GameRow.svelte';
  import TableRow from './TableRow.svelte';
  import { abstractplay as ap } from './store.svelte';

  let query = $state('');
  const q = $derived(query.trim().toLowerCase());
  const matches = (names: string[]) => !q || names.some((name) => name.toLowerCase().includes(q));
  const rows = $derived(ap.current.filter((g) => matches([g.gold, g.silver])));
  const tables = $derived(ap.liveTables.filter((t) => matches(t.players)));
</script>

<div class="fields filter">
  <input bind:value={query} placeholder="Filter by player" aria-label="Filter games by player" autocomplete="off" />
</div>
<div class="columns">
  {#each [true, false] as live (live)}
    {@const label = live ? 'Live games' : 'Correspondence games'}
    {@const games = rows.filter((g) => g.live === live)}
    {@const count = games.length + (live ? tables.length : 0)}
    <section class="card" aria-label={label}>
      <div class="card-head"><h2>{label} <span class="count">{count}</span></h2></div>
      {#if !ap.lobby}<p class="empty">…</p>
      {:else if count === 0}<p class="empty">{q ? 'No matching games.' : 'No games in progress.'}</p>
      {:else}
        <ul class="list scroll" aria-label={label}>
          {#if live}{#each tables as table (table.id)}<TableRow {table} watchOnly review />{/each}{/if}
          {#each games as game (game.id)}<GameRow {game} review />{/each}
        </ul>
      {/if}
    </section>
  {/each}
</div>

<style>
  .filter {
    margin-bottom: 12px;
    max-width: 360px;
  }
</style>
