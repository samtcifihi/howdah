// What every window is doing with the event voices, so a line in the lobby
// and a countdown in a game window don't talk over each other. Each window
// writes its own snapshot; the others read them. A window that goes away
// drops its snapshot, and one that stops writing is ignored after a while
// so a closed game can't hold the speaker forever.
import type { InterruptLine } from '@howdah/board/eventVoice';

const CHANNEL = 'howdah-event-voice';
const KEY = 'event-voice-bus';
/** A snapshot older than this, with no newer write, is a window that's gone. */
const STALE_MS = 20_000;

export interface VoiceSnapshot {
  id: string;
  /** When this snapshot was written (epoch ms). */
  at: number;
  tie: number;
  /** When the audio countdown period begins, or null if it won't. */
  countdownPeriodAt: number | null;
  /** A countdown word is sounding or already placed on the audio clock. */
  countdownClips: boolean;
  interrupt: InterruptLine | null;
}

const myId = `w${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`;

export function voiceWindowId(): string {
  return myId;
}

let mine: VoiceSnapshot = {
  id: myId,
  at: 0,
  tie: 0,
  countdownPeriodAt: null,
  countdownClips: false,
  interrupt: null,
};

const remote = new Map<string, VoiceSnapshot>();
const listeners = new Set<() => void>();
let channel: BroadcastChannel | null = null;
let started = false;

function fresh(s: VoiceSnapshot, now: number): boolean {
  return s.id === myId || now - s.at < STALE_MS;
}

function remember(s: VoiceSnapshot) {
  if (!s || s.id === myId || typeof s.at !== 'number') return;
  remote.set(s.id, s);
}

function readStore() {
  try {
    const raw = localStorage.getItem(KEY);
    if (!raw) return;
    const parsed = JSON.parse(raw) as Record<string, VoiceSnapshot>;
    for (const s of Object.values(parsed)) remember(s);
  } catch {
    /* the bus just won't see other windows */
  }
}

function writeStore() {
  const now = Date.now();
  const all: Record<string, VoiceSnapshot> = {};
  if (mine.at > 0) all[myId] = mine;
  for (const s of remote.values()) if (fresh(s, now)) all[s.id] = s;
  try {
    localStorage.setItem(KEY, JSON.stringify(all));
  } catch {
    /* this window still hears its own lines */
  }
}

function emit() {
  for (const fn of listeners) fn();
}

function ensure() {
  if (started || typeof window === 'undefined') return;
  started = true;
  readStore();
  try {
    channel = new BroadcastChannel(CHANNEL);
    channel.onmessage = (e: MessageEvent<VoiceSnapshot>) => {
      remember(e.data);
      emit();
    };
  } catch {
    channel = null;
  }
  window.addEventListener?.('storage', (e) => {
    if (e.key !== KEY && e.key !== null) return;
    readStore();
    emit();
  });
  window.addEventListener?.('pagehide', () => clearOwnVoice());
}

/** The snapshots still in date, including this window's. */
export function voiceSnapshots(): VoiceSnapshot[] {
  ensure();
  const now = Date.now();
  const out: VoiceSnapshot[] = [];
  if (mine.at > 0) out.push(mine);
  for (const s of remote.values()) if (fresh(s, now)) out.push(s);
  return out;
}

export function publishVoice(patch: Partial<Omit<VoiceSnapshot, 'id' | 'at'>> & { at?: number }) {
  ensure();
  mine = {
    ...mine,
    ...patch,
    id: myId,
    at: patch.at ?? Date.now(),
  };
  writeStore();
  try {
    channel?.postMessage(mine);
  } catch {
    /* other windows hear the storage write */
  }
  emit();
}

/** Drops this window's snapshot. Called as the page goes away. */
export function clearOwnVoice() {
  mine = { ...mine, at: 0, countdownPeriodAt: null, countdownClips: false, interrupt: null };
  remote.delete(myId);
  writeStore();
  try {
    channel?.postMessage({ ...mine, at: Date.now(), interrupt: null, countdownClips: false, countdownPeriodAt: null });
  } catch {
    /* already leaving */
  }
}

export function subscribeVoiceBus(fn: () => void): () => void {
  ensure();
  listeners.add(fn);
  return () => listeners.delete(fn);
}
