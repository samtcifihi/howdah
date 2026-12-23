// A voice counting down the last seconds of the user's own turn, from a
// chosen starting second (ten by default, at most sixty) down to zero.
//
// Clip `n` (the word for that many seconds) is timed so it ends `offset`
// milliseconds before the clock shows `n`. With `l` the clip's length, it
// starts when `l + offset` remains above that mark: at time left
// `n * 1000 + l + offset`. A positive offset finishes the word early; a
// negative one (the slider doesn't offer it) lets the word run past the
// mark. The same arithmetic covers both.
//
// A clock that starts after a clip's start has already passed does not
// play that clip late. A later jump in the time left — a resync with the
// server — lets the word already playing finish, unless a different
// number's start is crossed, in which case that word replaces it at once.
// The same number starting again does not: the word already playing
// finishes, and the new one is dropped.
//
// Changing the starting second does not cut off a word already playing.
// That word finishes, and only then does the new second decide which
// later words still play.

/** Highest second a voice has a clip for. */
export const COUNTDOWN_MAX = 60;
/** The earliest starting second the setting offers. */
export const COUNTDOWN_MIN_FROM = 5;
/** Where the countdown begins when the setting hasn't been changed. */
export const DEFAULT_COUNTDOWN_FROM = 10;

/** One voice. `durationsMs[n]` is how long the clip for `n` plays. */
export interface Voicepack {
  /** Stored setting value; also the clip file's name without `-N.mp3`. */
  id: string;
  /** The name in the settings menu. */
  name: string;
  language: string;
  /** Heard length of each clip, index is the number spoken, zero through sixty. */
  durationsMs: readonly number[];
}

/** English first (the language most games here are played in), then
 * Japanese, and by name within a language. */
export const VOICEPACKS: readonly Voicepack[] = [
  {
    id: 'luna-english-ai',
    name: 'Luna (English, AI)',
    language: 'English',
    durationsMs: [
      630, 503, 490, 567, 550, 630, 703, 637, 510, 580, 500, 620, 623, 740, 747, 750, 820, 873, 663, 763, 587, 783, 780,
      780, 767, 850, 893, 836, 827, 820, 530, 800, 803, 797, 760, 823, 870, 787, 887, 807, 530, 777, 797, 793, 773, 840,
      899, 863, 867, 797, 643, 847, 833, 847, 823, 887, 899, 867, 893, 853, 707,
    ],
  },
  {
    id: 'akane-japanese-ai',
    name: 'Akane (Japanese, AI)',
    language: 'Japanese',
    durationsMs: [
      297, 377, 360, 413, 340, 237, 366, 407, 440, 353, 347, 630, 503, 580, 587, 510, 617, 583, 630, 633, 463, 720, 600,
      710, 687, 620, 740, 697, 747, 743, 603, 836, 727, 820, 793, 753, 850, 810, 877, 867, 513, 807, 697, 760, 760, 683,
      807, 783, 836, 830, 463, 773, 657, 747, 713, 677, 783, 743, 803, 780, 663,
    ],
  },
];

export const DEFAULT_COUNTDOWN_VOICE = VOICEPACKS[0].id;

/** `id`, or the default voice when `id` isn't one of the packs. */
export function findVoicepack(id: string | null | undefined): Voicepack {
  return VOICEPACKS.find((v) => v.id === id) ?? VOICEPACKS[0];
}

/** Time left, in ms, when clip `n` starts. */
export function countdownStartLeft(n: number, lengthMs: number, offsetMs: number): number {
  return n * 1000 + lengthMs + offsetMs;
}

/** How far apart the words of a voice sample start. */
export const PREVIEW_STEP_MS = 1000;

/** The sample button: ten down to zero, whatever second the countdown itself starts at. */
const PREVIEW_FROM = 10;

