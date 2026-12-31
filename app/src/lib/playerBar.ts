// What a session's view gives the board package's PlayerBar for one side.
import type { Color } from './bindings/Color';
import type { SessionView } from './bindings/SessionView';

export function barProps(view: SessionView, side: Color) {
  const i = side === 'gold' ? 0 : 1;
  const player = view.players?.[side];
  return {
    side,
    name: player?.name ?? view.tagNames[i] ?? (side === 'gold' ? 'Gold' : 'Silver'),
    rating: view.tagRatings[i] ?? (view.gameInfo?.abstractPlayId ? 'Rating unavailable' : null),
    engine: player?.kind === 'engine',
    // The live clock, or the clocks after the shown move once the game is over.
    clock: view.shownClock,
    // Assume a sent (outgoing) move succeeded for presentation: if we're
    // still showing the pre-move live node, flip the side to move.
    toMove: (() => {
      if (view.result != null) return false;
      let stm = view.position.sideToMove;
      if (view.sent != null && view.cursor !== view.sent && view.live === view.cursor) {
        stm = stm === 'gold' ? 'silver' : 'gold';
      }
      return stm === side;
    })(),
    thinking: view.thinking === side,
    captured: view.captured[side === 'gold' ? 'silver' : 'gold'],
    traded: view.captured[side],
  };
}
