import { describe, expect, it } from 'vitest';
import type { PlayerView } from './bindings/PlayerView';
import type { PlayersView } from './bindings/PlayersView';
import { userCountdownSide } from './countdownSide';

const player = (kind: PlayerView['kind']): PlayerView => ({ kind, name: kind, engineId: null, options: [] });
const players = (gold: PlayerView['kind'], silver: PlayerView['kind']): PlayersView => ({
  gold: player(gold),
  silver: player(silver),
});

describe('userCountdownSide', () => {
  it('counts only the local human, including each side of a game between two', () => {
    expect(userCountdownSide(players('human', 'engine'), false, null, 'gold', false)).toBe('gold');
    expect(userCountdownSide(players('human', 'engine'), false, null, 'silver', false)).toBeNull();
    expect(userCountdownSide(players('human', 'human'), false, null, 'silver', false)).toBe('silver');
  });

  it('on arimaa.com counts the seat only, not a game being watched', () => {
    expect(userCountdownSide(players('human', 'remote'), true, 'gold', 'gold', false)).toBe('gold');
    expect(userCountdownSide(players('human', 'remote'), true, 'gold', 'silver', false)).toBeNull();
    expect(userCountdownSide(players('remote', 'remote'), true, null, 'gold', false)).toBeNull();
  });

  it('is quiet for a reviewed position and a finished game', () => {
    expect(userCountdownSide(players('human', 'engine'), false, null, 'gold', true)).toBeNull();
    expect(userCountdownSide(null, false, null, 'gold', false)).toBeNull();
  });
});
