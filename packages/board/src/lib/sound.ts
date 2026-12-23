// Sound effects, one per game event. The board sounds (a step, a move's
// last step, captures and a capture undone) are made in the sound lab from
// CC0 samples (`sounds/board/ATTRIBUTION.md`), and a theme can replace any
// of them (`setThemeSounds`); each play varies their pitch a little so
// repeated steps don't sound mechanical. The rest are app-wide, from
// `sounds/app/` (made the same way, one file per event, named after it).
// Whether sound is on and its volume are settings (settings.svelte.ts); the
// app passes them in with `setMuted` and `setVolume`. Each board (a window
// or a docked panel, each its own page) can also mute itself or just its
// board sounds (`setBoardSounds`).
//
// Sounds are played through Web Audio from buffers decoded once each. The
// app's are MP3s (a tenth of their WAVs' size, which matters to the web
// sites using this package), decoded by the platform and trimmed of the
// encoder's silence where it leaves that on (`mp3.ts`); a theme's WAV is
// decoded by our own decoder (`wav.ts`). Each play is a cheap buffer
// source, so overlapping sounds (a step and a capture) mix instead of
// cutting each other off. HTML audio elements, which we used before, were
// unreliable in WebKitGTK: very short clips (45 ms) often didn't play, and
// overlapping ones were dropped.
import capture from '../sounds/board/capture.mp3?inline';
import lastStep from '../sounds/board/lastStep.mp3?inline';
import ownLoss from '../sounds/board/ownLoss.mp3?inline';
import restore from '../sounds/board/restore.mp3?inline';
import boardPreset from '../sounds/board/preset.json';
import step from '../sounds/board/step.mp3?inline';
import { logAudio } from './audioLog';
import { trimGapless } from './mp3';
import { dataUrlBytes, decodeWav, isWav } from './wav';

/** The events that make a sound. */
export type SoundName =
  | 'step' // a step within a move
  | 'lastStep' // a move's last step, a committed move, a missed move watched
  | 'capture' // an opponent's piece trapped
  | 'ownLoss' // the mover's own piece trapped
  | 'restore' // a trapped piece back, as a step is undone
  | 'setupDone' // a setup committed
  | 'illegal' // a drop the rules refuse, or a move the server refused
  | 'yourTurn' // the opponent moved and the human player is to move
  | 'gameStart'
  | 'win' // a game ending, unless the lone human player lost
  | 'loss'
  | 'timeout' // a game ending on time, in place of `win` or `loss`
  | 'tick' // the low-time clock
  | 'join' // the opponent sits down at the table, or comes back
  | 'leave' // the opponent leaves the table
  | 'chat' // an opponent's chat line, or someone else's in the chat room
  | 'notification'; // a takeback request, an invitation, a postal move due

/** The sounds a theme can replace. */
export const BOARD_SOUNDS = ['step', 'lastStep', 'capture', 'ownLoss', 'restore'] as const;
export type BoardSoundName = (typeof BOARD_SOUNDS)[number];
const isBoardSound = (n: SoundName): n is BoardSoundName => (BOARD_SOUNDS as readonly string[]).includes(n);

/** How far a board sound's pitch varies from play to play, either way, by
 * default: the `jitter` the sound lab saved the default sounds with. */
const DEFAULT_VARIATION = boardPreset.settings.jitter;
let variation = DEFAULT_VARIATION;

const boardDefaults: Record<BoardSoundName, string> = { step, lastStep, capture, ownLoss, restore };

const appFiles = import.meta.glob<string>('../sounds/app/*.mp3', { eager: true, query: '?inline', import: 'default' });
const appSounds: Partial<Record<SoundName, string>> = Object.fromEntries(
  Object.entries(appFiles).map(([path, url]) => [path.slice(path.lastIndexOf('/') + 1, -'.mp3'.length), url]),
);

/** Each event's sound file, as a data URL: the app's, with the theme's board sounds. */
let sources: Partial<Record<SoundName, string>> = { ...appSounds, ...boardDefaults };

