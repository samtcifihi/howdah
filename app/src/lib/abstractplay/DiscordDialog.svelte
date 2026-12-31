<script lang="ts">
  // Abstract Play has no chat room of its own. This offers the Discord
  // link the site publishes, to open or to copy.
  import { api } from '../api';
  import { abstractplay } from './store.svelte';

  let { onClose }: { onClose: () => void } = $props();
  let copied = $state(false);
  let dialog: HTMLDialogElement;

  $effect(() => {
    dialog.showModal();
  });

  async function copy() {
    await api.copyText(abstractplay.discordUrl);
    copied = true;
  }

  function open() {
    void api.openUrl(abstractplay.discordUrl);
    dialog.close();
  }
</script>

<dialog bind:this={dialog} onclose={onClose} aria-labelledby="ap-discord-title">
  <h2 id="ap-discord-title">Abstract Play Discord</h2>
  <p>This link opens the Abstract Play Discord in your browser. It stays valid if the invitation changes.</p>
  <p class="url">{abstractplay.discordUrl}</p>
  <div class="buttons">
    <span class="spacer"></span>
    <button type="button" onclick={() => dialog.close()}>Cancel</button>
    <button type="button" onclick={copy}>{copied ? 'Copied' : 'Copy Link'}</button>
    <button class="primary" type="button" onclick={open}>Open Discord</button>
  </div>
</dialog>

<style>
  dialog {
    width: min(440px, 90vw);
  }
  h2 {
    margin: 0 0 10px;
    font-size: 16px;
  }
  p {
    margin: 0 0 10px;
  }
  .url {
    font-size: 13px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .buttons {
    display: flex;
    gap: 8px;
    align-items: center;
  }
</style>
