import { Play } from "lucide-react";

import { cn } from "../lib/cn";
import type { GameCard } from "../lib/types";
import { useShell } from "../store/shell";

/**
 * One game in a grid: the icon, the name, who is playing.
 *
 * Three facts, one click. Roblox's own tile is the same three, which is the density bar
 * this card is measured against; a bigger card with more chrome would read as a landing
 * page rather than a shelf.
 *
 * The body opens the game page, the way roblox.com does. The pill in the corner hands the
 * place straight to the Launch page, so a launch is still one click for anyone who already
 * knows what they want, and neither action spawns a client.
 *
 * `rank` is for the one shelf where a position is the point. A chart is a ranking, and a
 * row of identical squares does not say so; a number on the art does.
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
  const live = game.players > 0;

  return (
    <div className={cn("group relative", className)}>
      <button
        type="button"
        onClick={() => openGame(game.universe, game.place)}
        title={name ? `Open ${name}` : "Open the game"}
        className="block w-full text-left"
      >
        {/* The art is the only thing that moves: a hair of lift on the frame, a slow push
            on the picture itself, and the ring warms. That is the whole hover state, and
            it is enough to say the tile is a door. */}
        <span className="relative block aspect-square overflow-hidden rounded-[9px] bg-raised shadow-[inset_0_1px_0_rgb(255_255_255/0.07),inset_0_0_0_1px_rgb(255_255_255/0.06)] transition-[transform,box-shadow] duration-300 ease-[var(--ease-kuro)] group-hover:-translate-y-[3px] group-hover:shadow-[0_20px_36px_-22px_rgb(0_0_0/0.95),inset_0_0_0_1px_rgb(231_193_105/0.45)]">
          {game.icon ? (
            <img
              src={game.icon}
              alt=""
              loading="lazy"
              decoding="async"
              className="h-full w-full object-cover transition-transform duration-[520ms] ease-[var(--ease-out)] group-hover:scale-[1.05]"
            />
          ) : null}

          {rank ? (
            <>
              <span
                aria-hidden
                className="pointer-events-none absolute inset-0 bg-gradient-to-t from-[#080A0E]/85 via-transparent to-transparent"
              />
              <span className="num absolute bottom-1 left-2 z-[2] text-[32px] leading-none font-semibold tracking-[-0.05em] text-white/92 [text-shadow:0_2px_14px_rgb(0_0_0/0.95)]">
                {rank}
              </span>
            </>
          ) : null}
        </span>

        <span className="mt-[9px] flex items-baseline gap-1.5">
          <span className="min-w-0 truncate text-[12.5px] leading-[1.35] font-medium text-body transition-colors duration-150 group-hover:text-gold">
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

        <span className="mt-[3px] flex items-center gap-1.5 text-[10.5px] text-[var(--dim)]">
          <span
            aria-hidden
            className={cn(
              "h-[3px] w-[3px] shrink-0 rounded-full",
              live ? "bg-success/80 shadow-[0_0_6px_rgb(143_217_182/0.55)]" : "bg-white/20",
            )}
          />
          <span className="num truncate">
            {live ? `${game.players.toLocaleString()} playing` : "nobody playing"}
          </span>
        </span>
      </button>

      {/* Hover and focus only: a grid of permanent play buttons would compete with the
          tiles it is drawn on, and this is one click for people who want it. */}
      <button
        type="button"
        onClick={() => prefill(String(game.place))}
        title={name ? `Prepare a launch of ${name}` : "Prepare a launch"}
        className="ui absolute top-2 right-2 z-[3] flex h-[26px] w-[26px] translate-y-[-2px] items-center justify-center rounded-full bg-page/80 text-body opacity-0 ring-1 ring-white/15 backdrop-blur-[3px] transition-[opacity,transform,background-color,color] duration-200 group-hover:translate-y-0 group-hover:opacity-100 focus-visible:opacity-100 hover:bg-gold hover:text-page"
      >
        <Play size={11} strokeWidth={2.4} className="translate-x-[1px]" />
      </button>
    </div>
  );
}

/** A grid of tiles that never leaves a hole: fixed minimum, fluid above it. */
export function TileGrid({ children }: { children: React.ReactNode }) {
  return (
    <div className="grid grid-cols-[repeat(auto-fill,minmax(158px,1fr))] gap-x-3.5 gap-y-5">
      {children}
    </div>
  );
}