let muted = false;
let boardSounds = true;
let gain = 1;
let context: AudioContext | null = null;
/** Decoded sounds, by data URL: null if it couldn't be, a promise while
 * the platform decodes it. */
const buffers = new Map<string, AudioBuffer | null | Promise<AudioBuffer | null>>();
/** A sound asked for while it was still decoding plays when it's ready,
 * unless that's later than this after the event (the first sounds after
 * the page opens, decoded on the first click or key press). */
const LATE_MS = 250;
let nextRequest = 1;
// Sources still playing. WebKit can garbage-collect a source node nothing
// refers to before it finishes, cutting the sound off part way.
const playing = new Set<AudioBufferSourceNode>();
// Every sound goes through one long-lived node, and a silent loop plays
// into it the whole time. Without the loop, WebKitGTK's GStreamer output
// goes idle between sounds and clips the next ones while it starts up
// again (tested: the shared node alone doesn't help).
let output: GainNode | null = null;
let keepAlive: AudioBufferSourceNode | null = null;
let keepAliveEnabled = true;

export function isMuted() {
  return muted;
}

export function setMuted(m: boolean) {
  if (muted !== m) logAudio(`mute ${m ? 'on' : 'off'}`);
  muted = m;
}

/** Turns the board sounds (`BOARD_SOUNDS`: steps, moves and captures) on
 * or off; the rest still play. */
export function setBoardSounds(on: boolean) {
  if (boardSounds !== on) logAudio(`board sounds ${on ? 'on' : 'off'}`);
  boardSounds = on;
}

/** Sets the volume from a 0-100 setting, squared so the slider feels even. */
export function setVolume(percent: number) {
  const value = (Math.min(100, Math.max(0, percent)) / 100) ** 2;
  if (gain !== value) logAudio(`volume ${percent}% (gain ${value.toFixed(3)})`);
  gain = value;
  if (output) output.gain.value = gain;
}

/** Temporary diagnostic control for the silent loop. It does not close,
 * suspend, resume, or create the audio context, and does not touch its bus
 * or any ordinary/countdown sources. */
export function setAudioKeepAlive(enabled: boolean) {
  if (keepAliveEnabled !== enabled) {
    logAudio(`silent keep-alive toggle: ${enabled ? 'on' : 'off'}`);
  }
  keepAliveEnabled = enabled;
  syncKeepAlive();
}

function syncKeepAlive() {
  const ctx = context;
  if (!ctx || !output) return;
  if (!keepAliveEnabled) {
    if (!keepAlive) return;
    const source = keepAlive;
    keepAlive = null;
    try {
      source.stop();
    } catch (e) {
      logAudio(`silent keep-alive stop failed: ${String(e)}`);
    }
    source.disconnect();
    logAudio(`silent keep-alive loop stopped (context ${ctx.state}, audio time ${ctx.currentTime.toFixed(3)} s)`);
    return;
  }
  if (keepAlive) return;
  const source = ctx.createBufferSource();
  source.buffer = ctx.createBuffer(1, ctx.sampleRate, ctx.sampleRate);
  source.loop = true;
  source.connect(output);
  try {
    source.start();
    keepAlive = source;
    logAudio(`silent keep-alive loop started (context ${ctx.state}, audio time ${ctx.currentTime.toFixed(3)} s)`);
  } catch (e) {
    source.disconnect();
    logAudio(`silent keep-alive start failed: ${String(e)}`);
  }
}

/** Creates the audio context and decodes every sound. Safe to call repeatedly. */
function init(): AudioContext | null {
  if (context) return context;
  if (typeof AudioContext === 'undefined') return null;
  context = new AudioContext();
  const ctx = context;
  logAudio(`context created: ${ctx.state}, ${ctx.sampleRate} Hz`);
  ctx.addEventListener('statechange', () => {
    logAudio(`context state: ${ctx.state}, audio time ${ctx.currentTime.toFixed(3)} s`);
  });
  output = context.createGain();
  output.gain.value = gain;
  output.connect(context.destination);
  if (!keepAliveEnabled) logAudio('silent keep-alive loop disabled at startup (debug setting)');
  syncKeepAlive();
  decodeAll();
  return context;
}

