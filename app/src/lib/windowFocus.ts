// Whether this Howdah window is the one the OS has in front.
//
// The page's own focus is the wrong signal for a docked board. That board
// is a frame, and while the frame holds focus a switch to another program
// often arrives as no blur at all: `document.hasFocus` stays true. In the
// app the window says so itself. A browser preview has only the page.
import { inTauri } from './windows';

/** The browser preview: the page, or a docked board's frame, has focus,
 * and the tab isn't hidden. A frame that merely *held* focus is not
 * enough, so a background tab doesn't count. */
function pageInFront(): boolean {
  if (document.visibilityState === 'hidden') return false;
  if (document.hasFocus()) return true;
  const active = document.activeElement;
  if (!(active instanceof HTMLIFrameElement)) return false;
  try {
    return active.contentWindow?.document.hasFocus() ?? false;
  } catch {
    return false;
  }
}

/** Calls `onChange` now and whenever this window is focused or not.
 * Returns the function that stops watching. */
export function watchWindowFocus(onChange: (focused: boolean) => void): () => void {
  let stopped = false;
  const stops: (() => void)[] = [];

  const fromPage = () => onChange(pageInFront());

  if (inTauri) {
    void import('@tauri-apps/api/window').then(({ getCurrentWindow }) => {
      if (stopped) return;
      const win = getCurrentWindow();
      void win
        .onFocusChanged(({ payload }) => onChange(payload))
        .then((unlisten) => {
          if (stopped) unlisten();
          else stops.push(unlisten);
        });
      // The listener doesn't report the focus the window already has.
      void win.isFocused().then(
        (focused) => {
          if (!stopped) onChange(focused);
        },
        () => {
          if (!stopped) fromPage();
        },
      );
    });
  } else {
    let timer: ReturnType<typeof setTimeout> | undefined;
    // Focus moving into a docked board's frame blurs the lobby page first.
    // The next turn is when `hasFocus` tells the window from the frame.
    const sync = () => {
      clearTimeout(timer);
      timer = setTimeout(fromPage, 0);
    };
    window.addEventListener('focus', sync);
    window.addEventListener('blur', sync);
    document.addEventListener('visibilitychange', fromPage);
    fromPage();
    stops.push(() => {
      clearTimeout(timer);
      window.removeEventListener('focus', sync);
      window.removeEventListener('blur', sync);
      document.removeEventListener('visibilitychange', fromPage);
    });
  }

  return () => {
    stopped = true;
    for (const stop of stops) stop();
  };
}
