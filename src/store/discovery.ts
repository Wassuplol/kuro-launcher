import { toast } from "sonner";
import { create } from "zustand";

import { api, CommandError, detailOf } from "../lib/ipc";
import type {
  GameBadges,
  GameDetail,
  GamePrivates,
  GameServers,
  GameSimilar,
  ShelfRow,
} from "../lib/types";

/**
 * The shelf catalogue, and the game detail it opens into.
 *
 * Two very different budgets meet in this one store. The catalogue allows a hundred and
 * twenty calls a minute and answers without a session, so a page of shelves is cheap and
 * is kept for three minutes. The server list allows three, so it stays behind a tab and
 * is never fetched on mount. They live together because opening a game and then reaching
 * its servers is one gesture, and two stores would mean two failure states for it.
 *
 * A failure is kept as words on the page: a launcher that silently shows an empty shelf
 * is indistinguishable from one with nothing to show.
 */
type Problem = { message: string; detail?: string };

/** The first page's request, so two callers share one answer instead of one empty return. */
let inflight: Promise<void> | null = null;

type DiscoveryState = {
  shelves: ShelfRow[];
  next: string | null;
  loading: boolean;
  problem: Problem | null;
  fetched: number;
  cached: boolean;
  note: string | null;
  /** First page, or the next one. `force` re-reads from the top. */
  load: (force?: boolean) => Promise<void>;
  loadMore: (quiet?: boolean) => Promise<void>;
  /** Every remaining page, in order, without blocking the first paint. */
  loadRest: () => Promise<void>;
  streaming: boolean;

  detail: GameDetail | null;
  detailLoading: boolean;
  detailProblem: Problem | null;
  loadGame: (universe: number) => Promise<void>;

  servers: GameServers | null;
  serversLoading: boolean;
  serversProblem: Problem | null;
  loadServers: (place: number, force?: boolean) => Promise<void>;

  badges: GameBadges | null;
  badgesLoading: boolean;
  badgesProblem: Problem | null;
  loadBadges: (universe: number, force?: boolean) => Promise<void>;

  privates: GamePrivates | null;
  privatesLoading: boolean;
  privatesProblem: Problem | null;
  loadPrivates: (universe: number, place: number, force?: boolean) => Promise<void>;

  similar: GameSimilar | null;
  similarLoading: boolean;
  similarProblem: Problem | null;
  loadSimilar: (universe: number) => Promise<void>;

  /** The account's star on the open game, and the press that flips it. */
  favourite: { universe: number; starred: boolean } | null;
  favouriteBusy: boolean;
  loadFavourite: (universe: number) => Promise<void>;
  setFavourite: (universe: number, starred: boolean) => Promise<void>;
};

