import { useEffect, useMemo, useState } from "react";
import { Play, RefreshCw } from "lucide-react";

import { GameTile } from "../components/GameTile";
import { PageFrame } from "../components/PageFrame";
import { cn } from "../lib/cn";
import { ago } from "../lib/format";
import { api } from "../lib/ipc";
import type { GameCard, Played, ShelfRow } from "../lib/types";
import { useReducedMotion } from "../lib/useReducedMotion";
import { useDiscovery } from "../store/discovery";
import { useShell } from "../store/shell";

const genre = (title: string) => title.replace(/^Trending in /, "");

/**
 * Home: the catalogue, composed.
 *
 * Roblox publishes twenty-five shelves that carry games. Drawn as twenty-five equal rows
 * they are a database with a scrollbar: nothing says which row matters, and the page is
 * six thousand pixels of the same tile. So the page is composed instead.
 *
 *   one spotlight    the game Roblox itself puts first, at a size that says so
 *   the machine      up to four recent launches, because resuming is what a client is for
 *   charts           the eight ranked rows, one of them carrying its own numbers
 *   music            the music rows, kept apart rather than buried in the middle
 *   by genre         the seventeen chart pages, each one a row
 *   the map          a sticky index of the genres, wide windows only
 *
 * The genre index is the one pinned thing on the page. A page twenty-five rows long needs
 * a map that stays reachable, and the chip bar it replaces sat on top of the content it
 * was describing.
 *
 * Sponsored tiles are dropped in Rust, not hidden here. This window has no ad slot, and a
 * paid tile sitting in a chart position is the one thing the website does that this app
 * will not.
 */