/** A sample of a voice: ten down to zero, each word a second after the last. */
export function previewCues(stepMs = PREVIEW_STEP_MS): { n: number; delayMs: number }[] {
  const cues: { n: number; delayMs: number }[] = [];
  for (let n = PREVIEW_FROM; n >= 0; n--) cues.push({ n, delayMs: (PREVIEW_FROM - n) * stepMs });
  return cues;
}

/** The seconds to speak, `from` down to zero. */
function countdownNumbers(from: number): number[] {
  const top = Math.min(COUNTDOWN_MAX, Math.max(0, Math.floor(from)));
  const numbers: number[] = [];
  for (let n = top; n >= 0; n--) numbers.push(n);
  return numbers;
}

/** What to do with the audio after a sample of the clock. */
export interface CountdownPlan {
  /** Stop the word that's playing before anything else. */
  stop: boolean;
  /** Start this clip immediately. */
  startNow: number | null;
  /** Clips still ahead, soonest first. `delayMs` is until the start. */
  upcoming: { n: number; delayMs: number }[];
}

export interface CountdownSync {
  settled: ReadonlySet<number>;
  playing: number | null;
  plan: CountdownPlan;
}

/**
 * One sample of a turn.
 * `prevLeft` null means this is the first sample: a start already in the
 * past is missed, not played. Otherwise a start crossed since `prevLeft`
 * (including several at once, when the clock jumps) comes due; of those,
 * the latest number is the one played.
 */
export function syncCountdown(args: {
  timeLeft: number;
  durationsMs: readonly number[];
  offsetMs: number;
  settled: ReadonlySet<number>;
  playing: number | null;
  prevLeft: number | null;
  /** Speak this second and the ones below it. Defaults to ten. */
  from?: number;
  /** The starting second just changed: the word already playing finishes first. */
  holdPlaying?: boolean;
}): CountdownSync {
  const settled = new Set(args.settled);
  let playing = args.playing;
  let stop = false;
  let startNow: number | null = null;
  const numbers = countdownNumbers(args.from ?? DEFAULT_COUNTDOWN_FROM);
  const start = (n: number) => countdownStartLeft(n, args.durationsMs[n] ?? 0, args.offsetMs);
  // The word sounding now is left to finish. Anything that would have to
  // start before it ends is missed, so it isn't played late afterwards.
  const hold = args.holdPlaying === true && playing != null && args.timeLeft > playing * 1000 + args.offsetMs;

  if (hold && playing != null) {
    const endLeft = playing * 1000 + args.offsetMs;
    for (const n of numbers) {
      if (n === playing || settled.has(n)) continue;
      if (start(n) >= endLeft) settled.add(n);
    }
  } else if (args.prevLeft == null) {
    const due: number[] = [];
    for (const n of numbers) {
      const delay = args.timeLeft - start(n);
      if (delay < 0) settled.add(n);
      else if (delay === 0) due.push(n);
    }
    if (due.length > 0) {
      const n = Math.min(...due);
      if (playing !== n) {
        if (playing != null) stop = true;
        startNow = n;
        playing = n;
      }
      settled.add(n);
    }
  } else {
    const crossed: number[] = [];
    for (const n of numbers) {
      if (settled.has(n)) continue;
      const at = start(n);
      if (args.prevLeft > at && args.timeLeft <= at) crossed.push(n);
    }
    if (crossed.length > 0) {
      const n = Math.min(...crossed);
      if (playing === n) settled.add(n);
      else {
        if (playing != null) stop = true;
        startNow = n;
        playing = n;
        settled.add(n);
      }
    }
  }

  const upcoming: { n: number; delayMs: number }[] = [];
  for (const n of numbers) {
    if (settled.has(n)) continue;
    const delayMs = args.timeLeft - start(n);
    if (delayMs > 0) upcoming.push({ n, delayMs });
  }
  upcoming.sort((a, b) => a.delayMs - b.delayMs);
  return { settled, playing, plan: { stop, startNow, upcoming } };
}

const STOP: CountdownPlan = { stop: true, startNow: null, upcoming: [] };

