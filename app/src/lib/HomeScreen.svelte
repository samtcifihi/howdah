<script lang="ts">
  // The lobby window's Home panel: ways to start (new game, analysis
  // board, record, position editor, puzzles), what waits on the user, and
  // the open boards as cards.
  import type { Theme } from '@howdah/board/theme';
  import { logAudio } from '@howdah/board/audioLog';
  import { COUNTDOWN_NUMBERS, VOICEPACKS } from '@howdah/board/countdown';
  import { countdownClipUrl, renderCountdown } from '@howdah/board/countdownAudio';
  import { play, prepareClip, type SoundName } from '@howdah/board/sound';
  import { settings } from './settings.svelte';
  import Icon, { type IconName } from './Icon.svelte';
  import MiniBoard from '@howdah/board/board/MiniBoard.svelte';
  import type { EngineSpec } from './bindings/EngineSpec';
  import EngineStarter from './EngineStarter.svelte';
  import type { ListedWindow } from './lobbyWindows';
  import { update } from './update.svelte';

  interface Props {
    windows: ListedWindow[];
    theme: Theme;
    /** The boards docked as panels here (the others have windows). */
    docked: number[];
    /** Invitations to the user on arimaa.com, and their postal games
     * waiting on their move without a window. */
    invitations: number;
    postalTurns: number;
    onNewGame: () => void;
    onAnalysis: () => void;
    onRecord: () => void;
    onEditor: () => void;
    onPuzzles: () => void;
    onWindow: (w: ListedWindow) => void;
    onGameroom: () => void;
    engines: EngineSpec[];
    onEnginesChanged: () => void;
    onEngines: () => void;
  }
  let {
    windows,
    theme,
    docked,
    invitations,
    postalTurns,
    onNewGame,
    onAnalysis,
    onRecord,
    onEditor,
    onPuzzles,
    onWindow,
    onGameroom,
    engines,
    onEnginesChanged,
    onEngines,
  }: Props = $props();

  const soundTests: { name: SoundName; label: string }[] = [
    { name: 'gameStart', label: 'Game start' },
    { name: 'chat', label: 'Chatroom message' },
    { name: 'notification', label: 'Notification' },
    { name: 'yourTurn', label: 'Your turn' },
    { name: 'tick', label: 'Low-time tick' },
    { name: 'step', label: 'Board step' },
    { name: 'lastStep', label: 'Last step' },
    { name: 'win', label: 'Win' },
    { name: 'loss', label: 'Loss' },
  ];

  // Preview a word through the ordinary countdown audio path, even when
  // the countdown itself is disabled. Don't play older requests after a
  // newer click if their decoding finishes out of order.
  let countdownTestRequest = 0;
  async function testCountdown(voiceId: string, n: number) {
    const request = ++countdownTestRequest;
    const label = `#P${request} ${voiceId} ${n}`;
    logAudio(`countdown preview requested: ${label}`);
    const url = countdownClipUrl(voiceId, n);
    if (!url) {
      logAudio(`countdown preview discarded: ${label} (missing clip)`);
      return;
    }
    try {
      const buffer = await prepareClip(url, `countdown ${voiceId} ${n}`);
      if (!buffer || request !== countdownTestRequest) {
        logAudio(`countdown preview discarded: ${label} (${!buffer ? 'no decoded clip' : 'superseded'})`);
        return;
      }
      logAudio(`countdown preview ready: ${label}`);
      renderCountdown({ stop: true, startNow: n, upcoming: [] }, voiceId, settings.audioCountdownVolume);
    } catch (e) {
      logAudio(`countdown preview failed: ${label}: ${String(e)}`);
      console.warn('countdown test:', e);
    }
  }

  const actions = $derived<{ label: string; about: string; icon: IconName; run: () => void; primary?: boolean }[]>([
    {
      label: 'New game',
      about: 'Against an engine, a friend, or engines against each other',
      icon: 'plus',
      run: onNewGame,
      primary: true,
    },
    { label: 'Analysis board', about: 'An empty board with an engine analysing', icon: 'board', run: onAnalysis },
    { label: 'Open record', about: 'A game record from a file or pasted text', icon: 'record', run: onRecord },
    { label: 'Position editor', about: 'Set up a position to play or analyse from', icon: 'edit', run: onEditor },
    { label: 'Puzzles', about: "arimaa.com's puzzles, to solve", icon: 'bulb', run: onPuzzles },
  ]);
</script>

