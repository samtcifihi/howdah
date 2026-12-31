<script lang="ts">
  import type { ApTableView } from '../bindings/ApTableView';
  import { abstractplay as ap } from './store.svelte';
  let {
    table: t,
    watchOnly = false,
    review = false,
  }: { table: ApTableView; watchOnly?: boolean; review?: boolean } = $props();
  const mine = $derived(!watchOnly && ap.myTable?.id === t.id);
  const host = $derived(t.hostId === ap.userId);
  const invitation = $derived(!t.open && ap.userId != null && t.inviteId === ap.userId);
  const playing = $derived(t.status === 'playing');
  const free = $derived(t.variants.startsWith('Free'));
</script>

<li class:highlight={invitation && !mine}>
  <span class="row-text">
    <span class="row-line">
      <span class="badge">{invitation && !mine ? 'Invitation' : 'Live'}</span>
      {#each t.players as name, i (i)}
        {#if i}<span class="vs">vs</span>{/if}
        {@const id = t.seats[i]}
        {#if id && name !== '?'}<button class="link name player" onclick={() => ap.showProfile({ id, name })}
            >{name}</button
          >
        {:else}<span class="name">{name}</span>{/if}
      {:else}<span>Open table</span>{/each}
    </span>
    <span class="meta"
      >{[t.timeControl, t.variants, t.status === 'seated' ? (t.ready ? 'You are ready' : 'Both seated') : t.status]
        .filter(Boolean)
        .join(' · ')}</span
    >
  </span>
  {#if playing}
    <button disabled={ap.busy} onclick={() => ap.playGame(t.id, !mine)}>{mine ? 'Play' : 'Watch'}</button>
    {#if review}<button class="subtle" disabled={ap.busy} onclick={() => ap.openGame(t.id, false)}>Review</button>{/if}
  {:else if mine}
    {#if t.status === 'seated'}
      <button
        class:primary={!t.ready}
        disabled={ap.busy || t.ready == null || free}
        onclick={() => ap.action(t.ready ? 'unready' : 'ready', t.id)}>{t.ready ? 'Unready' : 'Ready'}</button
      >
    {/if}
    <button class="subtle" disabled={ap.busy} onclick={() => ap.action(host ? 'cancel' : 'leave', t.id)}
      >{host ? 'Cancel' : 'Leave'}</button
    >
  {:else if ap.user && (t.open || invitation) && !free && ['waiting', 'open'].includes(t.status)}
    <button class="primary" disabled={ap.busy || !!ap.myTable} onclick={() => ap.action('join', t.id)}>Join</button>
  {/if}
</li>
