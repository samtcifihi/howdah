<script lang="ts">
  import type { Piece } from '../types';
  import { SQ, homeEdge, type Perspective } from '../geometry';
  import { GLYPH_SIZE_DEFAULTS, pieceLetter, type Theme } from '../theme';

  /** `perspective`: which way the board is turned. A flat back, and an
   * image set's `turnedSrcs`, keep facing the piece's own home rank.
   * Letters, and image sets that don't show a facing, stay upright.
   * Neutral turns a facing image a quarter clockwise from gold's view
   * (gold points right, silver left). */
  let { piece, theme, perspective = 'gold' }: { piece: Piece; theme: Theme; perspective?: Perspective } = $props();

  const letter = $derived(pieceLetter(piece));
  const C = SQ / 2;
  const home = $derived(homeEdge(piece.color, perspective));
</script>

{#if theme.pieces.kind === 'image'}
  {@const size = SQ * (theme.pieces.scale ?? 1)}
  {@const faces = theme.pieces.turnedSrcs != null}
  <!-- Silver at the bottom uses `turnedSrcs` (a half turn). Neutral uses
       the gold-at-bottom images turned a quarter clockwise. -->
  {@const turned =
    faces && ((piece.color === 'gold' && home === 'top') || (piece.color === 'silver' && home === 'bottom'))}
  {@const srcs = (turned && theme.pieces.turnedSrcs) || theme.pieces.srcs}
  {@const quarter = faces && (home === 'left' || home === 'right')}
  {#if quarter}
    <g transform="rotate(90 {C} {C})">
      <image href={srcs[letter]} x={(SQ - size) / 2} y={(SQ - size) / 2} width={size} height={size} />
    </g>
  {:else}
    <image href={srcs[letter]} x={(SQ - size) / 2} y={(SQ - size) / 2} width={size} height={size} />
  {/if}
{:else}
  {@const c = piece.color === 'gold' ? theme.pieces.gold : theme.pieces.silver}
  {@const s = { ...GLYPH_SIZE_DEFAULTS, ...theme.pieces.sizes?.[piece.kind] }}
  <!-- The border sits inside the radius, so `radius` is the disc's full size. -->
  {@const r = s.radius - s.stroke / 2}
  <!-- A flat back moves the letter forward, toward the middle of what's left. -->
  {@const shift = s.flatBack < 1 ? (r * (1 - Math.max(-0.9, s.flatBack))) / 2 : 0}
  <!-- Drawn with the flat along the bottom, then turned onto the home edge.
       The letter stays upright and shifts toward the opponent. -->
  {@const spin = home === 'top' ? 180 : home === 'left' ? 90 : home === 'right' ? -90 : 0}
  {@const dx = home === 'left' ? 1 : home === 'right' ? -1 : 0}
  {@const dy = home === 'top' ? 1 : home === 'bottom' ? -1 : 0}
  {#if s.flatBack < 1}
    <!-- The disc cut flat on the side facing its own home row. -->
    {@const d = Math.max(-0.9, s.flatBack) * r}
    {@const w = Math.sqrt(r * r - d * d)}
    <path
      d="M {C - w} {C + d} A {r} {r} 0 {d > 0 ? 1 : 0} 1 {C + w} {C + d} Z"
      transform={spin ? `rotate(${spin} ${C} ${C})` : undefined}
      fill={c.fill}
      stroke={c.stroke}
      stroke-width={s.stroke}
      stroke-linejoin="round"
    />
  {:else}
    <circle cx={C} cy={C} {r} fill={c.fill} stroke={c.stroke} stroke-width={s.stroke} />
  {/if}
  <text
    x={C + dx * shift * 0.6}
    y={C + dy * shift * 0.6}
    text-anchor="middle"
    dominant-baseline="central"
    fill={c.text}
    font-size={s.radius * 1.05}
    font-weight="700"
    font-family="system-ui, sans-serif">{letter.toUpperCase()}</text
  >
{/if}
