<script lang="ts">
  // A new Abstract Play game: an arena table, or a correspondence
  // challenge. The choices follow the arimaa.com New game dialog.
  import { untrack } from 'svelte';
  import SidePicker from '../SidePicker.svelte';
  import type { Color } from '../bindings/Color';
  import { describeClock, parseClock } from './clock';
  import { abstractplay } from './store.svelte';

  let { onClose }: { onClose: () => void } = $props();

  const pref = (key: string, fallback: string) => {
    try {
      return localStorage.getItem(key) ?? fallback;
    } catch {
      return fallback;
    }
  };
  const save = (key: string, value: string) => {
    try {
      localStorage.setItem(key, value);
    } catch {
      /* not persisted */
    }
  };

  const PRESETS: { id: string; label: string; clock: string; words: string; arena: boolean }[] = [
    { id: 'bullet', label: '2+1 (Bullet)', clock: '', words: '2 minutes plus 1 second a move (live)', arena: true },
    { id: 'blitz', label: '5+3 (Blitz)', clock: '', words: '5 minutes plus 3 seconds a move (live)', arena: true },
    { id: 'rapid', label: '15+10 (Rapid)', clock: '', words: '15 minutes plus 10 seconds a move (live)', arena: true },
    { id: 'live', label: '45+15 (Live)', clock: '', words: '45 minutes plus 15 seconds a move (live)', arena: true },
    {
      id: 'fast',
      label: '1d/8/2d (Fast)',
      clock: '1d/8/2d',
      words: '1 day to start, 8 hours added a move, 2 days at most',
      arena: false,
    },
    {
      id: 'medium',
      label: '2d/1d/4d (Medium)',
      clock: '2d/1d/4d',
      words: '2 days to start, 1 day added a move, 4 days at most',
      arena: false,
    },
    {
      id: 'apat',
      label: '3d/1d12h/5d (APAT/APL)',
      clock: '3d/1d12h/5d',
      words: '3 days to start, 1 day 12 hours added a move, 5 days at most',
      arena: false,
    },
    {
      id: 'slow',
      label: '3d/2d/7d (Slow)',
      clock: '3d/2d/7d',
      words: '3 days to start, 2 days added a move, 7 days at most',
      arena: false,
    },
    { id: 'custom', label: 'Custom (Correspondence)', clock: '', words: '', arena: false },
  ];

  let preset = $state(untrack(() => pref('abstractplay.preset', 'apat')));
  let custom = $state(untrack(() => PRESETS.find((p) => p.id === preset)?.clock || pref('abstractplay.custom', '')));
  let seating = $state<Color | 'random'>(untrack(() => pref('abstractplay.seating', 'random') as Color | 'random'));
  let duration = $state('0');
  const invited = untrack(() => abstractplay.newGame?.opponent);
  let opponent = $state(invited?.name ?? '');
  let setup = $state(untrack(() => pref('abstractplay.setup', 'default')));
  let dicey = $state(untrack(() => pref('abstractplay.dicey', '') === '1'));
  let hard = $state(untrack(() => pref('abstractplay.hard', '1') !== '0'));
  let noExplore = $state(untrack(() => pref('abstractplay.noExplore', '') === '1'));
  let teaching = $state(untrack(() => pref('abstractplay.teaching', '') === '1'));
  let rated = $state(untrack(() => pref('abstractplay.rated', '1') !== '0'));
  let notes = $state('');

  const chosen = $derived(PRESETS.find((p) => p.id === preset) ?? PRESETS[6]);
  const arena = $derived(chosen.arena);
  const suggestions = $derived(
    abstractplay.directory.filter(
      (p) =>
        !abstractplay.isMe(p.id, p.name) && (p.recent || abstractplay.playedRecently.has(p.id) || invited?.id === p.id),
    ),
  );
  const matches = $derived(
    abstractplay.directory.filter((p) => p.name.toLowerCase() === opponent.trim().toLowerCase()),
  );
  const matched = $derived(invited?.name === opponent ? invited : matches.length === 1 ? matches[0] : null);
  const opponentProblem = $derived(
    !opponent.trim()
      ? null
      : !matched
        ? 'Pick a unique player from the list.'
        : abstractplay.isMe(matched.id, matched.name)
          ? 'Choose another player.'
          : null,
  );
  const noteUnits = $derived(notes.length);
  const notesTooLong = $derived(!arena && noteUnits > 128);
  const ratedLocked = $derived(setup === 'free' || teaching || arena);
  const freeOnArena = $derived(setup === 'free' && arena);

  const parsed = $derived(parseClock(custom));
  const clockError = $derived(freeOnArena || (!arena && typeof parsed === 'string'));
  const described = $derived(
    freeOnArena
      ? 'Free setup is correspondence only'
      : arena
        ? chosen.words
        : typeof parsed === 'string'
          ? parsed
          : describeClock(...parsed),
  );
  const open = $derived(!arena && !opponent.trim());

  let dialog: HTMLDialogElement;
  $effect(() => {
    dialog.showModal();
  });

  let savedCustom = untrack(() => pref('abstractplay.custom', ''));
  function pickPreset(id: string) {
    if (preset === 'custom') savedCustom = custom;
    if (id === 'custom' && savedCustom) custom = savedCustom;
    preset = id;
    const row = PRESETS.find((p) => p.id === id);
    if (row?.clock) custom = row.clock;
  }

  function editCustom(value: string) {
    custom = value;
    preset = 'custom';
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    abstractplay.error = null;
    if (abstractplay.busy || opponentProblem || clockError || notesTooLong) return;
    const times = open ? Number(duration) : 0;
    if (!Number.isInteger(times) || times < 0 || times > 4294967295) {
      abstractplay.error = 'Duration is how many times the challenge may be accepted, or 0 for unlimited.';
      return;
    }
    save('abstractplay.preset', preset);
    save('abstractplay.custom', preset === 'custom' ? custom : savedCustom);
    save('abstractplay.seating', seating);
    save('abstractplay.setup', setup);
    save('abstractplay.dicey', dicey ? '1' : '');
    save('abstractplay.hard', hard ? '1' : '0');
    save('abstractplay.noExplore', noExplore ? '1' : '');
    save('abstractplay.teaching', teaching ? '1' : '');
    save('abstractplay.rated', rated ? '1' : '0');
    const ok = await abstractplay.challenge({
      preset,
      custom,
      seating,
      duration: times,
      opponentId: matched?.id ?? null,
      setup,
      dicey,
      hard,
      noExplore,
      teaching,
      rated: rated && !ratedLocked,
      notes: arena ? '' : notes,
    });
    if (ok) onClose();
  }
