import { useEffect, useState } from "react";
import { ArrowLeft, ExternalLink, Play } from "lucide-react";

import { PageFrame } from "../components/PageFrame";
import { cn } from "../lib/cn";
import { ago } from "../lib/format";
import { api } from "../lib/ipc";
import { useDiscovery } from "../store/discovery";
import { useShell } from "../store/shell";

/**
 * One game: what it is, then the servers it is actually running.
 *
 * The server list is the most expensive call on Roblox's whole surface at three a minute,
 * so it is behind a tab and never fetched on mount. A server row hands the launch page a
 * `roblox://…&gameInstanceId=` string, which is the only way to land in the exact server
 * anybody picked.
 */
export function GameScreen() {
  const target = useShell((state) => state.game);
  const go = useShell((state) => state.go);
  const prefill = useShell((state) => state.prefill);

  const detail = useDiscovery((state) => state.detail);
  const loading = useDiscovery((state) => state.detailLoading);
  const problem = useDiscovery((state) => state.detailProblem);
  const loadGame = useDiscovery((state) => state.loadGame);

  const servers = useDiscovery((state) => state.servers);
  const serversLoading = useDiscovery((state) => state.serversLoading);
  const serversProblem = useDiscovery((state) => state.serversProblem);
  const loadServers = useDiscovery((state) => state.loadServers);

  const [tab, setTab] = useState<"about" | "servers">("about");
  const [art, setArt] = useState<string | null>(null);

  useEffect(() => {
    if (target) void loadGame(target.universe);
  }, [target, loadGame]);

  useEffect(() => {
    setTab("about");
  }, [target]);

  // Roblox's own sixteen by nine art for this place. The page has room for a banner, so it
  // gets one; a game with no rendered art keeps the icon band.
  useEffect(() => {
    if (!target) return;
    let alive = true;
    setArt(null);
    void api
      .gameHero(target.universe)
      .then((url) => {
        if (alive) setArt(url);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [target]);

  if (!target) {
    return (
      <PageFrame title="Game" subtitle="Nothing is open">
        <div className="mt-5 rounded-card border border-white/8 bg-panel px-4 py-6 text-center">
          <div className="text-[13px] text-body">Pick a game first</div>
          <div className="mt-1 text-[11.5px] text-muted">
            A game page is opened from a tile on Home or in Search.
          </div>
          <button
            type="button"
            onClick={() => go("home")}
            className="ui mt-3 h-8 rounded-control bg-gold px-3 text-[11.5px] font-semibold text-page hover:bg-gold-hover"
          >
            Back to Home
          </button>
        </div>
      </PageFrame>
    );
  }

  const name = detail?.name ?? "Reading the game";
  const total = detail ? detail.upVotes + detail.downVotes : 0;
  const ratio = detail && total > 0 ? Math.round((detail.upVotes / total) * 100) : null;

  return (
    <PageFrame
      wide
      title="Game"
      subtitle={detail ? `by ${detail.creator || "an unknown creator"}` : "Reading it from Roblox."}
      aside={
        <button
          type="button"
          onClick={() => go("home")}
          className="ui flex h-7 items-center gap-1.5 rounded-control px-2 text-[11.5px] text-[var(--dim)] hover:bg-white/5 hover:text-body"
        >
          <ArrowLeft size={12} strokeWidth={1.8} />
          Home
        </button>
      }
    >
      {problem ? (
        <div className="mt-4 rounded-card border border-danger/35 bg-danger-fill/10 px-4 py-3">
          <div className="text-[12.5px] text-danger">{problem.message}</div>
          {problem.detail ? <div className="mt-1 text-[11.5px] text-muted">{problem.detail}</div> : null}
        </div>
      ) : null}

      <section className="hero-frame relative mt-1 overflow-hidden rounded-[16px] bg-panel">
        {art ? (
          <img src={art} alt="" aria-hidden className="absolute inset-0 h-full w-full object-cover" />
        ) : detail?.icon ? (
          <img
            src={detail.icon}
            alt=""
            aria-hidden
            className="absolute inset-0 h-full w-full scale-125 object-cover blur-[36px] saturate-150 brightness-50"
          />
        ) : null}
        <span aria-hidden className="game-scrim absolute inset-0" />

        <div className="relative flex min-h-[300px] flex-wrap items-end gap-6 p-7">
          <div className="h-[132px] w-[132px] shrink-0 overflow-hidden rounded-[13px] shadow-[0_26px_50px_-22px_rgb(0_0_0/0.95)] ring-1 ring-white/15">
            {detail?.icon ? (
              <img src={detail.icon} alt="" className="h-full w-full object-cover" />
            ) : null}
          </div>

          <div className="min-w-[260px] flex-1 pb-1">
            <h2 className="text-[34px] leading-[1.03] font-semibold tracking-[-0.028em] text-body">
              {name}
            </h2>

            <p className="mt-2.5 flex flex-wrap items-center gap-2 text-[12.5px] text-muted">
              <span>by {detail?.creator || "an unknown creator"}</span>
              <span aria-hidden className="h-[3px] w-[3px] rounded-full bg-white/20" />
              {/* A paid game says so before the Play button, not after the client opens. */}
              <span className={detail?.price ? "text-gold" : undefined}>
                {detail == null ? "…" : detail.price ? `${detail.price} Robux to play` : "Free"}
              </span>
              {detail?.genre && detail.genre.trim().toLowerCase() !== "all" ? (
                <>
                  <span aria-hidden className="h-[3px] w-[3px] rounded-full bg-white/20" />
                  <span>{detail.genre}</span>
                </>
              ) : null}
            </p>

            <div className="mt-5 flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                onClick={() => prefill(String(target.place))}
                className="ui flex h-[32px] items-center gap-1.5 rounded-[7px] bg-gold px-3.5 text-[12.5px] font-semibold text-page shadow-[0_10px_24px_-12px_rgb(231_193_105/0.55)] hover:bg-gold-hover"
              >
                <Play size={13} strokeWidth={2.3} />
                Play
              </button>
              <button
                type="button"
                onClick={() => void api.openSite(`https://www.roblox.com/games/${target.place}`)}
                className="ui flex h-[32px] items-center gap-1.5 rounded-[7px] border border-white/12 px-3.5 text-[12.5px] text-body/90 hover:border-white/22 hover:text-body"
              >
                <ExternalLink size={12} strokeWidth={1.8} />
                Open on roblox.com
              </button>
              {loading ? (
                <span className="ml-1 text-[11px] text-[var(--dim)]">Reading</span>
              ) : null}
            </div>
          </div>
        </div>
      </section>

      <dl className="mt-6 flex flex-wrap border-t border-white/6 pt-3.5">
        <Fact label="Playing" value={detail ? detail.players.toLocaleString() : "…"} />
        <Fact label="Visits" value={detail ? detail.visits.toLocaleString() : "…"} />
        <Fact
          label="Rating"
          value={ratio === null ? (detail ? "no votes" : "…") : `${ratio}%`}
          note={ratio === null ? undefined : `of ${total.toLocaleString()}`}
        />
        <Fact label="Per server" value={detail ? String(detail.maxPlayers) : "…"} />
      </dl>

      <div className="mt-6 flex gap-6 border-b border-white/6">
        {(
          [
            ["about", "About"],
            ["servers", "Servers"],
          ] as const
        ).map(([value, label]) => (
          <button
            key={value}
            type="button"
            onClick={() => {
              setTab(value);
              if (value === "servers") {
                void loadServers(detail?.place ?? target.place);
              }
            }}
            aria-pressed={tab === value}
            className={cn(
              "ui -mb-px border-b-[1.5px] pb-2 text-[12.5px]",
              tab === value
                ? "border-gold text-body"
                : "border-transparent text-muted hover:text-body",
            )}
          >
            {label}
          </button>
        ))}
      </div>

      {tab === "about" ? (
        <section className="mt-4 max-w-[74ch]">
          <p className="whitespace-pre-line text-[12.5px] leading-[1.62] text-body/90">
            {detail?.description?.trim() || "This game has no description."}
          </p>
          <div className="mt-3.5 flex flex-wrap gap-x-4 gap-y-1 text-[11px] text-[var(--dim)]">
            {detail?.updated ? <span>updated {detail.updated.slice(0, 10)}</span> : null}
            {detail ? <span>{ago(detail.fetched)}</span> : null}
          </div>
        </section>
      ) : null}

      {tab === "servers" ? (
        <section className="mt-4 overflow-hidden rounded-[12px] border border-white/8 bg-panel/70">
          <div className="flex items-baseline justify-between gap-3 border-b border-white/6 px-3.5 py-2.5">
            <span className="text-[11px] text-muted">
              Public servers, lowest ping first. Roblox allows three of these a minute, so
              this is asked for once and kept for two.
            </span>
            <button
              type="button"
              onClick={() => void loadServers(detail?.place ?? target.place, true)}
              disabled={serversLoading}
              className="ui h-6 shrink-0 rounded-control border border-white/10 px-2 text-[11px] text-muted hover:text-body disabled:opacity-40"
            >
              {serversLoading ? "Reading" : "Ask again"}
            </button>
          </div>

          {serversProblem ? (
            <div className="px-3.5 py-3 text-[12px] text-danger">{serversProblem.message}</div>
          ) : null}

          {servers?.list.map((server) => (
            <div
              key={server.id}
              className="flex items-center justify-between gap-3 border-b border-white/6 px-3.5 py-2.5 last:border-b-0"
            >
              <div className="min-w-0">
                <div className="num text-[12.5px] text-body">
                  {server.playing}/{server.maxPlayers} players
                </div>
                <div className="text-[11px] text-muted">
                  {server.ping > 0 ? `${server.ping} ms` : "ping unknown"}
                  {server.fps > 0 ? ` · ${Math.round(server.fps)} fps` : ""}
                </div>
              </div>
              <button
                type="button"
                onClick={() =>
                  prefill(
                    `roblox://placeId=${detail?.place ?? target.place}&gameInstanceId=${server.id}`,
                  )
                }
                className="ui h-7 shrink-0 rounded-control border border-gold/40 bg-gold/10 px-2.5 text-[11.5px] text-gold hover:bg-gold/15"
              >
                Play here
              </button>
            </div>
          ))}

          {servers && servers.list.length === 0 && !serversProblem ? (
            <div className="px-3.5 py-3 text-[12px] text-muted">
              Roblox lists no public servers for this place right now. A game can hide them.
            </div>
          ) : null}

          {!servers && !serversProblem ? (
            <div className="px-3.5 py-3 text-[12px] text-muted">Reading the list.</div>
          ) : null}
        </section>
      ) : null}
    </PageFrame>
  );
}

function Fact({ label, value, note }: { label: string; value: string; note?: string }) {
  return (
    <div className="border-l border-white/6 px-6 first:border-l-0 first:pl-0">
      <dt className="text-[9.5px] font-semibold tracking-[0.14em] text-[var(--dim)] uppercase">
        {label}
      </dt>
      <dd className="num mt-0.5 text-[14px] font-medium text-body">
        {value}
        {note ? <span className="ml-1.5 text-[11px] font-normal text-[var(--dim)]">{note}</span> : null}
      </dd>
    </div>
  );
}
