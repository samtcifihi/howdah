// Plays the countdown voices. Their loudness is its own gain, not the
// app volume, and a clip that can't be found or decoded is skipped.
// Words are placed on the audio clock, so they still start on time when
// the window is in the background (a timer there can be held back).
import type { CountdownPlan } from './countdown';
import { logAudio } from './audioLog';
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
  label: string;
  stopped: boolean;
  n: number;
  when: number;
  source: AudioBufferSourceNode;
  gain: GainNode;
}

let nextCountdownRequest = 1;
let master: GainNode | null = null;
let audible: Playing | null = null;
let pending: Playing[] = [];
let onReady: (() => void) | null = null;

/** Called once a clip finishes decoding, so a countdown that was waiting
 * on it can be placed. */
export function onCountdownReady(fn: () => void) {
  onReady = fn;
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
  p.stopped = true;
  logAudio(`countdown playback stopped: ${p.label} (audio time ${p.gain.context.currentTime.toFixed(3)} s)`);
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
  logAudio('countdown stop requested');
  stopPlaying(audible);
  for (const p of [...pending]) stopPlaying(p);
  pending = [];
  audible = null;
}

function spawn(
  ctx: AudioContext,
  bus: GainNode,
  voiceId: string,
  n: number,
  when: number,
  waiting: number[],
): Playing | null {
  const label = `#C${nextCountdownRequest++} ${voiceId} ${n}`;
  logAudio(`countdown requested: ${label} (audio time ${when.toFixed(3)} s)`);
  const url = countdownClipUrl(voiceId, n);
  if (!url) {
    logAudio(`countdown discarded: ${label} (missing clip)`);
    return null;
  }
  const buffer = decodedClip(url);
  if (!buffer) {
    const preparing = prepareClip(url, `countdown ${voiceId} ${n}`);
    // Not decoded yet: the caller asks again once it is. A clip that failed
    // to decode is remembered and not asked for again.
    if (preparing instanceof Promise) {
      const asked = performance.now();
      logAudio(`countdown still decoding: ${label}`);
      preparing
        .then((b) => {
          const waited = (performance.now() - asked).toFixed(1);
          if (b) {
            logAudio(`countdown ready: ${label} after ${waited} ms waiting; requesting replan`);
            return onReady?.();
          }
          logAudio(`countdown discarded: ${label} (decode failed after ${waited} ms waiting)`);
        })
        .catch((e) => logAudio(`countdown decode/replan failed: ${label}: ${String(e)}`));
      waiting.push(n);
    } else {
      logAudio(`countdown discarded: ${label} (no decoded clip)`);
    }
    return null;
  }
  logAudio(`countdown ready: ${label} (cache hit)`);
  const gain = ctx.createGain();
  gain.gain.value = 1;
  gain.connect(bus);
  const source = ctx.createBufferSource();
  source.buffer = buffer;
  source.connect(gain);
  const playing: Playing = { label, stopped: false, n, when, source, gain };
  source.onended = () => {
    logAudio(`countdown playback ended: ${label} (audio time ${ctx.currentTime.toFixed(3)} s${playing.stopped ? ', stopped early' : ''})`);
    source.disconnect();
    gain.disconnect();
    if (audible === playing) audible = null;
    pending = pending.filter((q) => q !== playing);
  };
  try {
    source.start(when);
    logAudio(
      `countdown playback scheduled: ${label} (context ${ctx.state}, audio time ${ctx.currentTime.toFixed(3)} s, start ${when.toFixed(3)} s, clip ${(buffer.duration * 1000).toFixed(1)} ms, gain ${bus.gain.value.toFixed(3)})`,
    );
  } catch (e) {
    logAudio(`countdown scheduling failed: ${label}: ${String(e)}`);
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
  if (when > now) {
    g.setValueAtTime(0, when);
    logAudio(`countdown quiet scheduled: ${node.label} at audio time ${when.toFixed(3)} s`);
  }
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
  try {
    const ctx = sharedAudio();
    if (!ctx) {
      logAudio('countdown plan discarded: no audio context');
      return waiting;
    }
    logAudio(
      `countdown plan: ${voiceId}, volume ${volumePercent}%, stop=${plan.stop}, now=${plan.startNow ?? '-'}, upcoming=[${plan.upcoming.map((u) => `${u.n} in ${u.delayMs.toFixed(0)} ms`).join(', ')}], context ${ctx.state}, audio time ${ctx.currentTime.toFixed(3)} s`,
    );
    if (ctx.state === 'suspended') {
      logAudio('context resume requested: countdown');
      ctx.resume().then(
        () => logAudio(`context resume resolved: countdown (state ${ctx.state})`),
        (e) => logAudio(`context resume failed: countdown: ${String(e)}`),
      );
    }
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
    logAudio(`countdown render failed: ${String(e)}`);
    console.warn('countdown:', e);
  }
  return waiting;
}