<div class="screen">
  <header><h1>Home</h1></header>

  {#if invitations > 0 || postalTurns > 0}
    <div class="attention" role="status">
      <Icon name="globe" />
      <span>
        {#if invitations > 0}{invitations === 1 ? 'An invitation' : `${invitations} invitations`} to a game{/if}
        {#if invitations > 0 && postalTurns > 0}, and{/if}
        {#if postalTurns > 0}{postalTurns === 1 ? 'a postal game' : `${postalTurns} postal games`} on your move{/if}
        on arimaa.com
      </span>
      <span class="spacer"></span>
      <button onclick={onGameroom}>Show</button>
    </div>
  {/if}

  {#if update.notice}
    <div class="attention" role="status">
      <Icon name="bulb" />
      <span>Howdah {update.notice.version} is available</span>
      <span class="spacer"></span>
      <button onclick={() => update.open()}>See the release</button>
      <button class="subtle" onclick={() => update.dismiss()}>Dismiss</button>
    </div>
  {/if}

  <EngineStarter {engines} onChanged={onEnginesChanged} {onEngines} />

  <section aria-labelledby="home-title">
    <h2 id="home-title">Play and analyse</h2>
    <div class="actions">
      {#each actions as a (a.label)}
        <button class="action" class:primary={a.primary} onclick={a.run} aria-label={a.label}>
          <span class="action-icon"><Icon name={a.icon} size={22} /></span>
          <span class="action-text">
            <span class="action-label">{a.label}</span>
            <span class="action-about">{a.about}</span>
          </span>
        </button>
      {/each}
    </div>
  </section>

  <section aria-labelledby="audio-testing-title">
    <h2 id="audio-testing-title">Audio testing</h2>
    <p class="audio-hint">Sound effects use the current Volume settings. All tests are local; no chat messages are sent.</p>
    <div class="sound-tests">
      {#each soundTests as test (test.name)}
        <button type="button" onclick={() => play(test.name)}>{test.label}</button>
      {/each}
    </div>
    <p class="audio-hint countdown-hint">
      Countdown previews use Audio Countdown Volume, even when Volume is muted or the countdown is disabled.
    </p>
    {#each VOICEPACKS as voice (voice.id)}
      <div class="voice-test">
        <h3>{voice.name}</h3>
        <div class="sound-tests">
          {#each COUNTDOWN_NUMBERS as n (n)}
            <button type="button" aria-label={`${voice.name}: ${n}`} onclick={() => testCountdown(voice.id, n)}>
              {n}
            </button>
          {/each}
        </div>
      </div>
    {/each}
  </section>

  <section aria-labelledby="windows-title">
    <h2 id="windows-title">Open boards</h2>
    {#if windows.length === 0}
      <p class="empty">No boards are open. Each game you start or open gets a board of its own, here or in a window.</p>
    {:else}
      <ul class="windows" aria-label="Boards">
        {#each windows as w (w.id)}
          <li>
            <button class="window" class:waiting={w.yourMove} onclick={() => onWindow(w)} aria-label="Show {w.title}">
              <span class="mini"><MiniBoard position={w.view.position} {theme} perspective="gold" /></span>
              <span class="about">
                <span class="title">{w.title}</span>
                {#if w.yourMove}<span><span class="badge">Your move</span></span>{/if}
                <span class="meta">{w.kind}{docked.includes(w.id) ? '' : ' · own window'}</span>
                {#if w.clocks}
                  <span class="meta clocks">
                    <span class="dot gold"></span>{w.clocks.gold ?? '–'}
                    <span class="dot silver"></span>{w.clocks.silver ?? '–'}
                  </span>
                {/if}
                {#if w.result}<span class="meta">{w.result}</span>{/if}
              </span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
</div>

<style>
  header {
    display: flex;
    align-items: center;
    margin-bottom: 14px;
    min-height: 30px;
  }
  h1 {
    margin: 0;
    font-size: 20px;
  }
  h2 {
    margin: 0 0 10px;
    font-size: 15px;
  }
  section + section {
    margin-top: 24px;
  }
  .attention {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    margin-bottom: 18px;
    border: 1px solid var(--accent);
    border-radius: 10px;
    background: var(--panel);
    font-size: 13px;
  }
  .actions {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 10px;
  }
  .action {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 14px;
    text-align: left;
    border-radius: 10px;
  }
  .action-icon {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 38px;
    height: 38px;
    flex: none;
    border-radius: 8px;
    background: var(--hover);
    color: var(--accent);
  }
  .action.primary .action-icon {
    background: rgba(255, 255, 255, 0.18);
    color: inherit;
  }
  .action-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .action-label {
    font-weight: 600;
    font-size: 14px;
  }
  .action-about {
    font-size: 12px;
    color: var(--muted);
  }
  .action.primary .action-about {
    color: inherit;
    opacity: 0.85;
  }
  .audio-hint {
    margin: 0 0 10px;
    color: var(--muted);
    font-size: 12px;
  }
  .sound-tests {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .countdown-hint {
    margin-top: 16px;
  }
  .voice-test + .voice-test {
    margin-top: 12px;
  }
  .voice-test h3 {
    margin: 0 0 6px;
    font-size: 13px;
  }
  .voice-test button {
    min-width: 34px;
  }
  .windows {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
    gap: 10px;
  }
  .window {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    padding: 8px;
    text-align: left;
    border-radius: 10px;
  }
  .window.waiting {
    border-color: var(--accent);
  }
  .mini {
    flex: none;
    width: 88px;
    height: 88px;
  }
  .about {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .title {
    font-weight: 600;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .clocks {
    display: flex;
    align-items: center;
    gap: 4px;
    font-variant-numeric: tabular-nums;
  }
  .clocks .dot.silver {
    margin-left: 8px;
  }
</style>