/** One turn's countdown: which words have been dealt with, and the plan
 * for the audio after each sample. A move being submitted holds it quiet
 * until the turn changes or the submit is refused. */
export class CountdownClock {
  #settled = new Set<number>();
  #playing: number | null = null;
  #prevLeft: number | null = null;
  #key: string | null = null;
  #held = false;
  #upcoming: { n: number; delayMs: number }[] = [];
  #sampledAt = 0;
  #leftAtSample = 0;
  /** A turn was being counted, so its end (other than a timeout) stops the word. */
  #live = false;
  /** Words whose clips weren't decoded when they came due. */
  #redo = new Set<number>();
  /** The starting second this turn was last sampled with. */
  #from: number | null = null;

  /** The move was sent: the word stops at once and nothing else plays
   * until this turn is over, or `release` if the move was refused. */
  hold(): CountdownPlan {
    this.#held = true;
    this.#playing = null;
    this.#upcoming = [];
    return STOP;
  }

  /** The move was refused. The caller samples the clock again. */
  release(): void {
    this.#held = false;
  }

  /** Clip `n` wasn't ready, so it didn't start. The next sample plays it if
   * the word would still be sounding, and otherwise leaves it. */
  redo(n: number) {
    this.#settled.delete(n);
    if (this.#playing === n) this.#playing = null;
    this.#upcoming = this.#upcoming.filter((u) => u.n !== n);
    this.#redo.add(n);
  }

  update(sample: {
    now: number;
    key: string | null;
    timeLeft: number | null;
    durationsMs: readonly number[];
    offsetMs: number;
    enabled: boolean;
    /** Speak this second and below. Omitted means the default, ten. */
    from?: number;
    /** Time ran out. The word playing (zero, if it came due) is left to finish. */
    timeout: boolean;
  }): CountdownPlan | null {
    if (!sample.enabled) {
      const stop = this.#live || this.#playing != null;
      this.#clear();
      return stop ? STOP : null;
    }
    const timeLeft = sample.timeLeft != null && Number.isFinite(sample.timeLeft) ? sample.timeLeft : null;
    const from = sample.from ?? DEFAULT_COUNTDOWN_FROM;
    const sync = (
      prevLeft: number | null,
      playing: number | null,
      settled: ReadonlySet<number>,
      holdPlaying: boolean,
    ) =>
      syncCountdown({
        timeLeft: timeLeft ?? 0,
        durationsMs: sample.durationsMs,
        offsetMs: sample.offsetMs,
        settled,
        playing,
        prevLeft,
        from,
        holdPlaying,
      });

    if (sample.key !== this.#key) {
      if (sample.key == null) {
        const held = this.#held;
        const live = this.#live;
        if (sample.timeout && !held && live && timeLeft != null) {
          this.#advanceSchedule(sample.now);
          const synced = sync(this.#prevLeft, this.#playing, this.#settled, false);
          const syncedRedo = this.#applyRedo(synced, timeLeft, sample.durationsMs, sample.offsetMs, from);
          this.#take(syncedRedo, timeLeft, sample.now);
          this.#key = null;
          this.#live = false;
          this.#upcoming = [];
          this.#redo.clear();
          return { stop: false, startNow: syncedRedo.plan.startNow, upcoming: [] };
        }
        const stop = live && !held;
        this.#clear();
        return stop ? STOP : null;
      }
      const stopLeftover = this.#live || this.#playing != null;
      this.#held = false;
      this.#settled = new Set();
      this.#playing = null;
      this.#prevLeft = null;
      this.#upcoming = [];
      this.#redo.clear();
      this.#from = from;
      this.#key = sample.key;
      this.#live = true;
      const synced = sync(null, null, this.#settled, false);
      if (timeLeft == null) return stopLeftover ? STOP : null;
      const syncedRedo = this.#applyRedo(synced, timeLeft, sample.durationsMs, sample.offsetMs, from);
      this.#take(syncedRedo, timeLeft, sample.now);
      return { ...syncedRedo.plan, stop: syncedRedo.plan.stop || stopLeftover };
    }

    if (this.#held || sample.key == null || timeLeft == null) return null;
    this.#advanceSchedule(sample.now);
    // The starting second moved. A word already sounding finishes; the new
    // second decides what comes after it. Seconds the new value adds, whose
    // start has already passed, are missed rather than played late.
    const previousFrom = this.#from;
    const fromChanged = previousFrom !== null && previousFrom !== from;
    if (fromChanged && previousFrom != null && this.#prevLeft != null && from > previousFrom) {
      for (let n = previousFrom + 1; n <= from && n <= COUNTDOWN_MAX; n++) {
        const at = countdownStartLeft(n, sample.durationsMs[n] ?? 0, sample.offsetMs);
        if (this.#prevLeft <= at && timeLeft < at) this.#settled.add(n);
      }
    }
    this.#from = from;
    const synced = sync(this.#prevLeft, this.#playing, this.#settled, fromChanged);
    const syncedRedo = this.#applyRedo(synced, timeLeft, sample.durationsMs, sample.offsetMs, from);
    this.#take(syncedRedo, timeLeft, sample.now);
    return syncedRedo.plan;
  }

  /** A word that failed to start plays now if it would still be sounding.
   * One whose window has passed is missed, the same as a clock that
   * started late. A word still ahead is left for the schedule. */
  #applyRedo(
    synced: CountdownSync,
    timeLeft: number,
    durationsMs: readonly number[],
    offsetMs: number,
    from: number,
  ): CountdownSync {
    if (this.#redo.size === 0) return synced;
    const redo = this.#redo;
    this.#redo = new Set();
    const settled = new Set(synced.settled);
    const sounding: number[] = [];
    for (const n of redo) {
      if (n > from) {
        settled.add(n);
        continue;
      }
      const at = countdownStartLeft(n, durationsMs[n] ?? 0, offsetMs);
      if (timeLeft > at) continue;
      if (timeLeft > n * 1000 + offsetMs) sounding.push(n);
      else settled.add(n);
    }
    const best = sounding.length > 0 ? Math.min(...sounding) : null;
    if (best == null) return { ...synced, settled };
    for (const n of sounding) if (n !== best) settled.add(n);
    if (synced.playing === best || (synced.plan.startNow != null && synced.plan.startNow <= best)) {
      settled.add(best);
      return { ...synced, settled };
    }
    settled.add(best);
    return {
      settled,
      playing: best,
      plan: {
        stop: synced.playing != null && synced.playing !== best,
        startNow: best,
        upcoming: synced.plan.upcoming.filter((u) => u.n !== best),
      },
    };
  }

  /** Words the audio was told to start since the last sample have started. */
  #advanceSchedule(now: number) {
    if (this.#prevLeft == null || this.#upcoming.length === 0) return;
    const dt = now - this.#sampledAt;
    const started = this.#upcoming.filter((u) => u.delayMs <= dt);
    if (started.length === 0) {
      this.#prevLeft = this.#leftAtSample - dt;
      return;
    }
    let latest = started[0];
    for (const u of started) if (u.delayMs >= latest.delayMs) latest = u;
    for (const u of started) this.#settled.add(u.n);
    this.#playing = latest.n;
    this.#upcoming = this.#upcoming.filter((u) => u.delayMs > dt);
    this.#prevLeft = this.#leftAtSample - dt;
  }

  #take(synced: CountdownSync, timeLeft: number, now: number) {
    this.#settled = new Set(synced.settled);
    this.#playing = synced.playing;
    this.#prevLeft = timeLeft;
    this.#upcoming = synced.plan.upcoming;
    this.#sampledAt = now;
    this.#leftAtSample = timeLeft;
    this.#live = true;
  }

  #clear() {
    this.#settled = new Set();
    this.#playing = null;
    this.#prevLeft = null;
    this.#key = null;
    this.#held = false;
    this.#upcoming = [];
    this.#live = false;
    this.#redo.clear();
    this.#from = null;
  }
}
