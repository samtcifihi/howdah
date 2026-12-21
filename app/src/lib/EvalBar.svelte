<script lang="ts">
  // The analysis eval as a bar beside the board: gold's share fills from
  // gold's end, so it follows the board. With no eval for the shown
  // position yet it shows no fill rather than an even game, and keeps the
  // hidden fill at the nearest earlier move's eval, so the first eval
  // grows from there instead of from an end. Neutral lays the bar across
  // the bottom, filling from the left where gold's home rank is.
  import type { Perspective } from '@howdah/board/geometry';
  import { formatEval, goldShare } from './analysis';
  import type { Eval } from './bindings/Eval';

  let {
    evaluation,
    earlier = null,
    perspective,
  }: { evaluation: Eval | null; earlier?: Eval | null; perspective: Perspective } = $props();

  const share = $derived(goldShare(evaluation));
  const fill = $derived(evaluation ? share : goldShare(earlier));
  const text = $derived(evaluation ? formatEval(evaluation) : 'no eval yet');
  const across = $derived(perspective === 'neutral');
</script>

<div
  class="bar"
  class:flipped={perspective === 'silver'}
  class:across
  class:unknown={!evaluation}
  role="meter"
  aria-label="Evaluation for gold"
  aria-valuemin="0"
  aria-valuemax="100"
  aria-valuenow={evaluation ? Math.round(share * 100) : undefined}
  aria-valuetext={text}
  title="Evaluation, from gold's side: {text}"
>
  <div
    class="gold"
    style:height={across ? undefined : `${fill * 100}%`}
    style:width={across ? `${fill * 100}%` : undefined}
  ></div>
</div>

<style>
  .bar {
    position: relative;
    width: 14px;
    height: 100%;
    border-radius: 3px;
    overflow: hidden;
    background: #5d6168;
    border: 1px solid var(--border);
    display: flex;
    flex-direction: column-reverse;
  }
  .bar.flipped {
    flex-direction: column;
  }
  .bar.across {
    width: 100%;
    height: 14px;
    flex-direction: row;
  }
  .gold {
    background: #e8c35a;
    transition:
      height 0.4s ease-out,
      width 0.4s ease-out;
  }
  .bar.across .gold {
    height: 100%;
  }
  /* No eval yet: neither side's color, hatched. */
  .bar.unknown {
    background: repeating-linear-gradient(-45deg, #6f737a 0 4px, #5d6168 4px 8px);
  }
  .bar.unknown .gold {
    visibility: hidden;
  }
  /* The middle mark: even. */
  .bar:not(.unknown)::after {
    content: '';
    position: absolute;
    left: 0;
    right: 0;
    top: 50%;
    border-top: 1px solid rgba(0, 0, 0, 0.35);
  }
  .bar.across:not(.unknown)::after {
    top: 0;
    bottom: 0;
    left: 50%;
    right: auto;
    border-top: 0;
    border-left: 1px solid rgba(0, 0, 0, 0.35);
  }
</style>
