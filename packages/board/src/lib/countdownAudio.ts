// Plays the countdown voices. Their loudness is its own gain, not the
// app volume, and a clip that can't be found or decoded is skipped.
// Words are placed on the audio clock, so they still start on time when
// the window is in the background (a timer there can be held back).
// A sample of a voice (the settings button) is the same clips, from ten
// down to zero, and is kept apart from a game's countdown.
import type { CountdownPlan } from './countdown';
import { previewCues } from './countdown';
import { decodedClip, prepareClip, sharedAudio } from './sound';

const files = import.meta.glob<string>('../sounds/countdown/*.mp3', {
  eager: true,
  query: '?inline',
  import: 'default',
});

/** The clip's data URL, or null when the file isn't in the package. */
export function countdownClipUrl(voiceId: string, n: number): string | null {
  const path = Object.keys(files).find((p) => p.endsWith(`/${voiceId}-${n}.mp3`));
  return path ? files[path] : null;
}

/** Squared, like the app volume, so the slider feels even. A separate gain. */
function volumeGain(percent: number): number {
  return (Math.min(100, Math.max(0, percent)) / 100) ** 2;
}

interface Playing {
  n: number;
  when: number;
  source: AudioBufferSourceNode;
  gain: GainNode;
}

let master: GainNode | null = null;
let audible: Playing | null = null;
let pending: Playing[] = [];
let onReady: (() => void) | null = null;
let activityListener: ((busy: boolean) => void) | null = null;
let activity = false;
/** While a plan is being applied, words stop and start; the listener
 * hears the result, not each step in between. */
let rendering = 0;
/** "Your turn." is about a second. A countdown word closer than this
 * would talk over it. Words placed further ahead are not sounding yet. */
const OVERLAP_S = 1.25;
const MARK_S = 0.02;
let markers: AudioBufferSourceNode[] = [];
let silent: AudioBuffer | null = null;

/** Called once a clip finishes decoding, so a countdown that was waiting
 * on it can be placed. */
export function onCountdownReady(fn: () => void) {
  onReady = fn;
}

/** Called when a countdown word is sounding, or about to be, close enough
 * to overlap "Your turn." A sample of a voice doesn't count. */
export function onCountdownActivity(fn: (busy: boolean) => void) {
  activityListener = fn;
}

/** Whether a countdown word would talk over "Your turn." right now.
 * `pendingAt` is each queued word's start on the audio clock. */
export function countdownWordsOverlap(
  now: number,
  audible: boolean,
  pendingAt: readonly number[],
  horizonS = OVERLAP_S,
): boolean {
  if (audible) return true;
  return pendingAt.some((when) => when <= now + horizonS);
}

function silentBuffer(ctx: BaseAudioContext): AudioBuffer {
  if (!silent || silent.sampleRate !== ctx.sampleRate) {
    silent = ctx.createBuffer(1, Math.max(1, Math.ceil(ctx.sampleRate * MARK_S)), ctx.sampleRate);
  }
  return silent;
}

function clearMarkers() {
  for (const marker of markers) {
    marker.onended = null;
    try {
      marker.stop();
    } catch {
      /* not started, or already finished */
    }
    try {
      marker.disconnect();
    } catch {
      /* a marker is never connected */
    }
  }
  markers = [];
}

function noteActivity() {
  if (rendering > 0) return;
  clearMarkers();
  const ctx = audible?.source.context ?? pending[0]?.source.context ?? null;
  const now = ctx?.currentTime ?? 0;
  const busy = countdownWordsOverlap(
    now,
    audible != null,
    pending.map((p) => p.when),
  );
  if (busy !== activity) {
    activity = busy;
    activityListener?.(busy);
  }
  // Wake on the audio clock as the next word gets close, including in a
  // background tab, where a timer can be held back but the word is not.
  if (!ctx) return;
  const next = pending
    .map((p) => p.when)
    .filter((when) => when > now + OVERLAP_S)
    .sort((a, b) => a - b)[0];
  if (next == null) return;
  const marker = ctx.createBufferSource();
  marker.buffer = silentBuffer(ctx);
  marker.onended = () => {
    markers = markers.filter((m) => m !== marker);
    noteActivity();
  };
  try {
    marker.start(Math.max(ctx.currentTime, next - OVERLAP_S - MARK_S));
    markers.push(marker);
  } catch {
    /* the next plan will look again */
  }
}

function masterGain(ctx: AudioContext, volumePercent: number): GainNode {
  if (!master) {
    master = ctx.createGain();
    master.connect(ctx.destination);
  }
  master.gain.value = volumeGain(volumePercent);
  return master;
}

function stopPlaying(p: Playing | null) {
  if (!p) return;
  try {
    p.source.stop();
  } catch {
    /* already stopped */
  }
  p.source.disconnect();
  p.gain.disconnect();
  if (audible === p) audible = null;
  pending = pending.filter((q) => q !== p);
}

/** Drops every countdown word, playing or waiting. */
export function stopCountdown() {
  rendering++;
  try {
    clearMarkers();
    stopPlaying(audible);
    for (const p of [...pending]) stopPlaying(p);
    pending = [];
    audible = null;
  } finally {
    rendering--;
    noteActivity();
  }
}

