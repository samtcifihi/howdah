// The speaker for this window. "Your turn." and "Game started." are claimed
// here and given up if another window's claim wins, or if a countdown word
// starts during "Your turn.". An invitation and a chat message queue, pause
// while a countdown is underway or another line is speaking, and resume
// from where they stopped, more than once if they have to.
import {
  findEventVoice,
  winningInterrupt,
  type DeferLine,
  type InterruptClaim,
  type InterruptLine,
} from '@howdah/board/eventVoice';
import { pauseEventLine, playEventLine, setEventVoiceVolume, stopEventLine } from '@howdah/board/eventVoiceAudio';
import { publishVoice, subscribeVoiceBus, voiceSnapshots, voiceWindowId } from './eventVoiceBus';
import { settings } from './settings.svelte';

interface Queued {
  line: DeferLine;
  offsetMs: number;
  /** The voice it started in, so a change of voicepack doesn't splice it. */
  voiceId: string | null;
}

let clips = false;
let periodAt: number | null = null;
let ourInterrupt: InterruptLine | null = null;
let ourAt = 0;
let ourTie = 0;
let tieSeq = 0;
let playingInterrupt = false;
let playingDefer = false;
let generation = 0;
let current: Queued | null = null;
const queue: Queued[] = [];
let periodTimer: ReturnType<typeof setTimeout> | undefined;
let heartbeat: ReturnType<typeof setInterval> | undefined;
let listening = false;
let depth = 0;
let pending = false;

function enabled(line: InterruptLine | DeferLine): boolean {
  if (line === 'your-turn') return settings.eventYourTurn;
  if (line === 'game-started') return settings.eventGameStarted;
  if (line === 'invited-to-a-game') return settings.eventInvited;
  return settings.eventChat;
}

function claims(): InterruptClaim[] {
  const out: InterruptClaim[] = [];
  for (const s of voiceSnapshots()) {
    if (!s.interrupt) continue;
    out.push({
      line: s.interrupt,
      at: s.id === voiceWindowId() ? ourAt : s.at,
      tie: s.id === voiceWindowId() ? ourTie : s.tie,
      by: s.id,
    });
  }
  return out;
}

function anyClips(): boolean {
  return voiceSnapshots().some((s) => s.countdownClips);
}

/** A countdown has reached the second it counts from, and the player
 * hasn't moved or lost yet. */
function periodBlocking(): boolean {
  const now = Date.now();
  return voiceSnapshots().some((s) => s.countdownPeriodAt != null && now >= s.countdownPeriodAt);
}

function publish() {
  publishVoice({
    at: ourInterrupt ? ourAt : Date.now(),
    tie: ourTie,
    countdownPeriodAt: periodAt,
    countdownClips: clips,
    interrupt: ourInterrupt,
  });
}

function ensureHeartbeat() {
  if (heartbeat || typeof window === 'undefined') return;
  heartbeat = setInterval(() => {
    if (periodAt != null || clips || ourInterrupt) publish();
  }, 5_000);
}

function armPeriodTimer() {
  if (periodTimer) clearTimeout(periodTimer);
  periodTimer = undefined;
  const now = Date.now();
  let soonest: number | null = null;
  for (const s of voiceSnapshots()) {
    if (s.countdownPeriodAt != null && s.countdownPeriodAt > now) {
      soonest = soonest == null ? s.countdownPeriodAt : Math.min(soonest, s.countdownPeriodAt);
    }
  }
  if (soonest == null || typeof window === 'undefined') return;
  // A delay past 2^31-1 ms fires at once, which would spin. Wake again
  // shortly and look; the period's own time is what decides, not this timer.
  const wait = soonest - Date.now() + 20;
  periodTimer = setTimeout(() => reconcile(), wait > 2_147_483_647 ? 30_000 : Math.max(0, wait));
}

function startInterrupt(line: InterruptLine) {
  if (playingDefer && current) {
    current.offsetMs = pauseEventLine();
    playingDefer = false;
  } else if (!playingInterrupt) stopEventLine();
  playingInterrupt = true;
  const token = ++generation;
  const voice = findEventVoice(settings.eventVoice).id;
  setEventVoiceVolume(settings.eventVoiceVolume);
  playEventLine(voice, line, 0, () => {
    if (token !== generation) return;
    playingInterrupt = false;
    if (ourInterrupt === line) {
      ourInterrupt = null;
      publish();
    }
    reconcile();
  });
}

function startDefer(item: Queued) {
  playingDefer = true;
  current = item;
  const token = ++generation;
  const voice = item.voiceId ?? findEventVoice(settings.eventVoice).id;
  item.voiceId = voice;
  setEventVoiceVolume(settings.eventVoiceVolume);
  playEventLine(voice, item.line, item.offsetMs, () => {
    if (token !== generation) return;
    playingDefer = false;
    current = null;
    reconcile();
  });
}

function reconcile() {
  if (depth > 0) {
    pending = true;
    return;
  }
  depth++;
  try {
    ensureHeartbeat();
    armPeriodTimer();
    const winner = winningInterrupt(claims(), anyClips());
    const weWin = winner?.by === voiceWindowId() && ourInterrupt != null && winner.line === ourInterrupt;

    if (ourInterrupt && !weWin) {
      if (playingInterrupt) {
        stopEventLine();
        playingInterrupt = false;
      }
      ourInterrupt = null;
      publish();
    } else if (weWin && ourInterrupt && !playingInterrupt) {
      startInterrupt(ourInterrupt);
    }

    const blocked = anyClips() || periodBlocking() || winningInterrupt(claims(), anyClips()) != null;
    if (blocked) {
      if (playingDefer && current) {
        current.offsetMs = pauseEventLine();
        playingDefer = false;
      }
      return;
    }
    if (playingInterrupt || playingDefer) return;
    const next = current ?? queue.shift() ?? null;
    if (!next) return;
    startDefer(next);
  } finally {
    depth--;
    if (depth === 0 && pending) {
      pending = false;
      reconcile();
    }
  }
}

function listen() {
  if (listening) return;
  listening = true;
  subscribeVoiceBus(() => reconcile());
}

/** This window's countdown: `periodAt` is when it begins (epoch ms), or
 * null once the player has moved or lost. `clips` is a word sounding. */
export function noteCountdown(patch: { periodAt?: number | null; clips?: boolean }) {
  listen();
  if (patch.periodAt !== undefined) periodAt = patch.periodAt;
  if (patch.clips !== undefined) clips = patch.clips;
  publish();
  reconcile();
}

/** "Your turn." or "Game started.", if that cue is enabled. */
export function requestInterrupt(line: InterruptLine) {
  if (!enabled(line)) return;
  listen();
  if (ourInterrupt === 'game-started' && line === 'your-turn') return;
  if (playingInterrupt) {
    stopEventLine();
    playingInterrupt = false;
  }
  ourAt = Date.now();
  ourTie = ++tieSeq;
  ourInterrupt = line;
  publish();
  reconcile();
}

/** An invitation or a chat message, if that cue is enabled. It waits
 * out anything already speaking, then plays. */
export function requestDeferred(line: DeferLine) {
  if (!enabled(line)) return;
  listen();
  queue.push({ line, offsetMs: 0, voiceId: null });
  reconcile();
}
