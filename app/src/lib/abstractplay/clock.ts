// Correspondence clocks as the New game dialog describes them. The
// backend parses the same way and is what gets sent.

/** One field: `5d`, `1d12h`, `8h` or a bare number of hours. */
export function parseHours(text: string): number | string {
  const field = text.trim();
  if (!field) return 'a clock field is empty';
  let total = 0;
  let number: number | null = null;
  let sawUnit = false;
  const flush = (unit: number): string | null => {
    if (number == null) return `“${field}” has a unit without a number`;
    total += number * unit;
    number = null;
    return null;
  };
  for (const c of field) {
    if (c >= '0' && c <= '9') number = (number ?? 0) * 10 + (c.charCodeAt(0) - 48);
    else if (c === 'd' || c === 'h') {
      sawUnit = true;
      const err = flush(c === 'd' ? 24 : 1);
      if (err) return err;
    } else return `“${field}” should be hours or days`;
  }
  if (number != null) {
    if (sawUnit) return `“${field}” needs a unit on every number`;
    total += number;
  }
  return total;
}

/** `start/increment/max`, or an error to show instead of a description. */
export function parseClock(text: string): [number, number, number] | string {
  const parts = text.trim().split('/');
  if (parts.length !== 3) return 'a correspondence clock is start/increment/max';
  const parsed = parts.map(parseHours);
  if (parsed.some((p) => typeof p === 'string')) return parsed.find((p) => typeof p === 'string') as string;
  return parsed as [number, number, number];
}

function words(hours: number): string {
  const days = Math.floor(hours / 24);
  const rest = hours % 24;
  const unit = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
  if (days === 0) return unit(hours, 'hour', 'hours');
  if (rest === 0) return unit(days, 'day', 'days');
  return `${unit(days, 'day', 'days')} ${unit(rest, 'hour', 'hours')}`;
}

/** The sentence under the time control, for a parsed correspondence clock. */
export function describeClock(start: number, inc: number, max: number): string {
  return `${words(start)} to start, ${words(inc)} added a move, ${words(max)} at most`;
}