export const useDiscovery = create<DiscoveryState>()((set, get) => ({
  shelves: [],
  next: null,
  loading: false,
  problem: null,
  fetched: 0,
  cached: false,
  note: null,
  streaming: false,
  detail: null,
  detailLoading: false,
  detailProblem: null,
  servers: null,
  serversLoading: false,
  serversProblem: null,
  badges: null,
  badgesLoading: false,
  badgesProblem: null,
  privates: null,
  privatesLoading: false,
  privatesProblem: null,
  similar: null,
  similarLoading: false,
  similarProblem: null,
  favourite: null,
  favouriteBusy: false,

  load: async (force = false) => {
    // A second caller waits for the answer instead of being handed nothing. Returning
    // early on an in-flight load is what let the background stream start before the first
    // page existed, so the catalogue stopped at five shelves and looked complete.
    if (inflight && !force) return inflight;
    if (get().shelves.length > 0 && !force) return;

    const run = (async () => {
      set({ loading: true });
      try {
        const page = await api.discoveryExplore(null);
        set({
          shelves: page.shelves,
          next: page.next,
          fetched: page.fetched,
          cached: page.cached,
          note: page.note ?? null,
          loading: false,
          problem: null,
        });
      } catch (value) {
        const failure = value instanceof CommandError ? value : null;
        const problem = {
          message: failure?.message ?? "The shelf catalogue could not be read.",
          detail: failure ? detailOf(failure.code, failure.action) : undefined,
        };
        set({ loading: false, problem });
        if (failure) toast.error(failure.message, { description: detailOf(failure.code, failure.action) });
      }
    })();

    inflight = run;
    try {
      await run;
    } finally {
      inflight = null;
    }
  },

  loadMore: async (quiet = false) => {
    const token = get().next;
    if (!token || (!quiet && get().loading)) return;

    set(quiet ? { problem: null } : { loading: true, problem: null });
    try {
      const page = await api.discoveryExplore(token);
      // A shelf that appears twice is one shelf: the catalogue can repeat a row across
      // pages when the charts shift between the two calls.
      const seen = new Set(get().shelves.map((shelf) => shelf.id));
      set((state) => ({
        shelves: [...state.shelves, ...page.shelves.filter((shelf) => !seen.has(shelf.id))],
        next: page.next,
        fetched: page.fetched,
        loading: quiet ? state.loading : false,
      }));
    } catch (value) {
      const failure = value instanceof CommandError ? value : null;
      set({
        loading: false,
        problem: {
          message: failure?.message ?? "The next shelves could not be read.",
          detail: failure ? detailOf(failure.code, failure.action) : undefined,
        },
      });
    }
  },

  /**
   * The rest of the catalogue, four pages of it, in the background.
   *
   * The genre rows are on the third page, so a page that only reads the first would show
   * five shelves and a genre bar that never arrives. Each page is one call against a
   * hundred and twenty a minute, and every one of them is cached for three minutes.
   */
  loadRest: async () => {
    if (get().streaming) return;
    set({ streaming: true });
    // Home fires both at mount. Without this the loop reads `next` before the first page
    // has answered, sees null, and the catalogue quietly stops at five shelves.
    if (get().shelves.length === 0) await get().load();
    for (let page = 0; page < 8 && get().next && !get().problem; page += 1) {
      await get().loadMore(true);
    }
    set({ streaming: false });
  },

  /** One game. Cheap enough to fetch again when the id changes, never on a timer. */
  loadGame: async (universe) => {
    if (get().detail?.universe === universe) return;
    set({
      detailLoading: true,
      detailProblem: null,
      detail: null,
      servers: null,
      badges: null,
      badgesProblem: null,
      privates: null,
      privatesProblem: null,
      similar: null,
      similarProblem: null,
      favourite: null,
    });
    try {
      set({ detail: await api.discoveryGame(universe), detailLoading: false });
    } catch (value) {
      const failure = value instanceof CommandError ? value : null;
      set({
        detailLoading: false,
        detailProblem: {
          message: failure?.message ?? "That game could not be read.",
          detail: failure ? detailOf(failure.code, failure.action) : undefined,
        },
      });
    }
  },

  /**
   * The server list. Three calls a minute, so this is only ever called from the
   * Servers tab, and an answer already in hand is not asked for again.
   */
  loadServers: async (place, force = false) => {
    // Three calls a minute is the tightest ceiling in the app after search, so the
    // cached answer is the default. A control that says "Ask again" has to be able to
    // mean it, which is what `force` is for: without it the button did nothing and
    // looked broken.
    if (!force && get().servers?.place === place && !get().serversProblem) return;
    set({ serversLoading: true, serversProblem: null });
    try {
      set({ servers: await api.discoveryServers(place), serversLoading: false });
    } catch (value) {
      const failure = value instanceof CommandError ? value : null;
      set({
        serversLoading: false,
        serversProblem: {
          message: failure?.message ?? "The server list could not be read.",
          detail: failure ? detailOf(failure.code, failure.action) : undefined,
        },
      });
    }
  },

  /**
   * The badges under the description.
   *
   * A hundred calls a minute, so this is one call on mount and five minutes of
   * cache. A failure is a quiet line, not a toast: a game with a badge problem is
   * still a game, and the page can say what is missing without interrupting.
   */
  loadBadges: async (universe, force = false) => {
    if (!force && get().badges?.universe === universe && !get().badgesProblem) return;
    set({ badgesLoading: true, badgesProblem: null });
    try {
      set({ badges: await api.discoveryBadges(universe), badgesLoading: false });
    } catch (value) {
      const failure = value instanceof CommandError ? value : null;
      set({
        badgesLoading: false,
        badgesProblem: {
          message: failure?.message ?? "The badges could not be read.",
          detail: failure ? detailOf(failure.code, failure.action) : undefined,
        },
      });
    }
  },

  /**
   * The private servers this account owns. Nine calls a minute, so it is only
   * asked for when the Servers tab is opened, and never twice for the same place.
   */
  loadPrivates: async (universe, place, force = false) => {
    if (!force && get().privates?.place === place && !get().privatesProblem) return;
    set({ privatesLoading: true, privatesProblem: null });
    try {
      set({
        privates: await api.discoveryPrivateServers(universe, place),
        privatesLoading: false,
      });
    } catch (value) {
      const failure = value instanceof CommandError ? value : null;
      set({
        privatesLoading: false,
        privatesProblem: {
          message: failure?.message ?? "Your private servers could not be read.",
          detail: failure ? detailOf(failure.code, failure.action) : undefined,
        },
      });
    }
  },

  /**
   * What Roblox recommends after this game.
   *
   * The route is empty without a session, so the page only calls it for a signed-in
   * account. A failure here leaves the section out rather than printing an error
   * under a page that is otherwise complete.
   */
  loadSimilar: async (universe) => {
    if (get().similar?.universe === universe) return;
    set({ similarLoading: true, similarProblem: null });
    try {
      set({ similar: await api.discoverySimilar(universe), similarLoading: false });
    } catch (value) {
      const failure = value instanceof CommandError ? value : null;
      set({
        similarLoading: false,
        similarProblem: {
          message: failure?.message ?? "Recommendations could not be read.",
          detail: failure ? detailOf(failure.code, failure.action) : undefined,
        },
      });
    }
  },

  /**
   * The star, read for the signed-in account.
   *
   * Deliberately uncached: the value changes when a person presses it, and a star that
   * persists after it was cleared is the one thing worse than one that is busy.
   */
  loadFavourite: async (universe) => {
    if (get().favourite?.universe === universe) return;
    try {
      const state = await api.discoveryFavourite(universe);
      set({ favourite: { universe: state.universe, starred: state.starred } });
    } catch {
      // Signed out, or the route refused: the page simply draws no star.
      set({ favourite: null });
    }
  },

  /**
   * Flip it. The answer decides the state, and the count on the facts strip moves with
   * it by one: a star that changes while the number does not reads as broken.
   */
  setFavourite: async (universe, starred) => {
    if (get().favouriteBusy) return;
    set({ favouriteBusy: true });
    try {
      const answer = await api.discoveryFavouriteSet(universe, starred);
      set((state) => ({
        favouriteBusy: false,
        favourite: { universe: answer.universe, starred: answer.starred },
        detail:
          state.detail && state.detail.universe === universe && state.detail.favourites != null
            ? {
                ...state.detail,
                favourites: Math.max(
                  0,
                  state.detail.favourites + (answer.starred ? 1 : -1),
                ),
              }
            : state.detail,
      }));
    } catch (value) {
      set({ favouriteBusy: false });
      const failure = value instanceof CommandError ? value : null;
      toast.error(failure?.message ?? "The star did not change.", {
        description: failure ? detailOf(failure.code, failure.action) : undefined,
      });
    }
  },
}));
