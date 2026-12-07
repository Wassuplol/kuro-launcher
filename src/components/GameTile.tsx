import { Play } from "lucide-react";

import { cn } from "../lib/cn";
import type { GameCard } from "../lib/types";
import { useShell } from "../store/shell";

/**
 * One game in a grid: the icon, the name, who is playing.
 *
 * Three facts, one click. Roblox's own tile is the same three, which is the density bar
 * this row is measured against; a bigger card with more chrome would read as a landing
 * page rather than a shelf.
 *
 * The body opens the game page, the way roblox.com does. The pill in the corner hands the
 * place straight to the Launch page, so a launch is still one click for anyone who already
 * knows what they want, and neither action spawns a client.
 *
 * `rank` is for the one shelf where a position is the point. A chart is a ranking, and a
 * row of identical squares does not say so; a number on the art does, and it is the only
 * place on this page where the art is covered.
 */
export function GameTile({
  game,
  className,
  rank,
}: {
  game: GameCard;
  className?: string;
  rank?: number;
}) {
  const prefill = useShell((state) => state.prefill);
  const openGame = useShell((state) => state.openGame);
  const name = game.name.trim();

  return (
    <div className={cn("group relative", className)}>
      <button
        type="button"
        onClick={() => openGame(game.universe, game.place)}
        title={name ? `Open ${name}` : "Open the game"}
        className="block w-full text-left"
      >
        <span className="relative block aspect-square overflow-hidden rounded-[8px] bg-raised ring-1 ring-white/8 transition-[transform,box-shadow] duration-200 ease-[var(--ease-kuro)] group-hover:-translate-y-0.5 group-hover:ring-gold/40">
          {game.icon ? (
            <img
              src={game.icon}
              alt=""
              loading="lazy"
              decoding="async"
              className="h-full w-full object-cover"
            />
          ) : null}

          {rank ? (
            <>
              <span
                aria-hidden
                className="pointer-events-none absolute inset-0 bg-gradient-to-t from-[#080A0E]/78 via-transparent to-transparent"
              />
              <span className="num absolute bottom-1 left-2 z-[2] text-[32px] leading-none font-semibold tracking-[-0.05em] text-white/90 [text-shadow:0_2px_12px_rgba(0,0,0,0.95)]">
                {rank}
              </span>
            </>
          ) : null}
        </span>

        <span className="mt-[7px] flex items-baseline gap-1.5">
          <span className="min-w-0 truncate text-[12px] leading-[1.35] text-body group-hover:text-gold">
            {name || "Reading the name"}
          </span>
          {/* Paid access, said on the tile: meeting a paywall in the Roblox client because
              the launcher did not mention it is the thing this prevents. */}
          {game.price ? (
            <span
              className="num shrink-0 rounded-[3px] bg-gold/15 px-1 text-[10px] leading-[1.5] text-gold"
              title={`Paid access: ${game.price} Robux`}
            >
              R$ {game.price}
            </span>
          ) : null}
        </span>

        <span className="mt-px flex items-center gap-1.5 text-[10.5px] text-[var(--dim)]">
          <span
            aria-hidden
            className={cn(
              "h-[3px] w-[3px] rounded-full",
              game.players > 0 ? "bg-success/75" : "bg-white/20",
            )}
          />
          <span className="num truncate">
            {game.players > 0 ? `${game.players.toLocaleString()} playing` : "nobody playing"}
          </span>
        </span>
      </button>

      {/* Hover and focus only: a grid of permanent play buttons would compete with the
          tiles it is drawn on, and this is one click for people who want it. */}
      <button
        type="button"
        onClick={() => prefill(String(game.place))}
        title={name ? `Prepare a launch of ${name}` : "Prepare a launch"}
        className="ui absolute top-1.5 right-1.5 z-[3] flex h-6 w-6 items-center justify-center rounded-[5px] bg-page/85 text-body opacity-0 ring-1 ring-white/[0.14] transition-opacity group-hover:opacity-100 focus-visible:opacity-100 hover:bg-gold hover:text-page"
      >
        <Play size={12} strokeWidth={2.2} />
      </button>
    </div>
  );
}

/** A grid of tiles that never leaves a hole: fixed minimum, fluid above it. */
export function TileGrid({ children }: { children: React.ReactNode }) {
  return (
    <div className="grid grid-cols-[repeat(auto-fill,minmax(158px,1fr))] gap-x-3 gap-y-4">
      {children}
    </div>
  );
}
