import { ArrowLeft, ExternalLink, Play } from "lucide-react";
import { useEffect, useState } from "react";

import { PageFrame } from "../components/PageFrame";
import { cn } from "../lib/cn";
import { api, CommandError, detailOf } from "../lib/ipc";
import type { Profile } from "../lib/types";
import { useShell } from "../store/shell";

/**
 * One account's page.
 *
 * Almost all of this is public: the description, the join date, the three counts, the
 * groups with the role that account holds in each, and the places they published. Only
 * earned badges need a signed-in account, and the page says so instead of pretending the
 * list is empty.
 *
 * The figure is the same avatar Roblox renders for the stage, standing on the same pad,
 * so a name anywhere in the app leads to a page that reads like the app.
 */

const MONTHS = [
  "January",
  "February",
  "March",
  "April",
  "May",
  "June",
  "July",
  "August",
  "September",
  "October",
  "November",
  "December",
];

/** "2018-07-02T12:13:49.157Z" becomes "July 2018". A profile says when, not to the ms. */
function joined(iso: string): string {
  const match = /^(\d{4})-(\d{2})-(\d{2})/.exec(iso ?? "");
  if (!match) return "an unknown date";
  // Both groups are proven present by the pattern; the compiler cannot see that, so the
  // defaults are what keeps the page reading when a date is malformed instead of throwing.
  const year = match[1] ?? "";
  const month = Number(match[2] ?? "0") - 1;
  return MONTHS[month] ? `${MONTHS[month]} ${year}` : year || "an unknown date";
}

function count(value: number): string {
  return new Intl.NumberFormat("en").format(value);
}

