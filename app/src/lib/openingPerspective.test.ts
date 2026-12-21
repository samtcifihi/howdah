import { describe, expect, it } from 'vitest';
import type { PlayerView } from './bindings/PlayerView';
import type { PlayersView } from './bindings/PlayersView';
import { openingPerspective } from './openingPerspective';

const player = (kind: PlayerView['kind']): PlayerView => ({ kind, name: kind, engineId: null, options: [] });
const players = (gold: PlayerView['kind'], silver: PlayerView['kind']): PlayersView => ({
  gold: player(gold),
  silver: player(silver),
});

describe('openingPerspective', () => {
  it('puts a lone human at the bottom when asked, and otherwise leaves the view', () => {
    expect(openingPerspective(players('human', 'engine'), true)).toBe('gold');
    expect(openingPerspective(players('remote', 'human'), true)).toBe('silver');
    expect(openingPerspective(players('human', 'engine'), false)).toBeNull();
  });

  it('opens a watched game, and engine against engine, in the neutral view', () => {
    expect(openingPerspective(players('remote', 'remote'), true)).toBe('neutral');
    expect(openingPerspective(players('remote', 'remote'), false)).toBe('neutral');
    expect(openingPerspective(players('engine', 'engine'), true)).toBe('neutral');
  });

  it('leaves two local humans, and a board that is not a match, as they are', () => {
    expect(openingPerspective(players('human', 'human'), true)).toBeNull();
    expect(openingPerspective(null, true)).toBeNull();
  });
});
