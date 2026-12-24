// Voice lines for a few events: your turn, the game starting, an
// invitation, and a new chat-room message. One clip per line, per voice.
//
// "Your turn." and "Game started." play at once and replace each other.
// Game started wins over your turn. A later your turn cuts off the one
// already playing. Countdown words cancel your turn and are left to play;
// they do not cancel game started.
//
// An invitation and a chat message wait. If either would overlap another
// voice line, it pauses and resumes when that line finishes, and pauses
// again if it has to. Both also wait out an audio countdown, from when it
// begins until the player moves or loses that game, then resume.

/** The lines, in the order a voice sample plays them. */
export const EVENT_LINES = ['your-turn', 'game-started', 'invited-to-a-game', 'new-chat-message'] as const;
export type EventLine = (typeof EVENT_LINES)[number];

/** Plays at once, cutting off a lesser line. */
export const INTERRUPT_LINES = ['your-turn', 'game-started'] as const;
export type InterruptLine = (typeof INTERRUPT_LINES)[number];

/** Waits its turn, and pauses if something else needs the speaker. */
export const DEFER_LINES = ['invited-to-a-game', 'new-chat-message'] as const;
export type DeferLine = (typeof DEFER_LINES)[number];

export function isInterruptLine(line: EventLine): line is InterruptLine {
  return line === 'your-turn' || line === 'game-started';
}

/** One voice. `durationsMs` is how long each line is heard. */
export interface EventVoicepack {
  /** Stored setting value; also the clip file's name without `-<line>.mp3`. */
  id: string;
  /** The name in the settings menu. */
  name: string;
  language: string;
  durationsMs: Record<EventLine, number>;
}

/** English first (the language most games here are played in), then
 * Japanese, and by name within a language. */
export const EVENT_VOICEPACKS: readonly EventVoicepack[] = [
  {
    id: 'luna-english-ai',
    name: 'Luna (English, AI)',
    language: 'English',
    durationsMs: {
      'your-turn': 793,
      'game-started': 1006,
      'invited-to-a-game': 1842,
      'new-chat-message': 1263,
    },
  },
  {
    id: 'akane-japanese-ai',
    name: 'Akane (Japanese, AI)',
    language: 'Japanese',
    durationsMs: {
      'your-turn': 1010,
      'game-started': 1402,
      'invited-to-a-game': 1734,
      'new-chat-message': 1347,
    },
  },
];

export const DEFAULT_EVENT_VOICE = EVENT_VOICEPACKS[0].id;

/** `id`, or the default voice when `id` isn't one of the packs. */
export function findEventVoice(id: string | null | undefined): EventVoicepack {
  return EVENT_VOICEPACKS.find((v) => v.id === id) ?? EVENT_VOICEPACKS[0];
}

/** A claim on the speaker from one window. */
export interface InterruptClaim {
  line: InterruptLine;
  /** When the claim was made (epoch ms). A later one wins a tie of kind. */
  at: number;
  /** Breaks an `at` tie. Higher wins. */
  tie: number;
  /** Which window claimed it. */
  by: string;
}

/**
 * Which interrupt line should be heard.
 * Game started beats your turn, whichever was claimed first.
 * A later your turn replaces an earlier one. The same for two game-started
 * lines: the newer one is kept, so they don't play together.
 * Countdown words cancel your turn. They leave game started alone.
 */
export function winningInterrupt(claims: readonly InterruptClaim[], countdownClips: boolean): InterruptClaim | null {
  const viable = claims.filter((c) => c.line === 'game-started' || !countdownClips);
  const started = viable.filter((c) => c.line === 'game-started');
  const pool = started.length > 0 ? started : viable;
  if (pool.length === 0) return null;
  return [...pool].sort((a, b) => b.at - a.at || b.tie - a.tie || (a.by < b.by ? 1 : a.by > b.by ? -1 : 0))[0];
}