export function UserScreen() {
  const id = useShell((state) => state.user);
  const go = useShell((state) => state.go);
  const prefill = useShell((state) => state.prefill);
  const openGame = useShell((state) => state.openGame);

  const [profile, setProfile] = useState<Profile | null>(null);
  const [loading, setLoading] = useState(false);
  const [problem, setProblem] = useState<{ message: string; detail?: string } | null>(null);

  useEffect(() => {
    if (id === null) {
      setProfile(null);
      return;
    }
    let alive = true;
    setLoading(true);
    setProblem(null);
    void api
      .userProfile(id)
      .then((next) => {
        if (alive) setProfile(next);
      })
      .catch((value) => {
        if (!alive) return;
        const failure = value instanceof CommandError ? value : null;
        setProblem({
          message: failure?.message ?? "That profile could not be read.",
          detail: failure ? detailOf(failure.code, failure.action) : undefined,
        });
      })
      .finally(() => {
        if (alive) setLoading(false);
      });
    return () => {
      alive = false;
    };
  }, [id]);

  if (id === null) {
    return (
      <PageFrame title="Profile" subtitle="Nothing is open.">
        <div className="mt-5 rounded-card border border-white/8 bg-panel px-4 py-6 text-center">
          <div className="text-[13px] text-body">Pick a name first</div>
          <div className="mt-1 text-[11.5px] text-muted">
            A profile is opened from a person in Search, a friend, or a game's creator.
          </div>
          <button
            type="button"
            onClick={() => go("search")}
            className="ui mt-3 h-8 rounded-control bg-gold px-3 text-[11.5px] font-semibold text-page hover:bg-gold-hover"
          >
            Go to Search
          </button>
        </div>
      </PageFrame>
    );
  }

  const inGame = profile?.presence.kind === 2 && profile.presence.place;
  const name = profile ? profile.display || profile.name : "Reading the profile";

  return (
    <PageFrame
      wide
      title={name}
      subtitle={
        profile
          ? `@${profile.name} · joined ${joined(profile.created)}${profile.verified ? " · verified" : ""}`
          : "Reading it from Roblox."
      }
      aside={
        <div className="flex items-center gap-2">
          {inGame ? (
            <button
              type="button"
              onClick={() =>
                prefill(
                  profile.presence.server
                    ? `roblox://placeId=${profile.presence.place}&gameInstanceId=${profile.presence.server}`
                    : String(profile.presence.place),
                )
              }
              className="ui flex h-8 items-center gap-1.5 rounded-control bg-gold px-3 text-[11.5px] font-semibold text-page hover:bg-gold-hover"
            >
              <Play size={12} strokeWidth={2} />
              Join
            </button>
          ) : null}
          <button
            type="button"
            onClick={() => void api.openSite(`https://www.roblox.com/users/${id}/profile`)}
            className="ui flex h-8 items-center gap-1.5 rounded-control border border-white/10 px-2.5 text-[11.5px] text-muted hover:text-body"
          >
            On roblox.com
            <ExternalLink size={12} strokeWidth={1.6} />
          </button>
          <button
            type="button"
            onClick={() => go("search")}
            className="ui flex h-8 items-center gap-1.5 rounded-control border border-white/10 px-2.5 text-[11.5px] text-muted hover:text-body"
          >
            <ArrowLeft size={13} strokeWidth={1.6} />
            Search
          </button>
        </div>
      }
    >
      {problem ? (
        <div className="mt-5 rounded-card border border-danger/35 bg-danger-fill/10 px-4 py-3">
          <div className="text-[12.5px] text-danger">{problem.message}</div>
          {problem.detail ? <div className="mt-1 text-[11.5px] text-muted">{problem.detail}</div> : null}
        </div>
      ) : null}

      {loading && !profile ? <ProfileSkeleton /> : null}

      {profile ? (
        <div className="mt-2 grid grid-cols-[minmax(0,320px)_minmax(0,1fr)] items-start gap-8 max-[900px]:grid-cols-1">
          <div>
            {/* The account standing on its pad, the same language the stage speaks. */}
            <div className="relative" style={{ aspectRatio: "1 / 1" }}>
              <div
                aria-hidden
                className="pointer-events-none absolute inset-x-[10%] bottom-[6%] h-[34px] rounded-[50%]"
                style={{
                  background:
                    "radial-gradient(ellipse at 50% 45%, rgba(143,217,182,0.26), rgba(143,217,182,0.06) 54%, transparent 74%)",
                  boxShadow: "inset 0 0 0 1px rgba(231,193,105,0.28)",
                }}
              />
              <div
                aria-hidden
                className="pointer-events-none absolute inset-x-[36%] bottom-[7.5%] h-[9px] rounded-[50%]"
                style={{
                  background:
                    "radial-gradient(ellipse at 50% 50%, rgba(0,0,0,0.55), rgba(0,0,0,0.22) 58%, transparent 76%)",
                }}
              />
              {profile.body ? (
                <img
                  src={profile.body}
                  alt={`${name}, rendered by Roblox`}
                  draggable={false}
                  className="absolute bottom-[8%] left-1/2 w-[80%] -translate-x-1/2"
                  style={{
                    filter:
                      "drop-shadow(0 10px 12px rgba(0,0,0,0.6)) drop-shadow(0 26px 24px rgba(0,0,0,0.42))",
                  }}
                />
              ) : profile.headshot ? (
                <img
                  src={profile.headshot}
                  alt={`${name}, rendered by Roblox`}
                  className="absolute inset-x-[18%] top-[14%] rounded-card"
                />
              ) : null}
            </div>

            <div className="mt-2 flex items-baseline justify-center gap-2 text-[11px]">
              <span
                className={cn(
                  profile.banned
                    ? "text-danger"
                    : profile.presence.kind === 2
                      ? "text-gold"
                      : profile.presence.kind === 1
                        ? "text-success"
                        : "text-[var(--dim)]",
                )}
              >
                {profile.banned ? "This account is banned" : profile.presence.label}
              </span>
            </div>

            <dl className="mt-4 grid grid-cols-3 gap-2 rounded-card border border-white/8 bg-panel/60 px-3 py-2.5">
              {[
                { label: "Friends", value: profile.friends },
                { label: "Following", value: profile.following },
                { label: "Followers", value: profile.followers },
              ].map((row) => (
                <div key={row.label}>
                  <dt className="text-[10px] font-semibold tracking-[0.14em] text-[var(--dim)] uppercase">
                    {row.label}
                  </dt>
                  <dd className="num mt-0.5 text-[15px] text-body">{count(row.value)}</dd>
                </div>
              ))}
            </dl>

            {profile.note ? (
              <p className="mt-3 px-1 text-[11px] leading-[1.55] text-[var(--dim)]">{profile.note}</p>
            ) : null}
          </div>

          <div className="min-w-0">
            <section>
              <h2 className="text-[11px] font-semibold tracking-[0.16em] text-[var(--dim)] uppercase">
                About
              </h2>
              {profile.description.trim() ? (
                <p className="mt-2 max-w-[70ch] text-[12.5px] leading-[1.7] whitespace-pre-line text-muted">
                  {profile.description}
                </p>
              ) : (
                <p className="mt-2 text-[12.5px] text-[var(--dim)]">No about text.</p>
              )}
            </section>

            <section className="mt-7">
              <div className="flex items-baseline justify-between gap-3">
                <h2 className="text-[11px] font-semibold tracking-[0.16em] text-[var(--dim)] uppercase">
                  Groups
                </h2>
                <span className="num text-[11px] text-[var(--dim)]">{profile.groups.length}</span>
              </div>
              {profile.groups.length === 0 ? (
                <p className="mt-2 text-[12.5px] text-[var(--dim)]">In no groups.</p>
              ) : (
                <div className="mt-2 divide-y divide-white/6 overflow-hidden rounded-card border border-white/8">
                  {profile.groups.map((group) => (
                    <button
                      key={group.id}
                      type="button"
                      onClick={() => void api.openSite(`https://www.roblox.com/groups/${group.id}`)}
                      title={`Open ${group.name} on roblox.com`}
                      className="flex w-full items-center gap-3 px-3 py-2 text-left hover:bg-white/4"
                    >
                      <span className="h-7 w-7 shrink-0 overflow-hidden rounded-[6px] bg-raised ring-1 ring-white/8">
                        {group.emblem ? (
                          <img src={group.emblem} alt="" className="h-full w-full object-cover" />
                        ) : null}
                      </span>
                      <span className="min-w-0 flex-1">
                        <span className="block truncate text-[12.5px] text-body">{group.name}</span>
                        <span className="block truncate text-[11px] text-muted">
                          {group.role}
                          {group.members > 0 ? ` · ${count(group.members)} members` : ""}
                        </span>
                      </span>
                      <ExternalLink size={12} strokeWidth={1.6} className="shrink-0 text-[var(--dim)]" />
                    </button>
                  ))}
                </div>
              )}
            </section>

            <section className="mt-7">
              <div className="flex items-baseline justify-between gap-3">
                <h2 className="text-[11px] font-semibold tracking-[0.16em] text-[var(--dim)] uppercase">
                  Created
                </h2>
                <span className="num text-[11px] text-[var(--dim)]">{profile.creations.length}</span>
              </div>
              {profile.creations.length === 0 ? (
                <p className="mt-2 text-[12.5px] text-[var(--dim)]">Nothing published.</p>
              ) : (
                <div className="mt-2 grid grid-cols-2 gap-2">
                  {profile.creations.map((game) => (
                    <button
                      key={game.universe}
                      type="button"
                      onClick={() => openGame(game.universe, game.place)}
                      title={`Open ${game.name}`}
                      className="flex items-center gap-2.5 rounded-card border border-white/8 bg-panel/50 p-1.5 text-left hover:border-white/16 hover:bg-panel"
                    >
                      <span className="h-10 w-10 shrink-0 overflow-hidden rounded-[6px] bg-raised ring-1 ring-white/8">
                        {game.icon ? (
                          <img src={game.icon} alt="" className="h-full w-full object-cover" />
                        ) : null}
                      </span>
                      <span className="min-w-0">
                        <span className="block truncate text-[12px] text-body">{game.name}</span>
                        <span className="num block text-[10.5px] text-muted">
                          {count(game.visits)} {game.visits === 1 ? "visit" : "visits"}
                        </span>
                      </span>
                    </button>
                  ))}
                </div>
              )}
            </section>

            {profile.wearing > 0 ? (
              <p className="mt-6 text-[11px] text-[var(--dim)]">
                Wearing {profile.wearing} {profile.wearing === 1 ? "item" : "items"}. The item
                names need a signed-in account, so this page counts them instead.
              </p>
            ) : null}
          </div>
        </div>
      ) : null}
    </PageFrame>
  );
}

function ProfileSkeleton() {
  return (
    <div className="mt-4 grid grid-cols-[minmax(0,320px)_minmax(0,1fr)] gap-8 max-[900px]:grid-cols-1" aria-hidden>
      <div className="animate-pulse rounded-card bg-white/[0.03]" style={{ aspectRatio: "1 / 1" }} />
      <div className="flex flex-col gap-3">
        <div className="h-3 w-24 animate-pulse rounded-sm bg-white/6" />
        <div className="h-3 w-full animate-pulse rounded-sm bg-white/5" />
        <div className="h-3 w-2/3 animate-pulse rounded-sm bg-white/5" />
        <div className="mt-4 h-16 w-full animate-pulse rounded-card bg-white/[0.03]" />
      </div>
    </div>
  );
}
