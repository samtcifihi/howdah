// The abstractplay.com lobby, shared by its homepage and the panels
// opened from it. A game can be reviewed from its record, or played:
// the lobby's player opens a seat, and moves the user commits are sent.
import { api, errorMessage } from '../api';
import type { AbstractPlayLobby } from '../bindings/AbstractPlayLobby';
import type { AbstractPlayStatus } from '../bindings/AbstractPlayStatus';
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

/** `1432 (53)`, as Abstract Play prints a rating. The number alone if the deviation is missing. */
export function ratingLabel(rating: number | null | undefined, rd: number | null | undefined): string {
  if (rating == null) return '';
  return rd == null ? String(rating) : `${rating} (${rd})`;
}

function dedup<T extends { id: string }>(rows: T[]): T[] {
  const seen = new Set<string>();
  return rows.filter((row) => (seen.has(row.id) ? false : (seen.add(row.id), true)));
}

type Opener = (record: string, loading: string) => Promise<string | null>;
/** Sits at a game (or watches it, when this account isn't seated). */
type Player = (id: string) => Promise<string | null>;

class AbstractPlayStore {
  /** Who is logged in; undefined until the backend says. */
  user = $state<string | null | undefined>(undefined);
  savedUser = $state<string | null>(null);
  /** The dev server, rather than play.abstractplay.com. */
  dev = $state(false);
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
  #player: Player = async () => 'No lobby';
  #navigate: (panel: ApTab) => void = () => {};
  #starts = 0;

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

  /** How Play opens a seat. The lobby sets this. */
  setPlayer(player: Player) {
    this.#player = player;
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

  /** Asks who is logged in, then the lists. Safe to call from more than one view. */
  start(): () => void {
    this.#starts += 1;
    if (this.#starts === 1) {
      try {
        const saved = JSON.parse(localStorage.getItem('abstractplay.profiles') ?? '{}');
        if (saved && typeof saved === 'object') this.profiles = saved;
      } catch {
        /* keep none */
      }
      let dev = false;
      try {
        dev = localStorage.getItem('abstractplay.dev') === '1';
      } catch {
        /* production */
      }
      this.dev = dev;
      void api
        .abstractPlayUseDev(dev)
        .then((s) => {
          this.applyStatus(s);
          void this.refresh();
        })
        .catch((e) => {
          this.user = null;
          this.error = errorMessage(e);
        });
    }
    return () => {
      this.#starts = Math.max(0, this.#starts - 1);
    };
  }

  /** The dev server, or production. Each keeps its own remembered login. */
  setDev(dev: boolean) {
    if (dev === this.dev) return Promise.resolve(false);
    const previous = this.dev;
    this.dev = dev;
    return this.attempt(async () => {
      try {
        localStorage.setItem('abstractplay.dev', dev ? '1' : '0');
      } catch {
        /* not persisted */
      }
      try {
        this.applyStatus(await api.abstractPlayUseDev(dev));
      } catch (e) {
        this.dev = previous;
        try {
          localStorage.setItem('abstractplay.dev', previous ? '1' : '0');
        } catch {
          /* not persisted */
        }
        throw e;
      }
      await this.refresh(true);
    });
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
      this.applyStatus(await api.abstractPlayLogin(username, password, remember));
      try {
        localStorage.setItem(this.dev ? 'abstractplay.dev.username' : 'abstractplay.username', username.trim());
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

  /** Sits at `id` and follows it. Moves committed on that board are sent. */
  async playGame(id: string) {
    this.busy = true;
    this.error = null;
    try {
      this.error = await this.#player(id);
    } catch (e) {
      this.error = errorMessage(e);
    } finally {
      this.busy = false;
    }
  }

  playerOf(id: string): ApPlayerView | null {
    return this.lobby?.online.find((p) => p.id === id) ?? this.lobby?.suggestions.find((p) => p.id === id) ?? null;
  }

  private applyStatus(s: AbstractPlayStatus) {
    this.savedUser = s.savedUsername;
    this.discordUrl = s.discordUrl;
    this.user = s.username;
    this.dev = s.dev;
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
