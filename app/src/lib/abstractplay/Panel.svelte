<script lang="ts">
  import Screen from './Screen.svelte';
  import PlayersTab from './PlayersTab.svelte';
  import WatchTab from './WatchTab.svelte';
  import FinishedTab from './FinishedTab.svelte';
  import PlayerTab from './PlayerTab.svelte';
  import { AP_PANELS, type ApTab, abstractplay, profileId } from './store.svelte';

  let { panel, onClose }: { panel: ApTab; onClose: () => void } = $props();
  const id = $derived(profileId(panel));
  const title = $derived(id ? abstractplay.profileName(id) : AP_PANELS.find((p) => p.id === panel)?.label);
</script>

<Screen {title} {onClose}>
  <div class="ap-panel">
    {#if id}<PlayerTab {id} />
    {:else if panel === 'players'}<PlayersTab />
    {:else if panel === 'watch'}<WatchTab />
    {:else}<FinishedTab />{/if}
  </div>
</Screen>

<style>
  .ap-panel :global(.columns) {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(360px, 100%), 1fr));
    gap: 16px;
    align-items: start;
  }
  .ap-panel :global(.column) {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-width: 0;
  }
</style>
