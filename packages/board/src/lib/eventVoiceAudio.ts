// Plays the event voice lines. Their loudness is its own gain, not the
// app volume and not the countdown's. A clip that can't be found or
// decoded is skipped; the caller is still told it ended, so a line waiting
// behind it isn't stuck.
//
// A line can be paused part way through and started again from there
// (an invitation or a chat message waiting out something else). The
// settings sample plays every line of a voice, in order, and stays apart
// from a game's lines until one of those starts.
import { EVENT_LINES, type EventLine } from './eventVoice';
import { decodedClip, prepareClip, sharedAudio } from './sound';

const files = import.meta.glob<string>('../sounds/event-voice-lines/*.mp3', {
  eager: true,
  query: '?inline',
  import: 'default',
});

/** The clip's data URL, or null when the file isn't in the package. */
export function eventLineUrl(voiceId: string, line: EventLine): string | null {
  const path = Object.keys(files).find((p) => p.endsWith(`/${voiceId}-${line}.mp3`));
  return path ? files[path] : null;
}

/** Squared, like the app volume, so the slider feels even. A separate gain. */
function volumeGain(percent: number): number {
  return (Math.min(100, Math.max(0, percent)) / 100) ** 2;
}

interface Live {
  source: AudioBufferSourceNode;
  gain: GainNode;
  /** How far into the clip `start` was told to begin, in ms. */
  offsetMs: number;
  /** The audio clock when it started. */
  startedAt: number;
}

let master: GainNode | null = null;
let volume = 100;
let live: Live | null = null;
/** Bumped whenever the line is stopped, paused, or replaced, so a source
 * that ends because of that doesn't count as the line finishing. */
let generation = 0;

let previewGen = 0;
let previewLive: Live | null = null;

function masterGain(ctx: AudioContext): GainNode {
  if (!master) {
    master = ctx.createGain();
    master.connect(ctx.destination);
  }
  master.gain.value = volumeGain(volume);
  return master;
}

function halt(node: Live | null) {
  if (!node) return;
  try {
    node.source.stop();
  } catch {
    /* already stopped */
  }
  node.source.disconnect();
  node.gain.disconnect();
}

/** The event-voice loudness, including a line or a sample already playing. */
export function setEventVoiceVolume(percent: number) {
  volume = percent;
  if (master) master.gain.value = volumeGain(percent);
}

/** How far the line has got, in ms. 0 when nothing is playing. */
export function eventLineOffset(): number {
  if (!live) return 0;
  const elapsed = Math.max(0, live.source.context.currentTime - live.startedAt) * 1000;
  return live.offsetMs + elapsed;
}

/** Drops the line. A paused one does not resume. */
export function stopEventLine() {
  generation++;
  halt(live);
  live = null;
}

/** Stops the line and reports how far it got, so it can resume later.
 * The finish callback does not run. */
export function pauseEventLine(): number {
  const at = eventLineOffset();
  stopEventLine();
  return at;
}

function startBuffer(
  ctx: AudioContext,
  buffer: AudioBuffer,
  offsetMs: number,
  gen: number,
  onEnded: () => void,
  into: 'line' | 'preview',
): boolean {
  const offsetSec = Math.max(0, offsetMs) / 1000;
  if (offsetSec >= buffer.duration - 0.02) return false;
  const gain = ctx.createGain();
  gain.gain.value = 1;
  gain.connect(masterGain(ctx));
  const source = ctx.createBufferSource();
  source.buffer = buffer;
  source.connect(gain);
  const node: Live = { source, gain, offsetMs, startedAt: ctx.currentTime };
  source.onended = () => {
    source.disconnect();
    gain.disconnect();
    if (into === 'line') {
      if (live?.source === source) live = null;
      if (gen !== generation) return;
    } else if (previewLive?.source === source) {
      previewLive = null;
      if (gen !== previewGen) return;
    } else return;
    onEnded();
  };
  try {
    source.start(node.startedAt, offsetSec);
  } catch (e) {
    console.warn("couldn't play event voice:", e);
    source.disconnect();
    gain.disconnect();
    return false;
  }
  if (into === 'line') live = node;
  else previewLive = node;
  return true;
}

/** Plays `line` of `voiceId` from `offsetMs` (0 from the start).
 * `onEnded` runs when it finishes. A missing clip skips to that too,
 * so whatever was waiting isn't held up. Starting a line stops the
 * settings sample. */
export function playEventLine(voiceId: string, line: EventLine, offsetMs: number, onEnded: () => void) {
  const gen = ++generation;
  halt(live);
  live = null;
  stopEventVoicePreview();
  const fail = () => {
    if (gen === generation) onEnded();
  };
  let ctx: AudioContext | null = null;
  try {
    ctx = sharedAudio();
  } catch (e) {
    console.warn('event voice:', e);
    queueMicrotask(fail);
    return;
  }
  if (!ctx) {
    queueMicrotask(fail);
    return;
  }
  if (ctx.state === 'suspended') ctx.resume().catch(() => {});
  const url = eventLineUrl(voiceId, line);
  if (!url) {
    queueMicrotask(fail);
    return;
  }
  const begin = (buffer: AudioBuffer | null) => {
    if (gen !== generation) return;
    try {
      if (!buffer || !startBuffer(ctx!, buffer, offsetMs, gen, onEnded, 'line')) queueMicrotask(fail);
    } catch (e) {
      console.warn('event voice:', e);
      queueMicrotask(fail);
    }
  };
  const ready = decodedClip(url);
  if (ready) {
    begin(ready);
    return;
  }
  const preparing = prepareClip(url, `event voice ${voiceId} ${line}`);
  if (preparing instanceof Promise) {
    preparing.then(begin, (e) => {
      console.warn('event voice:', e);
      begin(null);
    });
  } else begin(preparing);
}

/** Stops a voice sample. A game's line is left alone. */
export function stopEventVoicePreview() {
  previewGen++;
  halt(previewLive);
  previewLive = null;
}

/** Plays every line of the voice, in order. `onDone` runs when the last
 * one finishes. Calling it again, or stopping, drops the one in progress.
 * A missing clip is skipped. */
export function playEventVoicePreview(voiceId: string, onDone: () => void) {
  stopEventVoicePreview();
  const gen = previewGen;
  const step = (i: number) => {
    if (gen !== previewGen) return;
    if (i >= EVENT_LINES.length) {
      onDone();
      return;
    }
    const line = EVENT_LINES[i];
    const url = eventLineUrl(voiceId, line);
    const fail = () => step(i + 1);
    let ctx: AudioContext | null = null;
    try {
      ctx = sharedAudio();
    } catch (e) {
      console.warn('event voice preview:', e);
      queueMicrotask(fail);
      return;
    }
    if (!ctx || !url) {
      queueMicrotask(fail);
      return;
    }
    if (ctx.state === 'suspended') ctx.resume().catch(() => {});
    const begin = (buffer: AudioBuffer | null) => {
      if (gen !== previewGen) return;
      try {
        if (!buffer || !startBuffer(ctx!, buffer, 0, gen, () => step(i + 1), 'preview')) queueMicrotask(fail);
      } catch (e) {
        console.warn('event voice preview:', e);
        queueMicrotask(fail);
      }
    };
    const ready = decodedClip(url);
    if (ready) {
      begin(ready);
      return;
    }
    const preparing = prepareClip(url, `event voice ${voiceId} ${line}`);
    if (preparing instanceof Promise) {
      preparing.then(begin, () => begin(null));
    } else begin(preparing);
  };
  step(0);
}
