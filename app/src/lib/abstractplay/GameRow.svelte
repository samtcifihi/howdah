<script lang="ts">
  import type { ApGameView } from '../bindings/ApGameView';
  import type { ApFinishedView } from '../bindings/ApFinishedView';
  import Matchup from '../gameroom/Matchup.svelte';
  import { abstractplay as ap } from './store.svelte';

  let {
    game: g,
    mine = false,
    review = false,
  }: { game: ApGameView | ApFinishedView; mine?: boolean; review?: boolean } = $props();
  const turn = $derived(
    mine &&
      'goldToMove' in g &&
      g.goldToMove != null &&
      (g.goldToMove ? ap.isMe(g.goldId, g.gold) : ap.isMe(g.silverId, g.silver)),
  );
  const meta = $derived.by(() => {
    const moves = g.moves || 'result' in g ? `${g.moves} move${g.moves === 1 ? '' : 's'}` : '';
    if ('result' in g)
      return [
        g.result,
        g.live ? 'Live' : '',
        g.end !== g.result ? g.end : '',
        g.variants,
        moves,
        g.endedMs && Number.isFinite(new Date(g.endedMs).getTime())
          ? new Date(g.endedMs).toISOString().slice(0, 10)
          : '',
      ]
        .filter(Boolean)
        .join(' · ');
    const moving = g.goldToMove == null ? '' : g.goldToMove ? 'Gold to move' : 'Silver to move';
    return [
      g.live ? 'Live' : 'Correspondence',
      g.variants,
      turn ? '' : moving,
      moves,
      [g.goldClock, g.silverClock].filter(Boolean).join(' / '),
    ]
      .filter(Boolean)
      .join(' · ');
  });
</script>

<li class:highlight={turn} class:pick={!mine} class:split={!mine}>
  <span class="row-text">
    <span class="row-line">
      <Matchup
        gold={g.gold}
        silver={g.silver}
        goldId={g.goldId}
        silverId={g.silverId}
        goldRating={g.goldRating}
        silverRating={g.silverRating}
        onPlayer={(p) => ap.showProfile(p)}
      />
    </span>
    <span class="meta" title={meta}
      >{#if turn}<span class="badge">Your move</span>
      {/if}{meta}</span
    >
  </span>
  {#if 'result' in g}
    <button class="open" title="Open game {g.id}" disabled={ap.busy} onclick={() => ap.openGame(g.id, true)}
      >Open</button
    >
  {:else if mine}
    <button class:primary={turn} disabled={ap.busy} onclick={() => ap.playGame(g.id)}>Play</button>
  {:else}
    <button
      class="open"
      title="Follow game {g.id} as a spectator"
      disabled={ap.busy}
      onclick={() => ap.playGame(g.id, true)}>Watch</button
    >
    {#if review}
      <button class="subtle" title="Open a static record" disabled={ap.busy} onclick={() => ap.openGame(g.id, false)}
        >Review</button
      >
    {/if}
  {/if}
</li>

<style>
  .meta .badge {
    margin-right: 5px;
  }
  .meta {
    text-wrap: pretty;
  }
  .row-line {
    flex-wrap: wrap;
    row-gap: 2px;
  }
  .row-text .row-line :global(.name) {
    flex: 0 1 auto;
  }
</style>
