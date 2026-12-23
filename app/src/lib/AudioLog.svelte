<script lang="ts">
  import { onMount } from 'svelte';
  import { audioLogText, clearAudioLog, subscribeAudioLog } from '@howdah/board/audioLog';

  let log = $state(audioLogText());
  let field: HTMLTextAreaElement;
  onMount(() => {
    log = audioLogText();
    return subscribeAudioLog(() => (log = audioLogText()));
  });

  function selectAll() {
    field.focus();
    field.select();
  }
</script>

<div class="screen">
  <header>
    <h1>Audio log</h1>
    <button type="button" onclick={selectAll} disabled={!log}>Select all</button>
    <button type="button" onclick={clearAudioLog} disabled={!log}>Clear log</button>
  </header>
  <p class="hint">
    Recent audio diagnostics (up to 6,000 lines). Click the log and use Ctrl+A, then Ctrl+C to copy it.
    Entries identify the lobby or board that logged them. Scheduling a sound does not guarantee that it was audible.
  </p>
  <textarea
    bind:this={field}
    value={log}
    readonly
    wrap="off"
    spellcheck={false}
    aria-label="Audio diagnostic log"
    placeholder="No audio events recorded yet. Try the Home sound-test buttons."
  ></textarea>
</div>

<style>
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 10px;
  }
  h1 {
    flex: 1;
    margin: 0;
    font-size: 20px;
  }
  textarea {
    box-sizing: border-box;
    display: block;
    width: 100%;
    height: 65vh;
    min-height: 240px;
    margin-top: 10px;
    padding: 10px;
    resize: vertical;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--panel);
    color: var(--text);
    font-family: monospace;
    font-size: 12px;
    line-height: 1.5;
    user-select: text;
    white-space: pre;
  }
</style>
