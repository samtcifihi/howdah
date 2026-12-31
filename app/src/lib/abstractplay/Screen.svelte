<script lang="ts">
  // The abstractplay.com homepage: login, then the lists. Panels opened
  // from it are `Panel`.
  import Icon from '../Icon.svelte';
  import LoginForm from './LoginForm.svelte';
  import Overview from './Overview.svelte';
  import { untrack, type Snippet } from 'svelte';
  let { title, onClose, children }: { title?: string; onClose?: () => void; children?: Snippet } = $props();
  import { abstractplay } from './store.svelte';

  $effect(() => {
    if (abstractplay.user !== undefined) return untrack(() => abstractplay.autoRefresh());
  });
</script>

<div class="screen">
  <header>
    <h1>abstractplay.com{title ? ` · ${title}` : ''}</h1>
    <span class:dev={abstractplay.dev} class="server"
      >{abstractplay.dev ? 'play.dev.abstractplay.com' : 'play.abstractplay.com'}</span
    >
    <span class="spacer"></span>
    {#if abstractplay.user}
      <span class="who">Logged in as <strong>{abstractplay.user}</strong></span>
      <button
        class="icon"
        onclick={() => abstractplay.refresh()}
        disabled={abstractplay.busy}
        title="Refresh the lists"
        aria-label="Refresh"><Icon name="refresh" size={16} /></button
      >
      {#if !onClose}<button class="subtle" onclick={() => abstractplay.logout()} disabled={abstractplay.busy}
          >Log out</button
        >{/if}
    {:else if abstractplay.user === null}
      <button
        class="icon"
        onclick={() => abstractplay.refresh()}
        disabled={abstractplay.busy}
        title="Refresh the lists"
        aria-label="Refresh"><Icon name="refresh" size={16} /></button
      >
    {/if}
    {#if onClose}<button onclick={onClose} title="Close this panel">Close</button>{/if}
  </header>

  {#if abstractplay.user === undefined}
    <p class="empty">…</p>
  {:else}
    {#if (abstractplay.user || onClose || !abstractplay.canRemember) && abstractplay.error && !abstractplay.newGame}
      <div class="banner" role="alert">
        <span>{abstractplay.error}</span>
        <span class="spacer"></span>
        <button class="subtle" onclick={() => (abstractplay.error = null)} aria-label="Dismiss">
          <Icon name="close" size={14} />
        </button>
      </div>
    {/if}
    {#if children}{@render children()}{:else}
      {#if abstractplay.user === null}
        {#if abstractplay.canRemember}<LoginForm />
        {:else}<p class="empty">Public browsing only. Use the desktop app to sign in to Abstract Play.</p>{/if}
      {/if}
      <Overview />
    {/if}
  {/if}
</div>

<style>
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-bottom: 14px;
    min-height: 30px;
  }
  .screen :global(.list .meta) {
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .screen :global(.card .hint),
  .screen :global(.list.found) {
    margin-top: 8px;
  }
  .screen :global(.card-head) {
    flex-wrap: wrap;
  }
  h1 {
    overflow-wrap: anywhere;
    margin: 0;
    font-size: 20px;
  }
  .server {
    font-size: 12px;
    color: var(--muted);
  }
  .dev {
    font-size: 12px;
    color: var(--warn);
    border: 1px solid var(--warn);
    border-radius: 8px;
    padding: 1px 6px;
  }
  .who {
    font-size: 13px;
    color: var(--muted);
  }
  .who strong {
    color: var(--text);
  }
  header button.icon {
    padding: 4px 6px;
  }
  .banner {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 10px;
    margin-bottom: 14px;
    border: 1px solid var(--warn);
    border-radius: 8px;
    color: var(--warn);
    font-size: 13px;
  }
</style>
