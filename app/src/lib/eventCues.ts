// When an event voice line is due. The line plays only if the user isn't
// looking at that part of Howdah (another panel, or the window unfocused);
// the caller checks that. These functions are the rest: a live game the
// user is playing, once, at the moment it happens.
import type { Color } from './bindings/Color';
import { parseTimeControl } from './timeControl';

/** A match, as far as the voice lines care. */
export interface CueMatch {
  gold: string;
  silver: string;
  goldHuman: boolean;
  silverHuman: boolean;
  /** A match being played, not a record being reviewed. */
  live: boolean;
  over: boolean;
  /** The latest move played (`1g ...`), or null before the first. */
  liveMove: string | null;
  puzzle: boolean;
  retro: boolean;
  /** An engine test's id, so two of its games aren't the same match. */
  test: string | null;
}

/** The user's seat at an arimaa.com game, when this board is one. */
export interface CueSeat {
  gid: string;
  side: Color | null;
  postal: boolean;
  /** The seat is waiting for the opponent to sit; the game hasn't started. */
  waiting: boolean;
  /** The watch has ended, stopped, or failed. */
  ended: boolean;
}

const DAY_MS = 86_400_000;

/** A correspondence game: a day or more per move, or arimaa.com's
 * "No time limit" (`0/0/0/0/0`). Anything else, including a control this
 * can't read, is treated as live. */
export function isCorrespondenceTimeControl(text: string | null | undefined): boolean {
  if (!text || !text.trim()) return false;
  const parsed = parseTimeControl(text, true);
  if ('error' in parsed) return false;
  const tc = parsed.tc;
  const untimed = !tc.moveMs && !tc.reserveMs && !tc.gameMs && !tc.turnLimit && !tc.maxTurnMs;
  return untimed || tc.moveMs >= DAY_MS;
}

/** The user is playing this match: a human side, and on arimaa.com their
 * own seat, and not a postal game. */
export function userPlays(match: CueMatch, seat: CueSeat | null): boolean {
  if (!match.live || match.over || match.puzzle || match.retro) return false;
  if (seat?.postal || seat?.ended) return false;
  if (seat && seat.side == null) return false;
  return match.goldHuman || match.silverHuman;
}

/** The game has begun (the opponent has sat, if it was waiting on that). */
export function matchUnderway(match: CueMatch, seat: CueSeat | null): boolean {
  return userPlays(match, seat) && !seat?.waiting;
}

/** The same match across two views. An arimaa.com game is its id; a local
 * one is its players (a test's games carry the test too). */
export function matchKey(match: CueMatch, seat: CueSeat | null): string {
  if (seat) return `gid:${seat.gid}`;
  return `local:${match.test ?? ''}:${match.gold}:${match.silver}`;
}

/**
 * The game has just started: underway, no move played yet, and this
 * window hasn't already seen it underway. A rematch (a move had been
 * played, and now none has) starts again.
 * `seen` holds keys already announced, including a game this window
 * opened onto after it had started.
 */
export function shouldCueGameStarted(
  prev: CueMatch | null,
  next: CueMatch,
  prevSeat: CueSeat | null,
  nextSeat: CueSeat | null,
  seen: ReadonlySet<string>,
): boolean {
  if (!matchUnderway(next, nextSeat)) return false;
  if (next.liveMove != null) return false;
  const key = matchKey(next, nextSeat);
  const restarted =
    prev != null && matchKey(prev, prevSeat) === key && prev.liveMove != null && matchUnderway(prev, prevSeat);
  if (restarted) return true;
  if (seen.has(key)) return false;
  if (prev && matchKey(prev, prevSeat) === key && matchUnderway(prev, prevSeat)) return false;
  return true;
}

/** Who played `liveMove` (`1g` gold, `1s` silver). */
function moverOf(liveMove: string): Color | null {
  const label = liveMove.split(' ')[0] ?? '';
  if (label.endsWith('g') || label.endsWith('w')) return 'gold';
  if (label.endsWith('s') || label.endsWith('b')) return 'silver';
  return null;
}

function userOn(match: CueMatch, seat: CueSeat | null, side: Color): boolean {
  if (seat) return seat.side === side;
  return side === 'gold' ? match.goldHuman : match.silverHuman;
}

/**
 * It has just become the user's turn, because the other side played.
 * Never the first move of the game (no move played yet), whether or not
 * "Game started." will play.
 */
export function shouldCueYourTurn(
  prev: CueMatch,
  next: CueMatch,
  prevSeat: CueSeat | null,
  nextSeat: CueSeat | null,
): boolean {
  if (!matchUnderway(next, nextSeat)) return false;
  if (matchKey(prev, prevSeat) !== matchKey(next, nextSeat)) return false;
  if (!next.liveMove || next.liveMove === prev.liveMove) return false;
  const mover = moverOf(next.liveMove);
  if (!mover) return false;
  const toMove: Color = mover === 'gold' ? 'silver' : 'gold';
  return userOn(next, nextSeat, toMove);
}
