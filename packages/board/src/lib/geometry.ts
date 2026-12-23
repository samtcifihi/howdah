import type { Square } from './types';

/** Board units per square; the playing area is 800×800. */
export const SQ = 100;

export const fileOf = (sq: Square) => sq % 8;
export const rankOf = (sq: Square) => Math.floor(sq / 8);

/** Which way the board is turned for the person looking at the screen.
 * `gold`: gold's home rank along the bottom (a1 at the lower left).
 * `silver`: silver's home rank along the bottom (h8 at the lower left).
 * `neutral`: gold's home rank along the left and silver's along the
 * right (a1 at the upper left, h8 at the lower right). */
export type Perspective = 'gold' | 'silver' | 'neutral';

/** `f` cycles gold, then silver, then neutral. */
const CYCLE: readonly Perspective[] = ['gold', 'silver', 'neutral'];

export function nextPerspective(p: Perspective): Perspective {
  const i = CYCLE.indexOf(p);
  return CYCLE[(i < 0 ? 0 : i + 1) % CYCLE.length];
}

/** The screen edge a color's home rank lies along. Pieces that show a
 * facing (a flat back, a wedge) turn to it; letters stay upright. */
export type HomeEdge = 'top' | 'bottom' | 'left' | 'right';

export function homeEdge(color: 'gold' | 'silver', perspective: Perspective): HomeEdge {
  if (perspective === 'neutral') return color === 'gold' ? 'left' : 'right';
  return color === (perspective === 'gold' ? 'gold' : 'silver') ? 'bottom' : 'top';
}

/** The side whose name is shown above the board: silver's in gold's
 * view, and gold's in silver's view and in neutral (gold's bar is on
 * top there, by gold's home rank on the left). Engine lists follow this. */
export function topSide(perspective: Perspective): 'gold' | 'silver' {
  return perspective === 'gold' ? 'silver' : 'gold';
}

/** The side whose player bar is below the board (silver in neutral). */
export function bottomSide(perspective: Perspective): 'gold' | 'silver' {
  return perspective === 'gold' ? 'gold' : 'silver';
}

/** Labels upright on the left edge (top to bottom) and the bottom edge
 * (left to right): files and ranks as the board is turned. */
export function edgeLabels(perspective: Perspective): { rows: string[]; columns: string[] } {
  const files = [...'abcdefgh'];
  const ranks = ['1', '2', '3', '4', '5', '6', '7', '8'];
  if (perspective === 'neutral') return { rows: files, columns: ranks };
  if (perspective === 'silver') return { rows: ranks, columns: [...files].reverse() };
  return { rows: [...ranks].reverse(), columns: files };
}

/** Top-left corner of a square in board units. */
export function squareXY(sq: Square, perspective: Perspective): { x: number; y: number } {
  const f = fileOf(sq);
  const r = rankOf(sq);
  if (perspective === 'silver') return { x: (7 - f) * SQ, y: r * SQ };
  // Neutral: ranks run left to right (gold's home on the left), files
  // top to bottom. A quarter turn clockwise from gold's view.
  if (perspective === 'neutral') return { x: r * SQ, y: f * SQ };
  return { x: f * SQ, y: (7 - r) * SQ };
}

/** Square under a point in board units, or null if off the board. */
export function squareAt(x: number, y: number, perspective: Perspective): Square | null {
  const col = Math.floor(x / SQ);
  const row = Math.floor(y / SQ);
  if (col < 0 || col > 7 || row < 0 || row > 7) return null;
  const f = perspective === 'silver' ? 7 - col : perspective === 'neutral' ? row : col;
  const r = perspective === 'silver' ? row : perspective === 'neutral' ? col : 7 - row;
  return r * 8 + f;
}

/** Squares as drawn, one row at a time, top first and left to right. */
export function displayRows(perspective: Perspective): Square[][] {
  return Array.from({ length: 8 }, (_, row) =>
    Array.from({ length: 8 }, (_, col) => squareAt(col * SQ + SQ / 2, row * SQ + SQ / 2, perspective)!),
  );
}

/** The stored `flipped` preference: `0` gold and `1` silver, as before,
 * and `n` for neutral. Anything else is gold. */
export function perspectiveFromPref(value: string | null): Perspective {
  if (value === '1') return 'silver';
  if (value === 'n') return 'neutral';
  return 'gold';
}

export function prefForPerspective(p: Perspective): string {
  if (p === 'silver') return '1';
  if (p === 'neutral') return 'n';
  return '0';
}

export function squareName(sq: Square): string {
  return 'abcdefgh'[fileOf(sq)] + (rankOf(sq) + 1);
}

export const TRAPS: Square[] = [18, 21, 42, 45];
