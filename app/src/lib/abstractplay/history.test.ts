import { expect, it } from 'vitest';
import { orderGames } from './history';
import type { ApGameView } from '../bindings/ApGameView';

it('orders by live, then own turn, then unrounded time on the correct side', () => {
  const row = (id: string, live: boolean, goldToMove: boolean, silverMs: number | null): ApGameView => ({
    id,
    live,
    goldToMove,
    silverMs,
    goldMs: 100,
    gold: 'B',
    goldId: 'b',
    silver: 'A',
    silverId: 'a',
    goldRating: null,
    silverRating: null,
    goldClock: '1d',
    silverClock: '1d',
    variants: 'Standard',
    moves: 5,
  });
  const rows = [
    row('opponent', false, true, 1),
    row('later', false, false, 86400001),
    row('unknown', false, false, null),
    row('arena', true, true, 5000),
    row('sooner', false, false, 86400000),
    row('move', true, false, 6000),
  ];
  expect(orderGames(rows, 'a', 'A').map((g) => g.id)).toEqual([
    'move',
    'arena',
    'sooner',
    'later',
    'unknown',
    'opponent',
  ]);
});
