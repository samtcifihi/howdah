<script lang="ts">
  import type { ApFinishedView } from '../bindings/ApFinishedView';
  import GameRow from './GameRow.svelte';
  import { abstractplay as ap } from './store.svelte';

  let { games, label }: { games: ApFinishedView[]; label: string } = $props();
  let shown = $state(25);
</script>

{#if games.length}
  <ul class="list scroll" aria-label={label}>
    {#each games.slice(0, shown) as game (game.id)}<GameRow {game} />{/each}
    {#if games.length > shown}<li class="more">
        <button class="subtle" onclick={() => (shown += 25)}>Older games</button>
      </li>{/if}
  </ul>
{:else if !ap.loadingArchive && !ap.archiveError}
  <p class="empty">No matching games.</p>
{/if}
{#if ap.loadingArchive}<p class="hint">Loading the Arimaa archive…</p>
{:else if ap.archiveError}
  <p class="hint">
    {ap.archive ? 'Showing the last loaded archive.' : 'Only recent games are available.'}
    {ap.archiveError}
    <button class="link" onclick={() => ap.loadArchive(true)}>Try again</button>
  </p>
{/if}

<style>
  .more {
    justify-content: center;
  }
  .hint {
    margin-top: 8px;
  }
</style>
