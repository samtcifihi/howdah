<script lang="ts">
  // The abstractplay.com homepage: login, then the lists. Panels opened
  // from it are `Panel`.
  import Icon from '../Icon.svelte';
  import LoginForm from './LoginForm.svelte';
  import Overview from './Overview.svelte';
  import { abstractplay } from './store.svelte';

  $effect(() => abstractplay.autoRefresh());
</script>

<div class="screen">
  <header>
    <h1>abstractplay.com</h1>
    {#if abstractplay.dev}<span class="dev">Dev server</span>{/if}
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
      <button class="subtle" onclick={() => abstractplay.logout()} disabled={abstractplay.busy}>Log out</button>
    {:else if abstractplay.user === null}
      <button
        class="icon"
        onclick={() => abstractplay.refresh()}
        disabled={abstractplay.busy}
        title="Refresh the lists"
        aria-label="Refresh"><Icon name="refresh" size={16} /></button
      >
    {/if}
  </header>

  {#if abstractplay.user === undefined}
    <p class="empty">…</p>
  {:else}
    {#if abstractplay.user && abstractplay.error && !abstractplay.newGame}
      <div class="banner" role="alert">
        <span>{abstractplay.error}</span>
        <span class="spacer"></span>
        <button class="subtle" onclick={() => (abstractplay.error = null)} aria-label="Dismiss">
          <Icon name="close" size={14} />
        </button>
      </div>
    {/if}
    {#if abstractplay.user === null}<LoginForm />{/if}
    <Overview />
  {/if}
</div>

<style>
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 14px;
    min-height: 30px;
  }
  h1 {
    margin: 0;
    font-size: 20px;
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
