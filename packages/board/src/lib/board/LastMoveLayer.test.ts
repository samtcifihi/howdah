import { describe, expect, it } from 'vitest';
import { render } from 'svelte/server';
import type { LastMoveView } from '../types';
import { findTheme } from '../theme';
import LastMoveLayer from './LastMoveLayer.svelte';

describe('LastMoveLayer', () => {
  const lastMove: LastMoveView = {
    color: 'gold',
    steps: [
      {
        piece: { color: 'gold', kind: 'elephant' },
        from: 9, // b2
        to: 17, // b3
        captured: { piece: { color: 'silver', kind: 'rabbit' }, square: 18 },
      },
    ],
  };
  const theme = findTheme('abstract', 'abstract');

  it('draws a mistake in the right direction in every perspective, without a ghost', () => {
    // The northward move points up, down, or right, respectively.
    for (const [perspective, points] of [
      ['gold', '150,650 150,602'],
      ['silver', '650,150 650,198'],
      ['neutral', '150,150 198,150'],
    ] as const) {
      const { body } = render(LastMoveLayer, { props: { lastMove, theme, perspective, mistake: true } });
      expect(body).toContain('class="mistake-move ');
      expect(body).toContain(`points="${points}"`);
      expect(body).not.toContain('class="ghost');
    }
  });

  it('keeps ordinary captured ghosts and suppresses them for engine lines in neutral', () => {
    const props = { lastMove, theme, perspective: 'neutral' } as const;
    const ordinary = render(LastMoveLayer, { props }).body;
    expect(ordinary).toContain('class="last-move ');
    expect(ordinary).toContain('translate(200, 200)');
    expect(ordinary).toContain('class="ghost');
    const pv = render(LastMoveLayer, { props: { ...props, pv: true } }).body;
    expect(pv).toContain('class="pv-move ');
    expect(pv).not.toContain('class="ghost');
  });
});
