import type { ApFinishedView } from '../bindings/ApFinishedView';
import type { ApGameView } from '../bindings/ApGameView';

type Match = ApFinishedView | ApGameView;

export function seat(g: Match, id: string, name: string) {
  const matches = (playerId: string, playerName: string) =>
    playerId ? playerId === id : playerName.toLowerCase() === name.toLowerCase();
  if (matches(g.goldId, g.gold)) return 'gold';
  if (matches(g.silverId, g.silver)) return 'silver';
  return null;
}

export function recordFor(games: ApFinishedView[], id: string, name: string) {
  return games.flatMap((game) => {
    const side = seat(game, id, name);
    if (!side) return [];
    const gold = side === 'gold';
    const result =
      game.result === '1/2-1/2'
        ? 'Draw'
        : game.result === '1-0' || game.result === '0-1'
          ? (game.result === '1-0') === gold
            ? 'Win'
            : 'Loss'
          : 'Unknown';
    return [{ game, result, opponent: gold ? game.silver : game.gold }];
  });
}
