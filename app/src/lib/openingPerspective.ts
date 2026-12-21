// Which way the board faces when a game opens. A lone human still goes to
// the bottom when that setting is on. A match with nobody playing at this
// board — watching a game, or an engine against an engine — opens in the
// neutral view. Two local humans, and a board that isn't a match, keep
// the view it already has.
import type { Perspective } from '@howdah/board/geometry';
import type { PlayersView } from './bindings/PlayersView';

/** The view to switch to, or null to leave the board as it is. */
export function openingPerspective(players: PlayersView | null, humanAtBottom: boolean): Perspective | null {
  if (!players) return null;
  const gold = players.gold.kind === 'human';
  const silver = players.silver.kind === 'human';
  if (gold !== silver) return humanAtBottom ? (gold ? 'gold' : 'silver') : null;
  if (gold) return null;
  return 'neutral';
}
