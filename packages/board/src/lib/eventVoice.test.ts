import { describe, expect, it } from 'vitest';
import {
  DEFAULT_EVENT_VOICE,
  EVENT_LINES,
  EVENT_VOICEPACKS,
  findEventVoice,
  winningInterrupt,
  type InterruptClaim,
} from './eventVoice';
import { eventLineUrl } from './eventVoiceAudio';
import { mp3Gapless } from './mp3';

const clips = import.meta.glob<string>('../sounds/event-voice-lines/*.mp3', {
  eager: true,
  query: '?inline',
  import: 'default',
});

function clipBytes(voiceId: string, line: string): Uint8Array {
  const url = Object.entries(clips).find(([path]) => path.endsWith(`/${voiceId}-${line}.mp3`))?.[1];
  if (!url) throw new Error(`missing ${voiceId}-${line}.mp3`);
  const binary = atob(url.slice(url.indexOf(',') + 1));
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

function claim(line: InterruptClaim['line'], at: number, by: string, tie = 0): InterruptClaim {
  return { line, at, tie, by };
}

describe('event voicepacks', () => {
  it('lists English then Japanese, under the names the menu shows', () => {
    expect(EVENT_VOICEPACKS.map((v) => v.name)).toEqual(['Luna (English, AI)', 'Akane (Japanese, AI)']);
    expect(DEFAULT_EVENT_VOICE).toBe('luna-english-ai');
    expect(findEventVoice('nope').id).toBe('luna-english-ai');
    expect(findEventVoice('akane-japanese-ai').name).toBe('Akane (Japanese, AI)');
  });

  it('records each line at the length it is heard', () => {
    for (const voice of EVENT_VOICEPACKS) {
      for (const line of EVENT_LINES) {
        const gap = mp3Gapless(clipBytes(voice.id, line));
        expect(gap, `${voice.id} ${line}`).not.toBeNull();
        expect(Math.round((gap!.length / gap!.sampleRate) * 1000)).toBe(voice.durationsMs[line]);
        expect(eventLineUrl(voice.id, line), `${voice.id} ${line}`).toBeTruthy();
      }
    }
  });
});

describe('winningInterrupt', () => {
  it('lets a later your-turn replace the one already claimed', () => {
    const first = claim('your-turn', 1, 'a');
    const second = claim('your-turn', 2, 'b');
    expect(winningInterrupt([first, second], false)?.by).toBe('b');
    expect(winningInterrupt([second, first], false)?.by).toBe('b');
  });

  it('lets game started take precedence over your turn', () => {
    const turn = claim('your-turn', 5, 'a');
    const started = claim('game-started', 1, 'b');
    expect(winningInterrupt([turn, started], false)).toMatchObject({ line: 'game-started', by: 'b' });
    // A your-turn claimed after game started still loses.
    expect(winningInterrupt([started, claim('your-turn', 9, 'c')], false)?.line).toBe('game-started');
  });

  it('keeps the newer game started when two begin together', () => {
    expect(winningInterrupt([claim('game-started', 1, 'a'), claim('game-started', 2, 'b')], false)?.by).toBe('b');
  });

  it('cancels your turn while a countdown word is sounding, and leaves game started', () => {
    expect(winningInterrupt([claim('your-turn', 1, 'a')], true)).toBeNull();
    const started = claim('game-started', 1, 'b');
    expect(winningInterrupt([claim('your-turn', 4, 'a'), started], true)).toEqual(started);
  });

  it('breaks an equal timestamp by the tie, then the window id', () => {
    expect(winningInterrupt([claim('your-turn', 1, 'a', 1), claim('your-turn', 1, 'b', 2)], false)?.by).toBe('b');
    expect(winningInterrupt([claim('your-turn', 1, 'a', 0), claim('your-turn', 1, 'b', 0)], false)?.by).toBe('b');
  });
});
