<script lang="ts">
  import { onMount } from 'svelte';
  import type { ApPlayerView } from '../bindings/ApPlayerView';
  import { seat } from './history';
  import HistoryList from './HistoryList.svelte';
  import { abstractplay as ap } from './store.svelte';
  let query = $state('');
  let id = $state('');
  let picked = $state<ApPlayerView | null>(null);
  const q = $derived(query.trim().toLowerCase());
  const label = $derived(picked ? `Games of ${picked.name}` : q ? 'Matching games' : 'Recently finished');
  const matches = $derived(q ? ap.directory.filter((p) => p.name.toLowerCase().includes(q)) : []);
  const games = $derived(
    ap.history.filter((g) =>
      picked ? seat(g, picked.id, picked.name) : g.gold.toLowerCase().includes(q) || g.silver.toLowerCase().includes(q),
    ),
  );
  onMount(() => {
    void ap.loadArchive();
  });
  function search(e: SubmitEvent) {
    e.preventDefault();
    const exact = matches.filter((p) => p.name.toLowerCase() === q);
    picked = exact.length === 1 ? exact[0] : matches.length === 1 ? matches[0] : null;
  }
</script>

<div class="columns">
  <div class="column">
    <section class="card" aria-labelledby="ap-past">
      <div class="card-head"><h2 id="ap-past">A player's games</h2></div>
      <form class="fields" onsubmit={search}>
        <input
          bind:value={query}
          oninput={() => (picked = null)}
          aria-label="Filter finished games by player"
          placeholder="Part of a player’s name"
          autocomplete="off"
        />
        <button type="submit" disabled={!q}>Search</button>
      </form>
      {#if picked}
        <div class="picked">
          <strong>{picked.name}</strong><button class="link" onclick={() => picked && ap.showProfile(picked)}
            >Player page</button
          >
          <span class="spacer"></span><button
            class="link"
            onclick={() => {
              picked = null;
              query = '';
            }}>Clear</button
          >
        </div>
      {:else if q}
        <ul class="list scroll found" aria-label="Players found">
          {#each matches as p (p.id)}
            <li>
              <span class="row-text"><button class="link name" onclick={() => ap.showProfile(p)}>{p.name}</button></span
              ><button aria-label="Games of {p.name}" onclick={() => (picked = p)}>Games</button>
            </li>
          {:else}<li>No players match.</li>{/each}
        </ul>
      {/if}
    </section>
    <section class="card" aria-labelledby="ap-game-id">
      <div class="card-head"><h2 id="ap-game-id">Open a game by id</h2></div>
      <form
        class="fields"
        onsubmit={(e) => {
          e.preventDefault();
          if (id.trim()) void ap.openGame(id.trim(), true);
        }}
      >
        <input bind:value={id} placeholder="Finished game id" aria-label="Game id" autocomplete="off" />
        <button type="submit" disabled={ap.busy || !id.trim()}>Open</button>
      </form>
    </section>
  </div>
  <section class="card" aria-labelledby="ap-recent">
    <div class="card-head">
      <h2 id="ap-recent">{label} <span class="count">{games.length}</span></h2>
      <span class="spacer"></span><button
        class="subtle"
        disabled={ap.loadingArchive}
        onclick={() => ap.loadArchive(true)}>Reload archive</button
      >
    </div>
    {#key picked?.id ?? q}<HistoryList {games} {label} />{/key}
  </section>
</div>

<style>
  .found,
  .picked {
    margin-top: 10px;
  }
  .picked {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
  }
  .name {
    text-align: left;
  }
</style>
