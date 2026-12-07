import { useEffect, useRef, useState } from "react";
import { RefreshCw } from "lucide-react";

import { GameTile } from "../components/GameTile";
import { PageFrame } from "../components/PageFrame";
import { cn } from "../lib/cn";
import { ago } from "../lib/format";
import { useReducedMotion } from "../lib/useReducedMotion";
import { useDiscovery } from "../store/discovery";

/**
 * Home: the shelf stack.
 *
 * Roblox's own catalogue, page for page: the charts it puts on its chart pages, the genre
 * rows, the paid row, the music rows. Every card already carries its name, its player
 * count and its icon in the same call, so this page paints in one beat instead of the two
 * the old feed needed.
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
  const top = useRef<HTMLDivElement>(null);
  const [active, setActive] = useState<string | null>(null);

  useEffect(() => {
    // Both at mount on purpose: `loadRest` waits for the first page itself, so the first
    // paint is not delayed by the four pages behind it. The genre rows live three pages
    // in, and a Home that stops at five shelves hides half of what Roblox publishes.
    void load();
    void loadRest();
  }, [load, loadRest]);

  /**
   * Which shelf is being looked at.
   *
   * The chips are anchors, not filters, so an "active" chip that nothing writes would be a
   * lie. This observes the band just under the page header and lights the chip of the
   * shelf inside it, which is what makes the row read as a map of the page.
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

  const genres = shelves.filter((shelf) => shelf.id.startsWith("trending-in-"));
  const total = shelves.reduce((sum, shelf) => sum + shelf.games.length, 0);

  const jump = (id: string) => {
    document
      .getElementById(`shelf-${id}`)
      ?.scrollIntoView({ block: "start", behavior: reduced ? "auto" : "smooth" });
  };

  return (
    <PageFrame
      wide
      title="Home"
      subtitle="Roblox's own catalogue: the charts, the genre rows and the paid row, read without a session. Picking a game prepares a launch; nothing starts until you say so."
      aside={
        <button
          type="button"
          onClick={() => {
            void load(true);
            top.current?.scrollIntoView({ block: "start" });
          }}
          disabled={loading}
          className="ui flex h-8 items-center gap-1.5 rounded-control border border-white/10 px-2.5 text-[11.5px] text-muted hover:text-body disabled:opacity-40"
        >
          <RefreshCw size={13} strokeWidth={1.6} className={loading ? "animate-spin" : undefined} />
          {loading ? "Reading" : "Refresh"}
        </button>
      }
    >
      {problem ? (
        <div className="mt-5 rounded-card border border-danger/35 bg-danger-fill/10 px-4 py-3">
          <div className="text-[12.5px] text-danger">{problem.message}</div>
          {problem.detail ? (
            <div className="mt-1 text-[11.5px] text-muted">{problem.detail}</div>
          ) : null}
        </div>
      ) : null}

      {loading && shelves.length === 0 ? <ShelfSkeleton /> : null}

      {genres.length > 0 ? (
        // The one pinned thing on a page: twenty-five rows and a genre row three screens
        // down means a map you cannot reach is not a map. Solid, with a hairline, so it is
        // a surface rather than a second glass panel.
        <div
          data-pin="rail"
          className="sticky top-0 z-10 -mx-8 flex flex-wrap gap-1.5 border-b border-white/8 bg-page/95 px-8 py-2.5"
        >
          {genres.map((shelf) => (
            <button
              key={shelf.id}
              type="button"
              onClick={() => jump(shelf.id)}
              aria-current={active === shelf.id ? "true" : undefined}
              className={cn(
                "ui flex h-7 items-center rounded-control border px-2.5 text-[11.5px]",
                active === shelf.id
                  ? "border-gold/45 bg-gold/10 text-body"
                  : "border-white/10 text-muted hover:border-white/20 hover:text-body",
              )}
            >
              {shelf.title.replace(/^Trending in /, "")}
            </button>
          ))}
        </div>
      ) : null}

      {note ? <p className="mt-3 text-[11px] text-[var(--dim)]">{note}</p> : null}

      <div ref={top}>
        {shelves.map((shelf) => (
          <section
            key={shelf.id}
            id={`shelf-${shelf.id}`}
            data-shelf={shelf.id}
            className="mt-7 scroll-mt-4 first:mt-6"
          >
            <div className="flex items-baseline gap-3">
              <h2 className="shrink-0 text-[13px] font-semibold text-body">{shelf.title}</h2>
              {shelf.info ? (
                <span className="min-w-0 truncate text-[11px] text-[var(--dim)]" title={shelf.info}>
                  {shelf.info}
                </span>
              ) : null}
            </div>

            <div className="mt-2.5 flex gap-3 overflow-x-auto pb-1">
              {shelf.games.map((game) => (
                <GameTile
                  key={`${shelf.id}-${game.universe}`}
                  game={game}
                  className={cn("w-[clamp(146px,14vw,192px)] shrink-0")}
                />
              ))}
            </div>
          </section>
        ))}
      </div>

      {next ? (
        <button
          type="button"
          onClick={() => void loadMore()}
          disabled={loading || streaming}
          className="ui mt-8 flex h-9 w-full items-center justify-center rounded-control border border-white/10 text-[12px] text-muted hover:border-white/20 hover:text-body disabled:opacity-40"
        >
          {streaming || loading ? "Reading the rest of the catalogue" : "More shelves"}
        </button>
      ) : null}

      {shelves.length > 0 ? (
        <div className="mt-6 border-t border-white/6 pt-3 text-[11px] text-muted">
          {shelves.length} shelves, {total} games, read {ago(fetched)}
          {cached ? " from the cache" : ""}. The catalogue allows a hundred and twenty calls a
          minute, and the whole of it costs five.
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

/** Three rows of tiles, at the size the real ones use, so the page does not jump. */
function ShelfSkeleton() {
  return (
    <div className="mt-6" aria-hidden>
      {[0, 1, 2].map((row) => (
        <div key={row} className="mt-6 first:mt-0">
          <div className="h-3 w-36 rounded bg-white/6" />
          <div className="mt-3 flex gap-3 overflow-hidden">
            {Array.from({ length: 8 }).map((_, index) => (
              <div key={index} className="w-[clamp(146px,14vw,192px)] shrink-0">
                <div className="aspect-square rounded-[6px] bg-white/5" />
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
