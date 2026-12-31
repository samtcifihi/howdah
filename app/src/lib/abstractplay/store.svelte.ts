// The abstractplay.com lobby, shared by its homepage and the panels
// opened from it. A game can be reviewed from its record, or played:
// the lobby's player opens a seat, and moves the user commits are sent.
import { orderGames } from './history';
import { api, errorMessage } from '../api';
import type { AbstractPlayLobby } from '../bindings/AbstractPlayLobby';
import type { AbstractPlayStatus } from '../bindings/AbstractPlayStatus';
import type { ApChallengeView } from '../bindings/ApChallengeView';
import type { ApFinishedView } from '../bindings/ApFinishedView';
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
type Player = (id: string, watchOnly: boolean) => Promise<string | null>;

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
  newGame = $state<{ opponent?: ApPlayerView } | null>(null);
  userId = $state<string | null>(null);
  legacy = $state(false);
  canRemember = $state(false);
  archive = $state.raw<ApFinishedView[] | null>(null);
  archiveError = $state<string | null>(null);
  loadingArchive = $state(false);
  #request = 0;
  #refreshing = false;
  #archiveRequest = 0;
  #boardStatus = 0;
  history = $derived.by(() => {
    const games = new Map((this.archive ?? []).map((g) => [g.id, g]));
    for (const g of this.lobby?.recent ?? []) games.set(g.id, g);
    return [...games.values()].sort((a, b) => b.endedMs - a.endedMs);
  });

  async loadArchive(force = false) {
    if (this.loadingArchive || (!force && this.archive)) return;
    this.loadingArchive = true;
    this.archiveError = null;
    const request = ++this.#archiveRequest;
    try {
      const rows = await api.abstractPlayArchive();
      if (request === this.#archiveRequest) this.archive = rows;
    } catch (e) {
      if (request === this.#archiveRequest) this.archiveError = errorMessage(e);
    } finally {
      if (request === this.#archiveRequest) this.loadingArchive = false;
    }
  }

  isMe(id: string | null, name: string | null) {
    return id && this.userId ? id === this.userId : same(name, this.user);
  }
  invite(opponent?: ApPlayerView) {
    this.error = null;
    this.newGame = { opponent };
    void this.loadArchive();
  }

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
    const games = dedup([
      ...lobby.mine,
      ...lobby.current.filter((g) => this.isMe(g.goldId, g.gold) || this.isMe(g.silverId, g.silver)),
    ]);
    const live = new Set([...this.liveGames, ...this.liveTables].map((g) => g.id));
    const sorted = orderGames(
      games.map((g) => (live.has(g.id) ? { ...g, live: true } : g)),
      this.userId ?? '',
      user,
    );
    const challenges = dedup([
      ...lobby.myChallenges,
      ...lobby.challenges.filter((c) => this.isMe(c.challengerId, c.challenger)),
    ]);
    return { games: sorted, challenges };
  });

  incoming = $derived(
    this.yours.challenges.filter(
      (c) =>
        !c.standing &&
        !this.isMe(c.challengerId, c.challenger) &&
        (!c.opponentId || !this.userId || c.opponentId === this.userId),
    ),
  );
  outgoing = $derived(this.yours.challenges.filter((c) => this.isMe(c.challengerId, c.challenger)));
  openChallenges = $derived(
    (this.lobby?.challenges ?? []).filter((c) => c.standing && !this.isMe(c.challengerId, c.challenger)),
  );
  myTable = $derived(
    this.lobby?.tables.find((t) => this.userId && (t.hostId === this.userId || t.seats.includes(this.userId))),
  );
  openTables = $derived(
    (this.lobby?.tables ?? []).filter(
      (t) =>
        t.id !== this.myTable?.id &&
        ['waiting', 'open'].includes(t.status) &&
        (t.open || (this.userId && t.inviteId === this.userId)),
    ),
  );
  current = $derived.by(() => {
    const playing = new Set(this.lobby?.tables.filter((t) => t.status === 'playing').map((t) => t.id));
    return (this.lobby?.current ?? []).map((g) => (playing.has(g.id) && !g.live ? { ...g, live: true } : g));
  });
  liveGames = $derived(this.current.filter((g) => g.live));
  liveTables = $derived(
    (this.lobby?.tables ?? []).filter((t) => t.status === 'playing' && !this.liveGames.some((g) => g.id === t.id)),
  );
  directory = $derived(this.lobby?.suggestions ?? []);
  playedRecently = $derived.by(() => {
    const ids = new Set<string>();
    const since = Date.now() - 365 * 86400000;
    for (const g of this.history)
      if (g.endedMs >= since) {
        ids.add(g.goldId);
        ids.add(g.silverId);
      }
    return ids;
  });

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
      localStorage.setItem(
        this.dev ? 'abstractplay.dev.profiles' : 'abstractplay.profiles',
        JSON.stringify(this.profiles),
      );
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
  start(lobby = false): () => void {
    this.#starts++;
    // A board shares the desktop login. Never let it change servers or
    // download all the lobby lists just to read a note.
    const sync = () => {
      const request = ++this.#boardStatus;
      void api
        .abstractPlayStatus()
        .then((s) => {
          if (request === this.#boardStatus) this.applyStatus(s);
        })
        .catch(() => {
          this.user = null;
        });
    };
    const changed = (e: StorageEvent) => {
      if (e.key === 'abstractplay.change') sync();
    };
    if (this.#starts === 1) {
      if (lobby) {
        let dev = false;
        try {
          dev = localStorage.getItem('abstractplay.dev') === '1';
          localStorage.removeItem('abstractplay.username');
          localStorage.removeItem('abstractplay.dev.username');
        } catch {
          /* preferences unavailable */
        }
        void api
          .abstractPlayStatus()
          .then((s) => (s.username || s.dev === dev ? s : api.abstractPlayUseDev(dev)))
          .then((s) => {
            this.applyStatus(s);
          })
          .catch((e) => {
            this.user = null;
            this.error = errorMessage(e);
          });
      } else {
        sync();
        window.addEventListener('storage', changed);
        window.addEventListener('focus', sync);
        this.#stopSync = () => {
          window.removeEventListener('storage', changed);
          window.removeEventListener('focus', sync);
        };
      }
    }
    return () => {
      if (--this.#starts === 0) {
        this.#stopSync?.();
        this.#stopSync = undefined;
      }
    };
  }
  #stopSync?: () => void;

  setDev(dev: boolean) {
    return this.attempt(async () => {
      this.applyStatus(await api.abstractPlayUseDev(dev), true);
      try {
        localStorage.setItem('abstractplay.dev', dev ? '1' : '0');
      } catch {
        /* in memory */
      }
      await this.refresh(true);
    });
  }

  autoRefresh(): () => void {
    if (!this.lobby && !this.#refreshing && !this.busy) void this.refresh();
    const timer = setInterval(() => {
      const stale =
        this.updatedAt == null ||
        performance.now() - this.updatedAt > (this.myTable?.status === 'seated' ? 4_000 : REFRESH_MS);
      if (!this.busy && !this.#refreshing && !document.hidden && stale) void this.refresh(true);
    }, 5_000);
    return () => clearInterval(timer);
  }

  async refresh(quiet = false) {
    if (!quiet) {
      this.busy = true;
      this.error = null;
    }
    const request = ++this.#request;
    this.#refreshing = true;
    try {
      const next = await api.abstractPlayLobby(!quiet && this.lobby != null);
      if (request !== this.#request) return;
      this.lobby = next;
      this.updatedAt = performance.now();
    } catch (e) {
      if (request === this.#request && (!quiet || !this.error)) this.error = errorMessage(e);
    } finally {
      if (request === this.#request) this.#refreshing = false;
      if (!quiet) this.busy = false;
    }
  }

  login(username: string, password: string, remember: boolean) {
    return this.attempt(async () => {
      this.applyStatus(await api.abstractPlayLogin(username, password, remember, this.dev), true);
      await this.refresh(true);
    });
  }

  forget() {
    return this.attempt(async () => {
      this.applyStatus(await api.abstractPlayForget(this.dev), true);
    });
  }

  logout() {
    return this.attempt(async () => {
      await api.abstractPlayLogout();
      this.user = null;
      this.userId = null;
      this.lobby = null;
      this.#request++;
      this.applyStatus(await api.abstractPlayStatus(), true);
      await this.refresh(true);
    });
  }

  action(action: Parameters<typeof api.abstractPlayLobbyAction>[0], id: string, standing = false) {
    return this.attempt(async () => {
      await api.abstractPlayLobbyAction(action, id, standing);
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
  async playGame(id: string, watchOnly = false) {
    this.busy = true;
    this.error = null;
    try {
      this.error = await this.#player(id, watchOnly);
    } catch (e) {
      this.error = errorMessage(e);
    } finally {
      this.busy = false;
    }
  }

  playerOf(id: string): ApPlayerView | null {
    return this.lobby?.online.find((p) => p.id === id) ?? this.lobby?.suggestions.find((p) => p.id === id) ?? null;
  }

  private applyStatus(s: AbstractPlayStatus, broadcast = false) {
    if (this.user === undefined || this.dev !== s.dev) {
      this.profiles = {};
      try {
        this.profiles =
          JSON.parse(localStorage.getItem(s.dev ? 'abstractplay.dev.profiles' : 'abstractplay.profiles') ?? '{}') ?? {};
      } catch {
        /* no preference */
      }
      this.#archiveRequest++;
      this.loadingArchive = false;
      this.archive = null;
      this.archiveError = null;
    }
    if (this.dev !== s.dev || this.user !== s.username || this.userId !== s.userId) {
      this.#request++;
      this.#refreshing = false;
      this.lobby = null;
      this.updatedAt = null;
    }
    this.userId = s.userId;
    this.canRemember = s.canRemember;
    this.legacy = s.legacy;
    if (broadcast)
      try {
        localStorage.setItem('abstractplay.change', String(Date.now()));
      } catch {
        /* boards sync on focus */
      }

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
      return false;
    } finally {
      this.busy = false;
    }
    return true;
  }
}

export const abstractplay = new AbstractPlayStore();