/** Decodes every current sound not decoded yet. */
function decodeAll() {
  for (const [name, url] of Object.entries(sources) as [SoundName, string][]) bufferFor(name, url);
}

function bufferFor(name: SoundName, url: string): AudioBuffer | null | Promise<AudioBuffer | null> {
  const ctx = context;
  if (!ctx) return null;
  if (buffers.has(url)) return buffers.get(url)!;
  const began = performance.now();
  logAudio(`decode started: ${name}`);
  const failed = (e: unknown) => {
    logAudio(`decode failed: ${name} after ${(performance.now() - began).toFixed(1)} ms: ${String(e)}`);
    console.warn(`couldn't decode sound ${name}:`, e);
    return null;
  };
  const decoded = (buffer: AudioBuffer) => {
    logAudio(
      `decode completed: ${name} in ${(performance.now() - began).toFixed(1)} ms (clip ${(buffer.duration * 1000).toFixed(1)} ms)`,
    );
  };
  let bytes: Uint8Array;
  try {
    bytes = dataUrlBytes(url);
  } catch (e) {
    buffers.set(url, failed(e));
    return null;
  }
  if (isWav(bytes)) {
    let buffer: AudioBuffer | null = null;
    try {
      const wav = decodeWav(bytes);
      buffer = ctx.createBuffer(wav.channels.length, wav.channels[0].length, wav.sampleRate);
      wav.channels.forEach((samples, i) => buffer!.copyToChannel(samples, i));
    } catch (e) {
      failed(e);
    }
    buffers.set(url, buffer);
    if (buffer) decoded(buffer);
    return buffer;
  }
  // The platform decodes the rest (the MP3s); it takes the bytes, so it
  // gets a copy, and the header is read from these.
  const decoding = ctx
    .decodeAudioData(bytes.slice().buffer)
    .then((buffer) => {
      try {
        return trimGapless(ctx, bytes, buffer);
      } catch (e) {
        failed(e);
        throw e;
      }
    }, failed)
    .then((buffer) => {
      buffers.set(url, buffer);
      if (buffer) decoded(buffer);
      return buffer;
    });
  buffers.set(url, decoding);
  return decoding;
}

/** Uses a theme's board sounds (data URLs) in place of the defaults; any
 * it leaves out keep the default. `pitchVariation` is the theme's own
 * (from its sounds' preset), else the default's. */
export function setThemeSounds(theme: Partial<Record<BoardSoundName, string>>, pitchVariation?: number) {
  sources = { ...appSounds, ...boardDefaults, ...theme };
  variation = pitchVariation ?? DEFAULT_VARIATION;
  decodeAll();
}

/**
 * A context may start suspended until the user interacts (browser autoplay
 * rules). Resume it on the first click or key press.
 */
export function unlockOnInteraction() {
  const unlock = () => {
    const ctx = init();
    if (ctx) {
      logAudio(`context resume requested: first interaction (state ${ctx.state}, audio time ${ctx.currentTime.toFixed(3)} s)`);
      ctx.resume().then(
        () => logAudio(`context resume resolved: first interaction (state ${ctx.state}, audio time ${ctx.currentTime.toFixed(3)} s)`),
        (e) => logAudio(`context resume failed: first interaction: ${String(e)}`),
      );
    }
    window.removeEventListener('pointerdown', unlock, true);
    window.removeEventListener('keydown', unlock, true);
  };
  window.addEventListener('pointerdown', unlock, true);
  window.addEventListener('keydown', unlock, true);
}

