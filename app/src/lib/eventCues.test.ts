import { describe, expect, it } from 'vitest';
import {
  isCorrespondenceTimeControl,
  matchKey,
  shouldCueGameStarted,
  shouldCueYourTurn,
  type CueMatch,
  type CueSeat,
} from './eventCues';

function match(patch: Partial<CueMatch> = {}): CueMatch {
  return {
    gold: 'Ada',
    silver: 'Bea',
    goldHuman: true,
    silverHuman: false,
    live: true,
    over: false,
    liveMove: null,
    puzzle: false,
    retro: false,
    test: null,
    ...patch,
  };
}

function seat(patch: Partial<CueSeat> = {}): CueSeat {
  return { gid: '7', side: 'gold', postal: false, waiting: false, ended: false, ...patch };
}

describe('isCorrespondenceTimeControl', () => {
  it('treats a day per move, and no time limit, as correspondence', () => {
    expect(isCorrespondenceTimeControl('1d/14d/100/14d/0')).toBe(true);
    expect(isCorrespondenceTimeControl('1d/60d/100/0/300d/21d')).toBe(true);
    expect(isCorrespondenceTimeControl('0/0/0/0/0')).toBe(true);
  });

  it('treats a live control as live', () => {
    expect(isCorrespondenceTimeControl('2m/5m/100/0/30m')).toBe(false);
    expect(isCorrespondenceTimeControl('30s/2m')).toBe(false);
    expect(isCorrespondenceTimeControl(null)).toBe(false);
    expect(isCorrespondenceTimeControl('not a control')).toBe(false);
  });
});

describe('shouldCueGameStarted', () => {
  it('cues when a live game the user plays begins, once', () => {
    const seen = new Set<string>();
    const next = match();
    expect(shouldCueGameStarted(null, next, null, null, seen)).toBe(true);
    seen.add(matchKey(next, null));
    expect(shouldCueGameStarted(next, next, null, null, seen)).toBe(false);
  });

  it('does not cue a game this window opened onto after it had started', () => {
    const started = match({ liveMove: '1g Ra1' });
    expect(shouldCueGameStarted(null, started, null, null, new Set())).toBe(false);
  });

  it('does not cue the start twice', () => {
    const start = match();
    const seen = new Set([matchKey(start, null)]);
    expect(shouldCueGameStarted(start, start, null, null, seen)).toBe(false);
  });

  it('waits until the opponent sits, and skips postal games and spectators', () => {
    const waiting = seat({ waiting: true });
    const sat = seat();
    const seen = new Set<string>();
    const game = match();
    expect(shouldCueGameStarted(null, game, null, waiting, seen)).toBe(false);
    expect(shouldCueGameStarted(game, game, waiting, sat, seen)).toBe(true);
    expect(shouldCueGameStarted(null, game, null, seat({ postal: true }), seen)).toBe(false);
    expect(shouldCueGameStarted(null, game, null, seat({ side: null }), seen)).toBe(false);
    expect(shouldCueGameStarted(null, match({ goldHuman: false }), null, null, seen)).toBe(false);
  });

  it('cues a rematch after a move had been played', () => {
    const played = match({ liveMove: '2s ra7' });
    const again = match();
    const seen = new Set([matchKey(played, null)]);
    expect(shouldCueGameStarted(played, again, null, null, seen)).toBe(true);
  });
});

describe('shouldCueYourTurn', () => {
  const seatGold = seat({ side: 'gold' });
  const seatSilver = seat({ side: 'silver' });

  it('cues when the opponent has moved and it is the user to play', () => {
    const prev = match({ liveMove: null });
    const next = match({ liveMove: '1g Ra1' });
    // Gold played, so it is silver's turn. The user is gold here.
    expect(shouldCueYourTurn(prev, next, seatGold, seatGold)).toBe(false);
    expect(shouldCueYourTurn(prev, next, seatSilver, seatSilver)).toBe(true);
  });

  it('never cues the first move, even with no earlier line', () => {
    const start = match();
    expect(shouldCueYourTurn(match({ live: false }), start, null, null)).toBe(false);
    expect(shouldCueYourTurn(start, start, seatGold, seatGold)).toBe(false);
  });

  it('cues a local human once the engine has moved', () => {
    const prev = match({ liveMove: '1g Rh2' });
    const next = match({ liveMove: '1s ra7' });
    expect(shouldCueYourTurn(prev, next, null, null)).toBe(true);
    expect(shouldCueYourTurn(next, next, null, null)).toBe(false);
  });

  it('skips postal games, finished games, and games the user only watches', () => {
    const prev = match();
    const next = match({ liveMove: '1g Ra1' });
    expect(
      shouldCueYourTurn(prev, next, seat({ postal: true, side: 'silver' }), seat({ postal: true, side: 'silver' })),
    ).toBe(false);
    expect(shouldCueYourTurn(prev, match({ liveMove: '1g Ra1', over: true }), null, null)).toBe(false);
    expect(shouldCueYourTurn(prev, next, seat({ side: null }), seat({ side: null }))).toBe(false);
  });

  it('does not carry a cue from one game to another', () => {
    const prev = match({ liveMove: '1g Ra1' });
    const next = match({ liveMove: '1s ra7' });
    expect(shouldCueYourTurn(prev, next, seat({ gid: '1', side: 'gold' }), seat({ gid: '2', side: 'gold' }))).toBe(
      false,
    );
  });
});
