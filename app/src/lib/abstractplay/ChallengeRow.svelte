<script lang="ts">
  import type { ApChallengeView } from '../bindings/ApChallengeView';
  import { abstractplay as ap } from './store.svelte';
  let {
    challenge: c,
    incoming = false,
    outgoing = false,
  }: { challenge: ApChallengeView; incoming?: boolean; outgoing?: boolean } = $props();
  const blocked = $derived(c.rated && c.variants.startsWith('Free'));
  const meta = $derived(
    [
      c.clock,
      c.variants,
      c.seating,
      c.rated ? 'Rated' : 'Unrated',
      c.hard ? 'Hard time' : '',
      c.noExplore ? 'No exploration' : '',
      c.teaching ? 'Teaching' : '',
      c.standing ? (c.duration ? `Open ×${c.duration}` : 'Open') : '',
    ]
      .filter(Boolean)
      .join(' · '),
  );
  const id = $derived(outgoing ? c.opponentId : c.challengerId);
  const name = $derived(outgoing ? c.opponent : c.challenger);
</script>

<li class:highlight={incoming}>
  <span class="row-text">
    <span class="row-line">
      {#if incoming}<span class="badge">Invitation</span>{/if}
      {#if outgoing}{c.standing ? 'Your open challenge' : 'Waiting for'}{/if}
      {#if id && name}<button class="link name player" onclick={() => ap.showProfile({ id, name })}>{name}</button
        >{:else if name}{name}{/if}
      {#if !incoming && !outgoing}<span class="vs">wants an opponent</span>{/if}
    </span>
    <span class="meta">{meta}</span>
    {#if c.notes}<span class="message">“{c.notes}”</span>{/if}
    {#if blocked}<span class="message">Free setup cannot be rated.</span>{/if}
  </span>
  {#if outgoing}
    <button class="subtle" disabled={ap.busy} onclick={() => ap.action('withdraw', c.id, c.standing)}>Cancel</button>
  {:else if ap.user}
    <button class="primary" disabled={ap.busy || blocked} onclick={() => ap.respond(c, true)}>Accept</button>
    {#if incoming}<button class="subtle" disabled={ap.busy} onclick={() => ap.respond(c, false)}>Decline</button>{/if}
  {/if}
</li>

<style>
  .message {
    font-size: 13px;
    overflow-wrap: anywhere;
  }
</style>