export function play(name: SoundName) {
  // Shows which event played, also for those without a sound yet.
  if (import.meta.env.DEV) console.debug(`sound: ${name}`);
  const request = `#${nextRequest++} ${name}`;
  logAudio(`sound requested: ${request}`);
  if (muted || (!boardSounds && isBoardSound(name))) {
    logAudio(`playback discarded: ${request} (${muted ? 'muted' : 'board sounds disabled'})`);
    return;
  }
  init();
  const url = sources[name];
  const buffer = url ? bufferFor(name, url) : null;
  if (buffer instanceof Promise) {
    const asked = performance.now();
    logAudio(`sound still decoding: ${request}`);
    buffer.then((b) => {
      const waited = performance.now() - asked;
      if (!b) logAudio(`playback discarded: ${request} (decode failed after ${waited.toFixed(1)} ms waiting)`);
      else if (waited > LATE_MS) {
        logAudio(`playback discarded: ${request} (too late: waited ${waited.toFixed(1)} ms; limit ${LATE_MS} ms)`);
      } else {
        logAudio(`sound ready: ${request} after ${waited.toFixed(1)} ms waiting`);
        start(name, b, request);
      }
    });
  } else if (buffer) {
    logAudio(`sound ready: ${request} (cache hit)`);
    start(name, buffer, request);
  } else {
    logAudio(`playback discarded: ${request} (${!url ? 'no sound file' : !context ? 'no context' : 'no decoded buffer'})`);
  }
}

function start(name: SoundName, buffer: AudioBuffer, request: string) {
  const ctx = context;
  if (!ctx || !output || muted || (!boardSounds && isBoardSound(name))) {
    logAudio(`playback discarded: ${request} (${!ctx || !output ? 'no context/output' : muted ? 'muted' : 'board sounds disabled'})`);
    return;
  }
  if (ctx.state === 'suspended') {
    logAudio(`context resume requested: ${request}`);
    ctx.resume().then(
      () => logAudio(`context resume resolved: ${request} (state ${ctx.state})`),
      (e) => logAudio(`context resume failed: ${request}: ${String(e)}`),
    );
  }
  const source = ctx.createBufferSource();
  source.buffer = buffer;
  if (isBoardSound(name)) source.playbackRate.value = 1 + (Math.random() * 2 - 1) * variation;
  source.connect(output);
  playing.add(source);
  source.onended = () => {
    playing.delete(source);
    source.disconnect();
    logAudio(`playback ended: ${request} (audio time ${ctx.currentTime.toFixed(3)} s)`);
  };
  try {
    source.start();
    logAudio(
      `playback scheduled: ${request} (context ${ctx.state}, audio time ${ctx.currentTime.toFixed(3)} s, gain ${gain.toFixed(3)})`,
    );
  } catch (e) {
    logAudio(`playback scheduling failed: ${request}: ${String(e)}`);
    throw e;
  }
}

/** Context state, for debugging (e.g. from the devtools console). */
export function audioState(): string {
  return context ? `${context.state}, ${buffers.size} sounds` : 'not started';
}

/** The shared context's clock, or null before any sound has started it. */
export function audioTime(): number | null {
  return context?.currentTime ?? null;
}

/** The shared context, creating it if audio is available. Null when the
 * platform has no `AudioContext` (tests, and the first moment of a page). */
export function sharedAudio(): AudioContext | null {
  return init();
}

/** Starts decoding `url` if it isn't already. A clip that can't be decoded
 * is logged and remembered as absent, so playback stays quiet instead of
 * raising. `label` is only for that log line. */
export function prepareClip(url: string, label: string): AudioBuffer | null | Promise<AudioBuffer | null> {
  try {
    if (!init()) return null;
    return bufferFor(label, url);
  } catch (e) {
    console.warn(`couldn't prepare ${label}:`, e);
    return null;
  }
}

/** A clip that's already decoded, or null while it's decoding, failed, or unknown. */
export function decodedClip(url: string): AudioBuffer | null {
  const found = buffers.get(url);
  return found instanceof AudioBuffer ? found : null;
}
