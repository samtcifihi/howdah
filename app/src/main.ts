import { mount } from 'svelte';
import { setAudioKeepAlive, sharedAudio } from '@howdah/board/sound';
import { logAudio } from '@howdah/board/audioLog';
import App from './App.svelte';
import './app.css';
import { api, isDocked, isGameWindow, session, useSession } from './lib/api';
import { setAppearance, setChatFontSize } from './lib/appearance';
import { settings } from './lib/settings.svelte';
import Lobby from './Lobby.svelte';
import { closeSessionWithPage, inTauri, nameTab } from './lib/windows';

// Start the shared audio system as early as possible in each window, so
// the output pipeline has time to become ready before the first sound.
// Some platforms still require a user gesture; the roots' existing
// unlockOnInteraction handlers resume it in that case.
try {
  logAudio(`startup audio initialization (visibility ${document.visibilityState})`);
  setAudioKeepAlive(settings.debugAudioKeepAlive);
  const audio = sharedAudio();
  if (audio?.state === 'suspended') {
    logAudio('context resume requested: startup');
    audio.resume().then(
      () => logAudio(`context resume resolved: startup (state ${audio.state}, audio time ${audio.currentTime.toFixed(3)} s)`),
      (e) => logAudio(`context resume failed: startup: ${String(e)}`),
    );
  }
} catch (e) {
  logAudio(`startup audio initialization failed: ${String(e)}`);
  console.warn("couldn't initialize audio:", e);
}
document.addEventListener('visibilitychange', () => logAudio(`visibility: ${document.visibilityState}`));

// Before the first paint, so a dark window doesn't flash light.
setAppearance(settings.appearance);
setChatFontSize(settings.chatFontSize);

// A board docked in the lobby talks through the lobby (lib/frames.ts); in
// a plain browser (the Vite preview), the other windows talk to the dev
// bridge instead of Tauri. Either must run before anything calls invoke
// or listen.
if (isDocked) {
  const { installFrameRelay } = await import('./lib/frames');
  installFrameRelay();
} else if (import.meta.env.DEV && !inTauri) {
  const { installDevBridge } = await import('./lib/devBridge');
  installDevBridge();
  // A game window's tab closes its session as it goes, so a reload (whose
  // close may still be on its way) or a restarted bridge carries on with a
  // new one.
  const reloaded =
    (performance.getEntriesByType('navigation')[0] as PerformanceNavigationTiming | undefined)?.type === 'reload';
  if (session != null && (reloaded || !(await api.listSessions()).includes(session))) {
    useSession(await api.openSession());
  }
  nameTab();
  await closeSessionWithPage();
}

// One entry page, two roots (docs/WINDOWS.md): a game window
// (`?session=<id>`) shows its game, the main window the lobby.
export default mount(isGameWindow ? App : Lobby, { target: document.getElementById('app')! });
