import { describe, expect, it } from 'vitest';
import { describeClock, parseClock, parseHours } from './clock';

describe('abstract play clocks', () => {
  it('reads hours and days the way the dialog types them', () => {
    expect(parseHours('8')).toBe(8);
    expect(parseHours('1d12h')).toBe(36);
    expect(parseClock('1d/8/2d')).toEqual([24, 8, 48]);
    expect(parseClock('3d/1d12h/5d')).toEqual([72, 36, 120]);
    expect(typeof parseClock('5d')).toBe('string');
  });

  it('describes a clock in order', () => {
    expect(describeClock(24, 8, 48)).toBe('1 day to start, 8 hours added a move, 2 days at most');
  });
});
