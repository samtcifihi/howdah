// Whose clock the audio countdown follows. Only a game the user is
// playing, and only their side: not a game they watch or review, and not
// their opponent.
import type { Color } from './bindings/Color';
import type { PlayersView } from './bindings/PlayersView';

/** `seated` is an arimaa.com game (a spectator's seat has no side).
 * `blocked` is a finished game, other than timing out, or a clock worked
 * out for a move already played. */
export function userCountdownSide(
  players: PlayersView | null,
  seated: boolean,
  seatSide: Color | null,
  running: Color | null,
  blocked: boolean,
): Color | null {
  if (!players || blocked || !running) return null;
  if (seated) return seatSide === running ? running : null;
  return players[running].kind === 'human' ? running : null;
}
