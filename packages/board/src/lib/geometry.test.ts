import { describe, expect, it } from 'vitest';
import {
  SQ,
  bottomSide,
  displayRows,
  edgeLabels,
  homeEdge,
  nextPerspective,
  perspectiveFromPref,
  prefForPerspective,
  squareAt,
  squareName,
  squareXY,
  topSide,
  type Perspective,
} from './geometry';

const sq = (name: string) => (Number(name[1]) - 1) * 8 + 'abcdefgh'.indexOf(name[0]);

describe('square placement', () => {
  const perspectives: Perspective[] = ['gold', 'silver', 'neutral'];

  it('puts the corners where each view says', () => {
    const corner = (name: string, p: Perspective) => {
      const at = squareXY(sq(name), p);
      return [at.x / SQ, at.y / SQ];
    };
    expect(corner('a1', 'gold')).toEqual([0, 7]);
    expect(corner('h8', 'gold')).toEqual([7, 0]);
    // A half turn: silver's home rank along the bottom, the a-file on the right.
    expect(corner('a8', 'silver')).toEqual([7, 7]);
    expect(corner('h8', 'silver')).toEqual([0, 7]);
    expect(corner('h1', 'silver')).toEqual([0, 0]);
    // Neutral: a1 upper left, a8 upper right, h1 lower left, h8 lower right.
    expect(corner('a1', 'neutral')).toEqual([0, 0]);
    expect(corner('a8', 'neutral')).toEqual([7, 0]);
    expect(corner('h1', 'neutral')).toEqual([0, 7]);
    expect(corner('h8', 'neutral')).toEqual([7, 7]);
  });

  it('reads the square under a point back, in every view', () => {
    for (const p of perspectives) {
      for (let i = 0; i < 64; i++) {
        const at = squareXY(i, p);
        expect(squareAt(at.x + 1, at.y + 1, p)).toBe(i);
        expect(squareName(displayRows(p)[at.y / SQ][at.x / SQ])).toBe(squareName(i));
      }
      expect(squareAt(-1, 0, p)).toBeNull();
      expect(squareAt(8 * SQ, 0, p)).toBeNull();
    }
  });
});

describe('orientation', () => {
  it('cycles gold, silver, neutral', () => {
    expect(nextPerspective('gold')).toBe('silver');
    expect(nextPerspective('silver')).toBe('neutral');
    expect(nextPerspective('neutral')).toBe('gold');
  });

  it("keeps each color's home on its edge", () => {
    expect(homeEdge('gold', 'gold')).toBe('bottom');
    expect(homeEdge('silver', 'gold')).toBe('top');
    expect(homeEdge('gold', 'silver')).toBe('top');
    expect(homeEdge('silver', 'silver')).toBe('bottom');
    expect(homeEdge('gold', 'neutral')).toBe('left');
    expect(homeEdge('silver', 'neutral')).toBe('right');
  });

  it('assigns player bars consistently in all views', () => {
    expect([topSide('gold'), bottomSide('gold')]).toEqual(['silver', 'gold']);
    expect([topSide('silver'), bottomSide('silver')]).toEqual(['gold', 'silver']);
    expect([topSide('neutral'), bottomSide('neutral')]).toEqual(['gold', 'silver']);
  });

  it('labels the edges that the files and ranks run along', () => {
    expect(edgeLabels('gold')).toEqual({
      rows: ['8', '7', '6', '5', '4', '3', '2', '1'],
      columns: [...'abcdefgh'],
    });
    expect(edgeLabels('silver').columns.join('')).toBe('hgfedcba');
    expect(edgeLabels('neutral')).toEqual({ rows: [...'abcdefgh'], columns: [...'12345678'] });
  });

  it('reads the old flip preference and stores neutral beside it', () => {
    expect(perspectiveFromPref(null)).toBe('gold');
    expect(perspectiveFromPref('0')).toBe('gold');
    expect(perspectiveFromPref('1')).toBe('silver');
    expect(perspectiveFromPref('n')).toBe('neutral');
    expect(perspectiveFromPref('other')).toBe('gold');
    expect(prefForPerspective('gold')).toBe('0');
    expect(prefForPerspective('silver')).toBe('1');
    expect(prefForPerspective('neutral')).toBe('n');
  });
});