export function HomeScreen() {
  const shelves = useDiscovery((state) => state.shelves);
  const next = useDiscovery((state) => state.next);
  const loading = useDiscovery((state) => state.loading);
  const problem = useDiscovery((state) => state.problem);
  const note = useDiscovery((state) => state.note);
  const fetched = useDiscovery((state) => state.fetched);
  const cached = useDiscovery((state) => state.cached);
  const load = useDiscovery((state) => state.load);
  const loadMore = useDiscovery((state) => state.loadMore);
  const loadRest = useDiscovery((state) => state.loadRest);
  const streaming = useDiscovery((state) => state.streaming);

  const reduced = useReducedMotion();
  const [active, setActive] = useState<string | null>(null);
  const [recent, setRecent] = useState<Played[] | null>(null);
  const [hero, setHero] = useState<string | null>(null);

  useEffect(() => {
    // Both at mount on purpose: `loadRest` waits for the first page itself, so the first
    // paint is not delayed by the four pages behind it. The genre rows live three pages
    // in, and a Home that stops at five shelves hides half of what Roblox publishes.
    void load();
    void loadRest();
  }, [load, loadRest]);

  // The machine's own launches, not Roblox's. A failure here is silence rather than an
  // error banner: the card is a convenience, and the catalogue works without it.
  useEffect(() => {
    let alive = true;
    void api
      .libraryRecent()
      .then((log) => {
        if (!alive) return;
        // Two accounts opening the same place is one game to resume, not two rows. The
        // log is newest first, so keeping the first sighting keeps the latest launch.
        const seen = new Set<number>();
        const unique = log.entries.filter((entry) => {
          if (seen.has(entry.place)) return false;
          seen.add(entry.place);
          return true;
        });
        setRecent(unique.slice(0, 4));
      })
      .catch(() => {
        if (alive) setRecent([]);
      });
    return () => {
      alive = false;
    };
  }, []);

  /**
   * Which genre is being looked at.
   *
   * The index is anchors, not filters, so an "active" row that nothing writes would be a
   * lie. This observes the band just under the page header and lights the row of the shelf
   * inside it, which is what makes the list read as a map of the page.
   */
  useEffect(() => {
    const rows = [...document.querySelectorAll("[data-shelf]")];
    if (rows.length === 0) return;
    const seen = new Map<string, boolean>();
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          seen.set((entry.target as HTMLElement).dataset.shelf ?? "", entry.isIntersecting);
        }
        const first = rows.find((row) => seen.get((row as HTMLElement).dataset.shelf ?? ""));
        setActive((first as HTMLElement | undefined)?.dataset.shelf ?? null);
      },
      // The band covers the top 45% of the page: a shelf is "the one you are looking at"
      // once its row reaches the upper half, which is where a name is read before a click.
      { rootMargin: "0px 0px -55% 0px", threshold: 0 },
    );
    rows.forEach((row) => observer.observe(row));
    return () => observer.disconnect();
  }, [shelves.length]);

  const { charts, music, genres, extras, lead } = useMemo(() => {
    const byId = (id: string) => shelves.find((shelf) => shelf.id === id);
    const isGenre = (shelf: ShelfRow) => shelf.id.startsWith("trending-in-");
    const isMusic = (shelf: ShelfRow) => shelf.id.includes("music");
    const isExtra = (shelf: ShelfRow) => shelf.id === "learning-and-explore";

    return {
      charts: shelves.filter((shelf) => !isGenre(shelf) && !isMusic(shelf) && !isExtra(shelf)),
      music: shelves.filter(isMusic),
      genres: shelves.filter(isGenre),
      extras: shelves.filter(isExtra),
      // The spotlight is the game Roblox puts first in its first chart. It is an editorial
      // answer already made by the people whose catalogue this is; inventing a second one
      // here would only be a different opinion. The shelf travels with it, because the
      // label under the name has to say where the claim came from.
      lead: (() => {
        const shelf = byId("top-trending") ?? shelves[0];
        const game = shelf?.games[0];
        return game ? { game, shelf: genre(shelf.title) } : null;
      })(),
    };
  }, [shelves]);

  const total = shelves.reduce((sum, shelf) => sum + shelf.games.length, 0);

  // Roblox renders a sixteen by nine image for every game page. The spotlight is the one
  // place with room for it, so it asks once per lead and falls back to the icon.
  const leadUniverse = lead?.game.universe ?? null;
  useEffect(() => {
    if (leadUniverse === null) {
      setHero(null);
      return;
    }
    let alive = true;
    setHero(null);
    void api
      .gameHero(leadUniverse)
      .then((url) => {
        if (alive) setHero(url);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [leadUniverse]);

  const jump = (id: string) => {
    document
      .getElementById(`shelf-${id}`)
      ?.scrollIntoView({ block: "start", behavior: reduced ? "auto" : "smooth" });
  };

  return (
    <PageFrame
      wide
      title="Home"
      aside={
        <button
          type="button"
          onClick={() => void load(true)}
          disabled={loading}
          className="ui flex h-7 items-center gap-1.5 rounded-control border border-white/10 px-2.5 text-[11.5px] text-muted hover:text-body disabled:opacity-40"
        >
          <RefreshCw size={12} strokeWidth={1.7} className={loading ? "animate-spin" : undefined} />
          {loading ? "Reading" : "Refresh"}
        </button>
      }
    >
      {problem ? (
        <div className="mt-4 rounded-card border border-danger/35 bg-danger-fill/10 px-4 py-3">
          <div className="text-[12.5px] text-danger">{problem.message}</div>
          {problem.detail ? (
            <div className="mt-1 text-[11.5px] text-muted">{problem.detail}</div>
          ) : null}
        </div>
      ) : null}

      {note ? <p className="mt-3 text-[11px] text-[var(--dim)]">{note}</p> : null}

      {loading && shelves.length === 0 ? <HomeSkeleton /> : null}

      {shelves.length > 0 ? (
        <div className="grid grid-cols-1 items-start min-[1400px]:grid-cols-[minmax(0,1fr)_236px] min-[1400px]:gap-7">
          <div className="min-w-0">
            {lead ? <Spotlight game={lead.game} from={lead.shelf} art={hero} /> : null}

            {recent && recent.length > 0 ? <KeepPlaying entries={recent} /> : null}

            {/* Below 1400 the index has nowhere to stand, so the genres become a strip
                that jumps instead. Only the rail above is ever pinned. */}
            {genres.length > 0 ? (
              <div className="mt-5 flex flex-wrap gap-1.5 min-[1400px]:hidden">
                {genres.map((shelf) => (
                  <button
                    key={shelf.id}
                    type="button"
                    onClick={() => jump(shelf.id)}
                    className="ui flex h-7 items-center rounded-control border border-white/10 px-2.5 text-[11.5px] text-muted hover:border-white/20 hover:text-body"
                  >
                    {genre(shelf.title)}
                  </button>
                ))}
              </div>
            ) : null}

            {charts.length > 0 ? (
              <Group label="Charts" note="Ranked by Roblox">
                {charts.map((shelf) => (
                  <Shelf
                    key={shelf.id}
                    shelf={shelf}
                    size="lg"
                    // The spotlight already showed this game at three times the size.
                    skip={shelf.id === "top-trending" ? lead?.game.universe : undefined}
                    ranked={shelf.id === "top-playing-now"}
                  />
                ))}
              </Group>
            ) : null}

            {music.length > 0 ? (
              <Group label="Music">
                {music.map((shelf) => (
                  <Shelf key={shelf.id} shelf={shelf} size="md" />
                ))}
              </Group>
            ) : null}

            {genres.length > 0 ? (
              <Group label="By genre">
                {genres.map((shelf) => (
                  <Shelf key={shelf.id} shelf={shelf} size="sm" />
                ))}
              </Group>
            ) : null}

            {extras.length > 0 ? (
              <Group label="Also here">
                {extras.map((shelf) => (
                  <Shelf key={shelf.id} shelf={shelf} size="sm" />
                ))}
              </Group>
            ) : null}

            <div className="mt-7 border-t border-white/6 pt-3 text-[11px] text-muted">
              {shelves.length} shelves, {total} games, read {ago(fetched)}
              {cached ? " from the cache" : ""}. No ads anywhere: a sponsored tile is dropped
              before it reaches this page.
            </div>

            {next ? (
              <button
                type="button"
                onClick={() => void loadMore()}
                disabled={loading || streaming}
                className="ui mt-4 flex h-9 w-full items-center justify-center rounded-control border border-white/10 text-[12px] text-muted hover:border-white/20 hover:text-body disabled:opacity-40"
              >
                {streaming || loading ? "Reading the rest of the catalogue" : "More shelves"}
              </button>
            ) : null}
          </div>

          <GenreIndex
            genres={genres}
            active={active}
            onJump={jump}
            onTop={() => document.querySelector("main .overflow-y-auto")?.scrollTo({ top: 0 })}
          />
        </div>
      ) : null}

      {!loading && shelves.length === 0 && !problem ? (
        <div className="mt-5 rounded-card border border-white/8 bg-panel px-4 py-3 text-[12.5px] text-muted">
          Roblox answered, and the catalogue came back with no shelves that carry games.
        </div>
      ) : null}
    </PageFrame>
  );
}


/**
 * One game, at the size the page has to earn.
 *
 * The backdrop is the game's own icon, blurred. That is the honest way to get a wide band
 * out of a square asset: no stretched screenshot, no invented key art, and every game in
 * the catalogue can fill it.
 */
function Spotlight({
  game,
  from,
  art,
}: {
  game: GameCard;
  from: string;
  art: string | null;
}) {
  const openGame = useShell((state) => state.openGame);
  const prefill = useShell((state) => state.prefill);
  const name = game.name.trim();

  return (
    <section className="spotlight hero-frame relative mt-1 h-[240px] overflow-hidden rounded-[16px] bg-panel">
      {art ? (
        // The game's own page art, at the size Roblox renders it. A square icon stretched
        // across a band is a blur; this is a picture.
        <img src={art} alt="" aria-hidden className="absolute inset-0 h-full w-full object-cover" />
      ) : game.icon ? (
        <img
          src={game.icon}
          alt=""
          aria-hidden
          className="absolute inset-0 h-full w-full scale-125 object-cover blur-[34px] saturate-150 brightness-50"
        />
      ) : null}
      <span aria-hidden className="spotlight-scrim absolute inset-0" />

      <div className="relative flex h-full items-center gap-6 px-7">
        <button
          type="button"
          onClick={() => openGame(game.universe, game.place)}
          title={name ? `Open ${name}` : "Open the game"}
          className="spot-art group/art block h-[150px] w-[150px] shrink-0 overflow-hidden rounded-[13px] shadow-[0_26px_50px_-22px_rgb(0_0_0/0.95)] ring-1 ring-white/15"
        >
          {game.icon ? (
            <img
              src={game.icon}
              alt=""
              className="h-full w-full object-cover transition-transform duration-[520ms] ease-[var(--ease-out)] group-hover/art:scale-[1.06]"
            />
          ) : null}
        </button>

        <div className="min-w-0">
          {/* The editorial line first, the name second, the numbers third: the same order
              a masthead uses, and the only order where a 32 px name is not the first thing
              shouting. */}
          <p className="text-[9.5px] font-semibold tracking-[0.16em] text-[var(--dim)] uppercase">
            #1 in {from}
          </p>

          <h2 className="spot-name mt-2 max-w-[34ch] truncate text-[32px] leading-[1.04] font-semibold tracking-[-0.026em] text-body">
            {name || "Reading the name"}
          </h2>

          <div className="spot-meta mt-3 flex min-w-0 items-center gap-2.5 text-[12px] text-muted">
            <span className="flex shrink-0 items-center gap-1.5 text-body">
              <span
                aria-hidden
                className="h-[5px] w-[5px] rounded-full bg-success shadow-[0_0_9px_rgb(143_217_182/0.65)]"
              />
              <span className="num">{game.players.toLocaleString()} playing</span>
            </span>
            <span aria-hidden className="h-[3px] w-[3px] shrink-0 rounded-full bg-white/20" />
            <span className="shrink-0">{game.price ? `${game.price} Robux` : "Free"}</span>
          </div>

          <div className="mt-5 flex gap-1.5">
            <button
              type="button"
              onClick={() => prefill(String(game.place))}
              className="ui flex h-[32px] items-center gap-1.5 rounded-[7px] bg-gold px-3.5 text-[12.5px] font-semibold text-page shadow-[0_10px_24px_-12px_rgb(231_193_105/0.55)] hover:bg-gold-hover"
            >
              <Play size={13} strokeWidth={2.3} />
              Play
            </button>
            <button
              type="button"
              onClick={() => openGame(game.universe, game.place)}
              className="ui flex h-[32px] items-center rounded-[7px] border border-white/12 px-3.5 text-[12.5px] text-body/90 hover:border-white/22 hover:text-body"
            >
              Game page
            </button>
          </div>
        </div>
      </div>
    </section>
  );
}

/** The last four things this machine started, because resuming is what a client is for. */
function KeepPlaying({ entries }: { entries: Played[] }) {
  const go = useShell((state) => state.go);
  const prefill = useShell((state) => state.prefill);

  return (
    <section className="mt-4 rounded-[12px] border border-white/8 bg-panel/70 px-3.5 pt-2.5 pb-2 shadow-[inset_0_1px_0_rgba(255,255,255,0.04)]">
      <div className="mb-1 flex items-baseline gap-2.5">
        <h2 className="text-[12px] font-semibold text-body">Keep playing</h2>
        <button
          type="button"
          onClick={() => go("library")}
          className="ui ml-auto text-[11px] text-[var(--dim)] hover:text-body"
        >
          Library
        </button>
      </div>

      <div className="grid grid-cols-1 gap-x-4 sm:grid-cols-2">
        {entries.map((entry) => (
          <button
            key={`${entry.at}-${entry.place}`}
            type="button"
            onClick={() => prefill(String(entry.place))}
            title={`Prepare a launch of ${entry.name ?? `place ${entry.place}`}`}
            className="ui flex h-[38px] items-center gap-2.5 rounded-[6px] px-1.5 text-left hover:bg-white/[0.045]"
          >
            <span className="grid h-6 w-6 shrink-0 place-items-center overflow-hidden rounded-[5px] bg-raised ring-1 ring-white/8">
              {entry.icon ? (
                <img src={entry.icon} alt="" className="h-full w-full object-cover" />
              ) : (
                <Play size={10} strokeWidth={2} className="text-[var(--dim)]" />
              )}
            </span>
            <span className="min-w-0 truncate text-[12px] text-body">
              {entry.name ?? `Place ${entry.place}`}
            </span>
            <span className="num ml-auto shrink-0 text-[10.5px] text-[var(--dim)]">
              {ago(entry.at)}
            </span>
          </button>
        ))}
      </div>
    </section>
  );
}

/** One band of shelves, with the name of the band on it. */
function Group({
  label,
  note,
  children,
}: {
  label: string;
  note?: string;
  children: React.ReactNode;
}) {
  return (
    <section className="mt-8">
      <div className="flex items-center gap-3">
        <h2 className="shrink-0 text-[11px] font-semibold tracking-[0.16em] text-muted uppercase">
          {label}
        </h2>
        {note ? <p className="min-w-0 shrink-0 truncate text-[11px] text-[var(--dim)]">{note}</p> : null}
        {/* A rule that runs out rather than a border that runs edge to edge: the group is
            a chapter, not a box. */}
        <span aria-hidden className="h-px min-w-4 flex-1 bg-gradient-to-r from-white/10 to-transparent" />
      </div>
      {children}
    </section>
  );
}

/**
 * Three sizes, one per band.
 *
 * A page of twenty-five rows at one size has no rhythm however good that size is. The
 * charts are the page's subject, so they get the largest card; the music rows are a
 * diversion and get the middle one; the seventeen genre rows are a directory and get the
 * smallest, which is also the only way all seventeen are reachable without a long scroll.
 */
const TILE: Record<"lg" | "md" | "sm", string> = {
  lg: "w-[190px]",
  md: "w-[168px]",
  sm: "w-[150px]",
};

function Shelf({
  shelf,
  skip,
  ranked,
  size = "md",
}: {
  shelf: ShelfRow;
  skip?: number;
  ranked?: boolean;
  size?: "lg" | "md" | "sm";
}) {
  const games = skip ? shelf.games.filter((game) => game.universe !== skip) : shelf.games;
  if (games.length === 0) return null;

  return (
    <section
      id={`shelf-${shelf.id}`}
      data-shelf={shelf.id}
      className="mt-[22px] scroll-mt-1.5"
    >
      <div className="flex items-baseline gap-2.5">
        <h3 className="shrink-0 text-[13px] font-semibold text-body">{genre(shelf.title)}</h3>
        {shelf.info ? (
          <span className="min-w-0 truncate text-[11px] text-[var(--dim)]" title={shelf.info}>
            {shelf.info}
          </span>
        ) : null}
      </div>

      <div className="mt-2 flex gap-2.5 overflow-x-auto pb-0.5 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
        {games.map((game, index) => (
          <GameTile
            key={`${shelf.id}-${game.universe}`}
            game={game}
            rank={ranked ? index + 1 : undefined}
            className={`${TILE[size]} shrink-0`}
          />
        ))}
      </div>
    </section>
  );
}

/**
 * The map.
 *
 * Wide windows only: below 1400 the content column is too narrow to give a third of itself
 * to an index, and the strip above the charts does the same job in one line. It is the one
 * element on this page allowed to pin, and it says so with `data-pin` so the layout check
 * can tell a deliberate pin from a leftover.
 */
function GenreIndex({
  genres,
  active,
  onJump,
  onTop,
}: {
  genres: ShelfRow[];
  active: string | null;
  onJump: (id: string) => void;
  onTop: () => void;
}) {
  if (genres.length === 0) return null;

  return (
    <aside data-pin="genres" className="sticky top-0 hidden pt-1.5 min-[1400px]:block">
      <div className="mb-2 flex items-baseline justify-between">
        <h2 className="text-[11px] font-semibold tracking-[0.16em] text-muted uppercase">
          By genre
        </h2>
        <span className="text-[9.5px] tracking-[0.1em] text-[var(--dim)] uppercase">players</span>
      </div>

      <button
        type="button"
        onClick={onTop}
        aria-current={active === null ? "true" : undefined}
        className={cn(
          "ui relative flex h-[25px] w-full items-center rounded-[5px] px-2 text-left text-[11.5px]",
          // At the top of the page nothing below is being looked at, so the row that means
          // "the whole page" is the one that is lit.
          active === null ? "text-body" : "text-muted hover:bg-white/[0.04] hover:text-body",
        )}
      >
        {active === null ? (
          <span
            aria-hidden
            className="absolute top-1.5 bottom-1.5 left-0 w-[2px] rounded-full bg-gold"
          />
        ) : null}
        Everything
      </button>

      {genres.map((shelf) => {
        const playing = shelf.games.reduce((sum, game) => sum + game.players, 0);
        const on = active === shelf.id;
        return (
          <button
            key={shelf.id}
            type="button"
            onClick={() => onJump(shelf.id)}
            aria-current={on ? "true" : undefined}
            className={cn(
              "ui relative flex h-[25px] w-full items-center rounded-[5px] px-2 text-left text-[11.5px]",
              on ? "text-body" : "text-muted hover:bg-white/[0.04] hover:text-body",
            )}
          >
            {on ? (
              <span
                aria-hidden
                className="absolute top-1.5 bottom-1.5 left-0 w-[2px] rounded-full bg-gold"
              />
            ) : null}
            <span className="truncate">{genre(shelf.title)}</span>
            <span className="num ml-auto pl-2 text-[10.5px] text-[var(--dim)]">
              {compact(playing)}
            </span>
          </button>
        );
      })}
    </aside>
  );
}

/** 173,889 is read as 174k. The exact number is on the tile that carries it. */
function compact(value: number): string {
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(value >= 10_000_000 ? 0 : 1)}M`;
  if (value >= 1_000) return `${(value / 1_000).toFixed(value >= 10_000 ? 0 : 1)}k`;
  return String(value);
}

/** Three bands and a spotlight, at the sizes the real ones use, so the page does not jump. */
function HomeSkeleton() {
  return (
    <div aria-hidden>
      <div className="mt-1 flex h-[214px] items-center gap-[22px] rounded-[14px] border border-white/8 bg-panel/60 px-[26px]">
        <div className="h-[150px] w-[150px] shrink-0 rounded-[12px] bg-white/5" />
        <div className="min-w-0 flex-1">
          <div className="h-7 w-1/2 rounded bg-white/6" />
          <div className="mt-4 h-3 w-1/3 rounded bg-white/5" />
          <div className="mt-5 h-[30px] w-[110px] rounded-control bg-white/5" />
        </div>
      </div>

      {[0, 1, 2].map((band) => (
        <div key={band} className="mt-8">
          <div className="h-3 w-24 rounded bg-white/6" />
          <div className="mt-4 flex gap-2.5 overflow-hidden">
            {Array.from({ length: 6 }).map((_, index) => (
              <div key={index} className="w-[158px] shrink-0">
                <div className="aspect-square rounded-[8px] bg-white/5" />
                <div className="mt-2 h-2.5 w-4/5 rounded bg-white/5" />
                <div className="mt-1.5 h-2 w-2/5 rounded bg-white/5" />
              </div>
            ))}
          </div>
        </div>
      ))}
    </div>
  );
}