function spawn(
  ctx: AudioContext,
  bus: GainNode,
  voiceId: string,
  n: number,
  when: number,
  waiting: number[],
): Playing | null {
  const url = countdownClipUrl(voiceId, n);
  if (!url) return null;
  const buffer = decodedClip(url);
  if (!buffer) {
    const preparing = prepareClip(url, `countdown ${voiceId} ${n}`);
    // Not decoded yet: the caller asks again once it is. A clip that failed
    // to decode is remembered and not asked for again.
    if (preparing instanceof Promise) {
      preparing.then((b) => b && onReady?.()).catch(() => {});
      waiting.push(n);
    }
    return null;
  }
  const gain = ctx.createGain();
  gain.gain.value = 1;
  gain.connect(bus);
  const source = ctx.createBufferSource();
  source.buffer = buffer;
  source.connect(gain);
  const playing: Playing = { n, when, source, gain };
  source.onended = () => {
    source.disconnect();
    gain.disconnect();
    if (audible === playing) audible = null;
    pending = pending.filter((q) => q !== playing);
    noteActivity();
  };
  try {
    source.start(when);
  } catch (e) {
    console.warn(`couldn't play countdown ${n}:`, e);
    source.disconnect();
    gain.disconnect();
    return null;
  }
  return playing;
}

/** The word already playing goes quiet as the next one starts, and that
 * can be undone if a resync moves the next word. */
function quietAt(node: Playing, when: number) {
  const g = node.gain.gain;
  const now = node.gain.context.currentTime;
  g.cancelScheduledValues(now);
  g.setValueAtTime(1, Math.max(node.when, now));
  if (when > now) g.setValueAtTime(0, when);
}

function clearQuiet(node: Playing) {
  const g = node.gain.gain;
  const now = node.gain.context.currentTime;
  g.cancelScheduledValues(now);
  g.setValueAtTime(1, now);
}

/** A word whose start time has arrived is the one playing. */
function promote(now: number) {
  const started = pending.filter((p) => p.when <= now + 0.03);
  if (started.length === 0) return;
  pending = pending.filter((p) => p.when > now + 0.03);
  started.sort((a, b) => a.when - b.when);
  const latest = started[started.length - 1];
  for (const s of started) if (s !== latest) stopPlaying(s);
  if (audible && audible !== latest) stopPlaying(audible);
  audible = latest;
}

/** Applies a plan: stop, start, and place the words still to come.
 * Errors are swallowed; a missing clip just isn't heard. Numbers whose
 * clips are still decoding are returned so they can be asked for again. */
export function renderCountdown(plan: CountdownPlan, voiceId: string, volumePercent: number): number[] {
  const waiting: number[] = [];
  rendering++;
  try {
    const ctx = sharedAudio();
    if (!ctx) return waiting;
    if (ctx.state === 'suspended') ctx.resume().catch(() => {});
    const now = ctx.currentTime;
    promote(now);
    for (const p of [...pending]) stopPlaying(p);
    if (audible) clearQuiet(audible);
    if (plan.stop) stopPlaying(audible);
    const bus = masterGain(ctx, volumePercent);
    if (plan.startNow != null && audible?.n !== plan.startNow) {
      stopPlaying(audible);
      audible = spawn(ctx, bus, voiceId, plan.startNow, now, waiting);
    }
    let prev = audible;
    for (const u of plan.upcoming) {
      const when = now + Math.max(0, u.delayMs) / 1000;
      const node = spawn(ctx, bus, voiceId, u.n, when, waiting);
      if (!node) continue;
      pending.push(node);
      if (prev) quietAt(prev, when);
      prev = node;
    }
  } catch (e) {
    console.warn('countdown:', e);
  } finally {
    rendering--;
    noteActivity();
  }
  return waiting;
}

let previewGen = 0;
let previewNodes: Playing[] = [];
let previewVolume = 100;

/** The countdown loudness, including a sample already playing. */
export function setCountdownVolume(percent: number) {
  previewVolume = percent;
  if (master) master.gain.value = volumeGain(percent);
}

/** Stops a voice sample. A game's countdown is left alone. */
export function stopCountdownPreview() {
  previewGen++;
  for (const node of previewNodes) stopPlaying(node);
  previewNodes = [];
}

/** Plays the voice from ten down to zero, each word a second after the
 * last, at the countdown volume. `onDone` runs when it finishes. A missing
 * clip is skipped. Calling it again, or stopping, drops the one in progress. */
export function playCountdownPreview(voiceId: string, onDone: () => void) {
  stopCountdownPreview();
  const gen = previewGen;
  let settled = false;
  const done = () => {
    if (settled || gen !== previewGen) return;
    settled = true;
    previewNodes = [];
    onDone();
  };

  const prepares = previewCues().map(({ n }) => {
    const url = countdownClipUrl(voiceId, n);
    if (!url) return Promise.resolve(null);
    const ready = decodedClip(url);
    if (ready) return Promise.resolve(ready);
    const preparing = prepareClip(url, `countdown ${voiceId} ${n}`);
    return preparing instanceof Promise ? preparing : Promise.resolve(preparing);
  });

  void Promise.all(prepares).then(
    () => {
      if (gen !== previewGen) return;
      try {
        const ctx = sharedAudio();
        if (!ctx) {
          done();
          return;
        }
        if (ctx.state === 'suspended') ctx.resume().catch(() => {});
        const bus = masterGain(ctx, previewVolume);
        const now = ctx.currentTime;
        let last: Playing | null = null;
        const waiting: number[] = [];
        for (const cue of previewCues()) {
          const node = spawn(ctx, bus, voiceId, cue.n, now + cue.delayMs / 1000, waiting);
          if (!node) continue;
          previewNodes.push(node);
          last = node;
        }
        if (!last) {
          done();
          return;
        }
        const endNode = last;
        const inner = endNode.source.onended;
        endNode.source.onended = (ev) => {
          inner?.call(endNode.source, ev);
          if (gen !== previewGen) return;
          done();
        };
      } catch (e) {
        console.warn('countdown preview:', e);
        done();
      }
    },
    (e) => {
      console.warn('countdown preview:', e);
      done();
    },
  );
}
