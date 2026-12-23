// Temporary audio diagnostics. Keep recent events in
// memory across panel changes; share them with same-origin board views when
// the WebView supports BroadcastChannel. Logging must not interrupt playback.
const MAX_LINES = 6000;
const lines: string[] = [];
const listeners = new Set<() => void>();

function append(line: string) {
  lines.push(line);
  if (lines.length > MAX_LINES) lines.splice(0, lines.length - MAX_LINES);
  for (const listener of listeners) {
    try {
      listener();
    } catch {
      // A broken diagnostic panel must not stop sound playback.
    }
  }
}

function openChannel(): BroadcastChannel | null {
  if (typeof window === 'undefined' || typeof BroadcastChannel === 'undefined') return null;
  try {
    const channel = new BroadcastChannel('howdah-audio-testing');
    channel.onmessage = (event) => {
      if (typeof event.data === 'string') append(event.data);
    };
    return channel;
  } catch {
    return null;
  }
}

const channel = openChannel();
const view = (() => {
  if (typeof location === 'undefined') return 'unknown';
  const params = new URLSearchParams(location.search);
  const session = params.get('session');
  return session == null ? 'lobby' : `board ${session}${params.has('docked') ? ' (docked)' : ''}`;
})();

export function logAudio(message: string) {
  const line = `${new Date().toISOString()} [${view} +${performance.now().toFixed(1)} ms] ${message}`;
  append(line);
  try {
    channel?.postMessage(line);
  } catch {
    // Local logging remains available.
  }
}

export function audioLogText(): string {
  return lines.join('\n');
}

export function subscribeAudioLog(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function clearAudioLog() {
  lines.length = 0;
  for (const listener of listeners) listener();
}
