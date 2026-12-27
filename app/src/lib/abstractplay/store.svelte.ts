// The abstractplay.com lobby, shared by its homepage and the panels
// opened from it. Opening a game loads its record onto a Howdah board
// (a review; moves are not sent yet).
import { api, errorMessage } from '../api';
import type { AbstractPlayLobby } from '../bindings/AbstractPlayLobby';
import type { ApChallengeView } from '../bindings/ApChallengeView';
import type { ApGameView } from '../bindings/ApGameView';
import type { ApPlayerView } from '../bindings/ApPlayerView';

export type ApTab = 'players' | 'watch' | 'finished' | `profile:${string}`;

export const AP_PANELS: { id: 'players' | 'watch' | 'finished'; label: string; icon: 'users' | 'eye' | 'record' }[] = [
  { id: 'players', label: 'Players', icon: 'users' },
  { id: 'watch', label: 'Watch', icon: 'eye' },
  { id: 'finished', label: 'Finished games', icon: 'record' },
];

export function profileId(panel: string): string | null {
  return panel.startsWith('profile:') ? panel.slice('profile:'.length) : null;
}

const REFRESH_MS = 30_000;
const same = (a: string | null | undefined, b: string | null | undefined) =>
  a != null && b != null && a.toLowerCase() === b.toLowerCase();

function dedup<T extends { id: string }>(rows: T[]): T[] {
  const seen = new Set<string>();
  return rows.filter((row) => (seen.has(row.id) ? false : (seen.add(row.id), true)));
}

type Opener = (record: string, loading: string) => Promise<string | null>;

class AbstractPlayStore {
  /** Who is logged in; undefined until the backend says. */
  user = $state<string | null | undefined>(undefined);
  savedUser = $state<string | null>(null);
  discordUrl = $state('https://discord.abstractplay.com/');
  lobby = $state<AbstractPlayLobby | null>(null);
  updatedAt = $state<number | null>(null);
  busy = $state(false);
  error = $state<string | null>(null);
  /** The New game dialog is open. */
  newGame = $state(false);
  /** The Discord dialog is open. */
  discord = $state(false);
  /** Profile names, so the sidebar can label a panel. */
  profiles = $state<Record<string, string>>({});

  #opener: Opener = async () => 'No lobby';
  #navigate: (panel: ApTab) => void = () => {};
  #started = false;

  yours = $derived.by(() => {
    const lobby = this.lobby;
    const user = this.user;
    if (!lobby || !user) return { games: [] as ApGameView[], challenges: [] as ApChallengeView[] };
    const games = dedup([...lobby.mine, ...lobby.current.filter((g) => same(g.gold, user) || same(g.silver, user))]);
    games.sort((a, b) => Number(b.live) - Number(a.live));
    const challenges = dedup([...lobby.myChallenges, ...lobby.challenges.filter((c) => same(c.challenger, user))]);
    return { games, challenges };
  });

  /** Open correspondence challenges, then nothing of the user's own. */
  openChallenges = $derived.by(() => {
    const lobby = this.lobby;
    if (!lobby) return [] as ApChallengeView[];
    const mine = new Set(this.yours.challenges.map((c) => c.id));
    return lobby.challenges.filter((c) => !mine.has(c.id) && (c.standing || same(c.opponent, this.user)));
  });

  liveGames = $derived(this.lobby?.current.filter((g) => g.live) ?? []);

  suggestions = $derived(this.lobby?.suggestions ?? []);

  setOpener(opener: Opener) {
    this.#opener = opener;
  }

  setNavigator(navigate: (panel: ApTab) => void) {
    this.#navigate = navigate;
  }

  show(panel: ApTab) {
    this.#navigate(panel);
  }

  showProfile(player: { id: string; name: string }) {
    this.profiles = { ...this.profiles, [player.id]: player.name };
    try {
      localStorage.setItem('abstractplay.profiles', JSON.stringify(this.profiles));
    } catch {
      /* not persisted */
    }
    this.show(`profile:${player.id}`);
  }

  profileName(id: string): string {
    return (
      this.profiles[id] ??
      this.lobby?.online.find((p) => p.id === id)?.name ??
      this.lobby?.suggestions.find((p) => p.id === id)?.name ??
      'Player'
    );
  }

  /** Asks who is logged in, then the lists. Once. */
  start(): () => void {
    if (this.#started) return () => {};
    this.#started = true;
    try {
      const saved = JSON.parse(localStorage.getItem('abstractplay.profiles') ?? '{}');
      if (saved && typeof saved === 'object') this.profiles = saved;
    } catch {
      /* keep none */
    }
    void api
      .abstractPlayStatus()
      .then((s) => {
        this.savedUser = s.savedUsername;
        this.discordUrl = s.discordUrl;
        this.user = s.username;
        void this.refresh();
      })
      .catch((e) => {
        this.user = null;
        this.error = errorMessage(e);
      });
    return () => {
      this.#started = false;
    };
  }

  autoRefresh(): () => void {
    const timer = setInterval(() => {
      const stale = this.updatedAt == null || performance.now() - this.updatedAt > REFRESH_MS;
      if (!this.busy && !document.hidden && stale) void this.refresh(true);
    }, 5_000);
    return () => clearInterval(timer);
  }

  async refresh(quiet = false) {
    if (!quiet) {
      this.busy = true;
      this.error = null;
    }
    try {
      this.lobby = await api.abstractPlayLobby();
      this.updatedAt = performance.now();
      if (quiet) this.error = null;
    } catch (e) {
      this.error = errorMessage(e);
    } finally {
      if (!quiet) this.busy = false;
    }
  }

  login(username: string, password: string, remember: boolean) {
    return this.attempt(async () => {
      const s = await api.abstractPlayLogin(username, password, remember);
      this.savedUser = s.savedUsername;
      this.discordUrl = s.discordUrl;
      this.user = s.username;
      try {
        localStorage.setItem('abstractplay.username', username.trim());
      } catch {
        /* not persisted */
      }
      await this.refresh(true);
    });
  }

  logout() {
    return this.attempt(async () => {
      await api.abstractPlayLogout();
      this.user = null;
      await this.refresh(true);
    });
  }

  challenge(draft: Parameters<typeof api.abstractPlayChallenge>[0]) {
    return this.attempt(async () => {
      await api.abstractPlayChallenge(draft);
      await this.refresh(true);
    });
  }

  respond(challenge: ApChallengeView, accept: boolean) {
    return this.attempt(async () => {
      await api.abstractPlayRespond(challenge.id, challenge.standing, accept);
      await this.refresh(true);
    });
  }

  async openGame(id: string, completed: boolean) {
    this.busy = true;
    this.error = null;
    try {
      const record = await api.abstractPlayRecord(id, completed);
      this.error = await this.#opener(
        record,
        completed ? 'Opening the finished game…' : 'Opening the game from abstractplay.com…',
      );
    } catch (e) {
      this.error = errorMessage(e);
    } finally {
      this.busy = false;
    }
  }

  playerOf(id: string): ApPlayerView | null {
    return this.lobby?.online.find((p) => p.id === id) ?? this.lobby?.suggestions.find((p) => p.id === id) ?? null;
  }

  private async attempt(f: () => Promise<void>): Promise<boolean> {
    this.busy = true;
    this.error = null;
    try {
      await f();
    } catch (e) {
      this.error = errorMessage(e);
    } finally {
      this.busy = false;
    }
    return this.error == null;
  }
}

export const abstractplay = new AbstractPlayStore();