</script>

<dialog bind:this={dialog} onclose={onClose} aria-labelledby="ap-new-title">
  <form onsubmit={submit}>
    <h2 id="ap-new-title">New abstractplay.com game</h2>
    <div class="grid">
      <label for="ap-opponent">Opponent</label>
      <div>
        <!-- svelte-ignore a11y_autofocus -->
        <input
          autofocus={!invited}
          id="ap-opponent"
          bind:value={opponent}
          list="ap-players"
          placeholder="Anyone"
          autocomplete="off"
        />
        <datalist id="ap-players">
          {#each suggestions as player (player.id)}<option value={player.name}></option>{/each}
        </datalist>
      </div>

      <span class="label" id="ap-side-label">You play</span>
      <div class="stack">
        {#if arena}<span class="hint">Abstract Play assigns colors.</span>{:else}<SidePicker
            bind:value={seating}
            name="ap-side"
            labelledby="ap-side-label"
          />{/if}
        {#if open}<label class="duration"
            >Duration
            <input
              type="text"
              inputmode="numeric"
              bind:value={duration}
              aria-label="How many times an open challenge may be accepted"
            />
          </label>{/if}
      </div>

      <label for="ap-preset">Time control</label>
      <div class="stack">
        <select id="ap-preset" value={preset} onchange={(e) => pickPreset(e.currentTarget.value)}>
          {#each PRESETS as row (row.id)}<option value={row.id}>{row.label}</option>{/each}
        </select>
        {#if !arena}
          <input
            aria-label="Correspondence clock, start/increment/max"
            value={custom}
            placeholder="start/increment/max"
            oninput={(e) => editCustom(e.currentTarget.value)}
          />
        {/if}
        <p class="hint" class:error={clockError}>{described}</p>
      </div>

      <span></span>
      <div class="checks">
        <label class="check"><input type="checkbox" bind:checked={hard} disabled={arena} /> Hard time</label>
        <label class="check"
          ><input type="checkbox" bind:checked={noExplore} disabled={arena} /> Disable exploration</label
        >
        <label class="check"><input type="checkbox" bind:checked={teaching} disabled={arena} /> Teaching mode</label>
        <label class="check">
          <input
            type="checkbox"
            checked={ratedLocked ? false : rated}
            disabled={ratedLocked}
            onchange={(e) => (rated = e.currentTarget.checked)}
          />
          Rated
        </label>
      </div>

      <span class="label" id="ap-setup-label">Setup</span>
      <div class="segmented" role="radiogroup" aria-labelledby="ap-setup-label">
        {#each [['default', 'Default'], ['eee', 'Endless Endgame'], ['free', 'Free']] as [id, label] (id)}
          <label class:on={setup === id}>
            <input type="radio" name="ap-setup" value={id} bind:group={setup} />
            {label}
          </label>
        {/each}
      </div>

      <span></span>
      <label class="check"><input type="checkbox" bind:checked={dicey} /> Dicey moves</label>

      <label for="ap-notes">Notes</label>
      <div class="stack">
        <textarea id="ap-notes" class:overflow={notesTooLong} bind:value={notes} rows="3"></textarea>
        <p class="count" class:over={noteUnits > 128}>{noteUnits}/128</p>
        {#if noteUnits > 128}<p class="over">Extra: {notes.slice(128)}</p>{/if}
      </div>
    </div>
    <p class="hint">
      {#if arena}
        Live games ignore notes, hard time, exploration and teaching, and are unrated.
        {#if matched}Only {matched.name} can join.{/if}
      {:else if opponent.trim()}
        Only {opponent.trim()} can accept.
      {:else}
        Anyone can accept. Duration 0 means there is no limit on how many times.
      {/if}
      {#if setup === 'free'}
        Free setup is unrated.{/if}
      {#if teaching && !arena}
        Teaching games are unrated.{/if}
    </p>
    {#if opponentProblem}<p class="error" role="alert">{opponentProblem}</p>{/if}
    {#if abstractplay.error}<p class="error" role="alert">{abstractplay.error}</p>{/if}
    <div class="buttons">
      <span class="spacer"></span>
      <button type="button" onclick={() => dialog.close()}>Cancel</button>
      <button
        class="primary"
        type="submit"
        disabled={abstractplay.busy || clockError || notesTooLong || opponentProblem != null}
      >
        {arena ? 'Open table' : opponent.trim() ? 'Send challenge' : 'Create challenge'}
      </button>
    </div>
  </form>
</dialog>

<style>
  dialog {
    width: min(520px, 92vw);
    max-width: calc(100vw - 64px);
  }
  h2 {
    margin: 0 0 14px;
    font-size: 16px;
  }
  .grid {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    font-size: 13px;
    gap: 10px 12px;
    align-items: start;
  }
  #ap-opponent {
    width: 100%;
    box-sizing: border-box;
  }
  .hint {
    margin: 4px 0;
    font-size: 12px;
    color: var(--muted);
  }
  .error {
    color: var(--warn);
  }
  .stack {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  .checks {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 14px;
  }
  .duration {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
  }
  .duration input {
    width: 4.5em;
  }
  textarea.overflow {
    border-color: var(--warn);
  }
  textarea {
    resize: vertical;
    min-height: 4.5em;
  }
  .count,
  .over {
    margin: 0;
    font-size: 12px;
  }
  .over {
    overflow-wrap: anywhere;
    color: var(--warn);
  }
  .segmented {
    display: inline-flex;
    border: 1px solid var(--border);
    border-radius: 6px;
    overflow: hidden;
    font-size: 13px;
    justify-self: start;
    width: fit-content;
  }
  .segmented label {
    padding: 4px 10px;
    cursor: pointer;
    position: relative;
  }
  .segmented label + label {
    border-left: 1px solid var(--border);
  }
  .segmented label:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .segmented label.on {
    background: var(--accent);
    color: var(--accent-text);
  }
  .segmented input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
  .spacer {
    flex: 1;
  }
  .buttons {
    display: flex;
    gap: 8px;
    margin-top: 12px;
  }
</style>
