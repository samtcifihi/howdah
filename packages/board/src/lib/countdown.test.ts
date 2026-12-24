import { describe, expect, it } from 'vitest';
import { CountdownClock, countdownStartLeft, findVoicepack, previewCues, syncCountdown, VOICEPACKS } from './countdown';
import { countdownWordsOverlap } from './countdownAudio';
import { mp3Gapless } from './mp3';

const clips = import.meta.glob<string>('../sounds/countdown/*.mp3', {
  eager: true,
  query: '?inline',
  import: 'default',
});

/** The clip's bytes, from its data URL. */
function clipBytes(voiceId: string, n: number): Uint8Array {
  const url = Object.entries(clips).find(([path]) => path.endsWith(`/${voiceId}-${n}.mp3`))?.[1];
  if (!url) throw new Error(`missing ${voiceId}-${n}.mp3`);
  const binary = atob(url.slice(url.indexOf(',') + 1));
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

/** Every clip 400 ms, offset 100 ms: a word starts 500 ms before its mark. */
const lengths = Array.from({ length: 11 }, () => 400);
const offset = 100;
const start = (n: number) => countdownStartLeft(n, 400, offset);

describe('countdownStartLeft', () => {
  it('ends the word offset before the mark', () => {
    // The requirements' example: a 345 ms "zero" and a 120 ms offset
    // start when 465 ms remain.
    expect(countdownStartLeft(0, 345, 120)).toBe(465);
    expect(countdownStartLeft(10, 400, 100)).toBe(10_500);
    // A negative offset needs no special case: the word runs past the mark.
    expect(countdownStartLeft(0, 345, -100)).toBe(245);
  });
});

describe('syncCountdown', () => {
  it('misses a word whose start has already passed, and keeps the ones ahead', () => {
    // Clock starts at 9.5 s. "10" (start 10.5 s) is missed; "9" (start 9.5 s) is due.
    const at = syncCountdown({
      timeLeft: 9_500,
      durationsMs: lengths,
      offsetMs: offset,
      settled: new Set(),
      playing: null,
      prevLeft: null,
    });
    expect(at.settled.has(10)).toBe(true);
    expect(at.plan.startNow).toBe(9);
    expect(at.plan.upcoming.map((u) => u.n)).toEqual([8, 7, 6, 5, 4, 3, 2, 1, 0]);
    expect(at.plan.upcoming[0].delayMs).toBe(9_500 - start(8));
  });

  it('does not play a word late when the clock starts just after it', () => {
    const at = syncCountdown({
      timeLeft: start(10) - 1,
      durationsMs: lengths,
      offsetMs: offset,
      settled: new Set(),
      playing: null,
      prevLeft: null,
    });
    expect(at.settled.has(10)).toBe(true);
    expect(at.plan.startNow).toBeNull();
    expect(at.plan.upcoming[0].n).toBe(9);
  });

  it('plays a word as the clock crosses its start', () => {
    const first = syncCountdown({
      timeLeft: start(10) + 20,
      durationsMs: lengths,
      offsetMs: offset,
      settled: new Set(),
      playing: null,
      prevLeft: null,
    });
    const next = syncCountdown({
      timeLeft: start(10) - 5,
      durationsMs: lengths,
      offsetMs: offset,
      settled: first.settled,
      playing: first.playing,
      prevLeft: start(10) + 20,
    });
    expect(next.plan).toMatchObject({ stop: false, startNow: 10 });
    expect(next.playing).toBe(10);
  });

  it('a jump plays the latest word crossed and does not restart the same one', () => {
    const playing = syncCountdown({
      timeLeft: 3_200,
      durationsMs: lengths,
      offsetMs: offset,
      settled: new Set([10, 9, 8, 7, 6, 5, 4]),
      playing: 4,
      prevLeft: 4_800,
    });
    expect(playing.plan.startNow).toBe(3);
    expect(playing.plan.stop).toBe(true);

    const again = syncCountdown({
      timeLeft: 3_000,
      durationsMs: lengths,
      offsetMs: offset,
      settled: playing.settled,
      playing: playing.playing,
      prevLeft: 5_000,
    });
    // 3 is already playing. Crossing its start again, and not 2's (which
    // starts at 2.5 s), must not cut it off.
    expect(again.plan.startNow).toBeNull();
    expect(again.plan.stop).toBe(false);
    expect(again.playing).toBe(3);

    const further = syncCountdown({
      timeLeft: 2_000,
      durationsMs: lengths,
      offsetMs: offset,
      settled: again.settled,
      playing: again.playing,
      prevLeft: 3_000,
    });
    expect(further.plan).toMatchObject({ stop: true, startNow: 2 });
    expect(further.playing).toBe(2);
  });

  it('a jump the other way leaves the word playing and can count the seconds again', () => {
    const up = syncCountdown({
      timeLeft: 8_200,
      durationsMs: lengths,
      offsetMs: offset,
      settled: new Set([3]),
      playing: 3,
      prevLeft: 3_200,
    });
    expect(up.plan.startNow).toBeNull();
    expect(up.plan.stop).toBe(false);
    const down = syncCountdown({
      timeLeft: start(7) - 1,
      durationsMs: lengths,
      offsetMs: offset,
      settled: up.settled,
      playing: up.playing,
      prevLeft: 8_200,
    });
    expect(down.plan).toMatchObject({ stop: true, startNow: 7 });
  });

  it('counts from the starting second, not from sixty', () => {
    const durationsMs = Array.from({ length: 61 }, () => 400);
    const at = syncCountdown({
      timeLeft: 25_000,
      durationsMs,
      offsetMs: offset,
      settled: new Set(),
      playing: null,
      prevLeft: null,
      from: 20,
    });
    expect(at.plan.upcoming[0].n).toBe(20);
    expect(at.plan.upcoming.at(-1)?.n).toBe(0);
    expect(at.plan.upcoming.some((u) => u.n > 20)).toBe(false);
  });
});

describe('CountdownClock', () => {
  const durationsMs = lengths;

  function sample(clock: CountdownClock, now: number, timeLeft: number, key = 'play|2|gold') {
    return clock.update({ now, key, timeLeft, durationsMs, offsetMs: offset, enabled: true, timeout: false });
  }

  it('places the words ahead, then counts them as started without playing them twice', () => {
    const clock = new CountdownClock();
    const first = sample(clock, 0, 12_000);
    expect(first?.startNow).toBeNull();
    expect(first?.upcoming[0]).toEqual({ n: 10, delayMs: 12_000 - start(10) });
    // Just as "10" comes due. The schedule owns it, so the plan doesn't start it again.
    const due = 12_000 - start(10);
    const next = sample(clock, due, start(10) - 1);
    expect(next?.startNow).toBeNull();
    expect(next?.upcoming[0].n).toBe(9);
  });

  it('stops the word when the move is submitted, and resumes if it was refused', () => {
    const clock = new CountdownClock();
    sample(clock, 0, start(5) - 10);
    expect(clock.hold()).toEqual({ stop: true, startNow: null, upcoming: [] });
    expect(sample(clock, 50, start(5) - 60)).toBeNull();
    clock.release();
    const again = sample(clock, 80, start(4) - 5);
    expect(again?.startNow).toBe(4);
  });

  it('a timeout does not cut off the word', () => {
    const clock = new CountdownClock();
    sample(clock, 0, 800);
    const ended = clock.update({
      now: 100,
      key: null,
      timeLeft: 0,
      durationsMs,
      offsetMs: offset,
      enabled: true,
      timeout: true,
    });
    expect(ended?.stop).toBe(false);
    expect(ended?.startNow).toBe(0);
    // Later samples leave whatever is playing alone.
    expect(
      clock.update({ now: 500, key: null, timeLeft: 0, durationsMs, offsetMs: offset, enabled: true, timeout: true }),
    ).toBeNull();
  });

  it('plays a word whose clip was not ready, if it would still be sounding', () => {
    const clock = new CountdownClock();
    expect(sample(clock, 0, start(5))?.startNow).toBe(5);
    clock.redo(5);
    // 50 ms into a 400 ms word.
    expect(sample(clock, 50, start(5) - 50)?.startNow).toBe(5);
  });

  it('does not start that word once it would have finished, or while it is still ahead', () => {
    const clock = new CountdownClock();
    sample(clock, 0, start(5));
    clock.redo(5);
    // The word ends at 5 s plus the offset.
    expect(sample(clock, 500, 5_000)?.startNow).not.toBe(5);

    const later = new CountdownClock();
    expect(sample(later, 0, 12_000)?.upcoming[0].n).toBe(10);
    later.redo(10);
    const again = sample(later, 20, 11_980);
    expect(again?.startNow).toBeNull();
    expect(again?.upcoming[0].n).toBe(10);
  });

  it('the other side taking the clock stops the word, a timeout aside', () => {
    const clock = new CountdownClock();
    sample(clock, 0, 5_000);
    const ended = clock.update({
      now: 100,
      key: null,
      timeLeft: 20_000,
      durationsMs,
      offsetMs: offset,
      enabled: true,
      timeout: false,
    });
    expect(ended).toEqual({ stop: true, startNow: null, upcoming: [] });
  });

  it('lets the word finish when the starting second changes, then uses the new one', () => {
    const clock = new CountdownClock();
    const durationsMs = Array.from({ length: 61 }, () => 400);
    const begin = countdownStartLeft(15, 400, offset);
    const started = clock.update({
      now: 0,
      key: 'play|2|gold',
      timeLeft: begin,
      durationsMs,
      offsetMs: offset,
      enabled: true,
      timeout: false,
      from: 20,
    });
    expect(started?.startNow).toBe(15);
    const changed = clock.update({
      now: 100,
      key: 'play|2|gold',
      timeLeft: begin - 100,
      durationsMs,
      offsetMs: offset,
      enabled: true,
      timeout: false,
      from: 10,
    });
    expect(changed?.stop).toBe(false);
    expect(changed?.startNow).toBeNull();
    expect(changed?.upcoming.every((u) => u.n <= 10)).toBe(true);
    expect(changed?.upcoming.some((u) => u.n === 10)).toBe(true);
  });

  it('does not play a second already passed when the starting second is raised', () => {
    const clock = new CountdownClock();
    const durationsMs = Array.from({ length: 61 }, () => 400);
    clock.update({
      now: 0,
      key: 'play|2|gold',
      timeLeft: 12_000,
      durationsMs,
      offsetMs: offset,
      enabled: true,
      timeout: false,
      from: 10,
    });
    const raised = clock.update({
      now: 50,
      key: 'play|2|gold',
      timeLeft: 11_950,
      durationsMs,
      offsetMs: offset,
      enabled: true,
      timeout: false,
      from: 30,
    });
    expect(raised?.startNow).toBeNull();
    expect(raised?.stop).toBe(false);
    expect(raised?.upcoming.every((u) => u.n <= 11)).toBe(true);
    expect(raised?.upcoming.some((u) => u.n >= 12)).toBe(false);
  });
});

describe('voicepacks', () => {
  it('lists English then Japanese, under the names the menu shows', () => {
    expect(VOICEPACKS.map((v) => v.name)).toEqual(['Luna (English, AI)', 'Akane (Japanese, AI)']);
    expect(findVoicepack('nope').id).toBe('luna-english-ai');
    expect(findVoicepack('akane-japanese-ai').name).toBe('Akane (Japanese, AI)');
  });

  it('samples a voice from ten down to zero, a second apart', () => {
    expect(previewCues().map((cue) => [cue.n, cue.delayMs])).toEqual([
      [10, 0],
      [9, 1_000],
      [8, 2_000],
      [7, 3_000],
      [6, 4_000],
      [5, 5_000],
      [4, 6_000],
      [3, 7_000],
      [2, 8_000],
      [1, 9_000],
      [0, 10_000],
    ]);
  });

  it('records each clip at the length it is heard', () => {
    for (const voice of VOICEPACKS) {
      expect(voice.durationsMs).toHaveLength(61);
      for (let n = 0; n <= 60; n++) {
        const gap = mp3Gapless(clipBytes(voice.id, n));
        expect(gap, voice.id + n).not.toBeNull();
        expect(Math.round((gap!.length / gap!.sampleRate) * 1000)).toBe(voice.durationsMs[n]);
        expect(voice.durationsMs[n]).toBeLessThanOrEqual(900);
      }
    }
  });
});

describe('countdownWordsOverlap', () => {
  it('leaves your turn alone while the next word is still well ahead', () => {
    expect(countdownWordsOverlap(0, false, [30])).toBe(false);
    expect(countdownWordsOverlap(10, false, [12])).toBe(false);
  });

  it('yields while a word is sounding or about to start', () => {
    expect(countdownWordsOverlap(0, true, [])).toBe(true);
    expect(countdownWordsOverlap(10, false, [10.4, 11.4])).toBe(true);
    expect(countdownWordsOverlap(10, false, [9.5])).toBe(true);
  });
});
