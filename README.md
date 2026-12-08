<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/hero-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/hero-light.svg">
    <img src="assets/hero-dark.svg" alt="KURO, a third-party front door for Roblox" width="100%">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/Wassuplol/kuro-launcher/actions/workflows/ci.yml"><img alt="Build" src="https://img.shields.io/github/actions/workflow/status/Wassuplol/kuro-launcher/ci.yml?branch=main&amp;style=flat-square&amp;label=build"></a>
  <img alt="Version" src="https://img.shields.io/github/package-json/v/Wassuplol/kuro-launcher?style=flat-square&amp;labelColor=0b0d12&amp;color=1a1d25">
  <img alt="Licence" src="https://img.shields.io/github/license/Wassuplol/kuro-launcher?style=flat-square&amp;labelColor=0b0d12&amp;color=1a1d25">
  <img alt="Windows" src="https://img.shields.io/badge/windows-10%20%26%2011-1a1d25?style=flat-square&amp;labelColor=0b0d12">
</p>

<p align="center">
  <img src="assets/shelf.webp" alt="The home shelf: Roblox's own feed, six tiles across, read with the saved session" width="100%">
</p>

The official Roblox front end is a website in a window. KURO is the same job built
as a desktop application: your accounts, your client versions, your flags and the
games Roblox is serving, with a launch that lands where you pointed it.

Everything here talks to Roblox's own endpoints with your own session. There is no
KURO server, no account to create, and nothing to sign up for.

## Get it

Windows 10 and 11, x64. The installers and a portable exe are on the
[releases page](https://github.com/Wassuplol/kuro-launcher/releases/latest), and the
one-page site is at [wassuplol.github.io/kuro-launcher](https://wassuplol.github.io/kuro-launcher/).

The builds are unsigned, so Windows warns once before the installer runs. Every file
on a release has its SHA-256 in `SHA256SUMS.txt` beside it: put the files in one
folder and run `sha256sum -c SHA256SUMS.txt` before running anything.

## What works today

| Works | Notes |
|---|---|
| **Home** | Roblox's whole catalogue, and it needs no session: twenty-five shelves across five pages, composed rather than stacked. One spotlight over the game Roblox ranks first, drawn on that game's own sixteen by nine key art; a card of the launches this machine made; then the charts, the music rows and the seventeen genre rows under three group labels, in three card sizes, with a sticky genre index beside them on a wide window. Every card arrives complete in the same call, and sponsored tiles are dropped rather than drawn |
| **Profile** | Any account's page: name, join date, description, friends and followers, the groups they are in with the role held in each, and what they published. Public, so a stranger opens before anybody signs in |
| **Stage** | One pad per account on this machine, with the avatar Roblox renders for that account right now, lit when it can start and unlit when it is left off. Masked by default: a pad is then a number with a mark, and no avatar is fetched. A server can be picked from the place's public list, lowest ping first, and one press starts every lit pad in that exact instance. Two pads need the multi-instance lock, and the page says so before it needs it |
| **Search** | Games and people from Roblox's index, one deliberate query at a time |
| **Game page** | The banner Roblox renders for the game, five facts on a ruled strip, the badges it hands out with their award counts, the public servers it is running, the account's private servers where the game offers them, what Roblox recommends after it, and a star that favourites the game for the signed-in account |
| **Library** | The games the account has starred, paged and filterable, and this machine's own record of what it launched |
| **Sessions** | Every launch this machine still has a log for, read from the client's own file: where it went, how long it lasted, and what it said when it stopped. Roblox's own tray clients are counted on their own line, because they are not launches |
| **Friends** | The account's friends with live presence, and a Join that lands in the exact server a friend is in |
| **Assistant** | A pane docked beside the page, streamed as it writes. It reads the current screen, the saved accounts and what is running, proposes one action at a time, and never starts anything itself |
| **Accounts** | Quick Login (six-character code or QR), cookie import, DPAPI vault, session health, forget, default |
| **Launch** | A place id, a game link, a private invite, a friend, or one exact server. One client at a time, idempotent |
| **Versions** | Discover across both install roots, direct install with hash and signature checks, pin, prune, verify, repair |
| **Flags** | Roblox's own 25,585-key catalogue, named profiles, a per-flag scope chain, and a write you can undo |
| **Money** | The account's Robux on its own row in the sidebar, and a paid game's price on its tile, in search and on its page before anything starts |
| **Presence** | What you are playing on your Discord profile, off until you turn it on, and only while a client is inside a session |
| **Links** | `kuro://` party links carrying a place, one exact server and one account. Registered from Settings for whichever copy is running, removed by the same button |
| **Roblox links** | `roblox://` and `roblox-player:` pointed at this app, so a Play press on roblox.com opens the game here. Roblox's own launcher comes back when it is turned off, or on uninstall |
| **Over the game** | An always-on-top strip naming the server the client actually reached, and how long the join took |
| **Graphics** | A GPU preference written for the exact client executable, re-applied when Roblox installs a new version folder |
| **Shell** | Ten pages behind a labelled sidebar in three groups, which collapses to glyphs on `Ctrl B` and becomes a drawer below 900 px. A command palette, settings, and named failures with a code, a cause and an action |
| **Install** | NSIS and MSI installers and a portable exe, built by CI on a tag, with SHA-256 for every file |

<p align="center">
  <img src="assets/home.webp" alt="Home: a spotlight over the game Roblox ranks first, using its own key art; the launches this machine made; then the catalogue in three groups" width="100%">
</p>

<p align="center">
  <img src="assets/search.webp" alt="Search results for tower defense, rendered from Roblox's index" width="100%">
</p>

<p align="center">
  <img src="assets/library.webp" alt="The Library: the account's starred games, and the launches this machine started" width="100%">
</p>

<p align="center">
  <img src="assets/sessions.webp" alt="The Sessions page: every launch this machine has a log for, and what the client wrote down when it stopped" width="100%">
</p>

<p align="center">
  <img src="assets/game.webp" alt="A game page: a banner of the game's own key art with the icon, five facts on a ruled strip, the badges it hands out with their award counts, and the games Roblox recommends after it" width="100%">
</p>

<p align="center">
  <img src="assets/friends.webp" alt="The Friends page: live presence, and a Join that lands in the server a friend is in" width="100%">
</p>

<p align="center">
  <img src="assets/assistant.webp" alt="The assistant docked beside the page, with the one action it proposed as a button" width="100%">
</p>

## What is not built

| Missing | Why it is not here |
|---|---|
| A signed installer | No code-signing certificate, so SmartScreen warns once on first run. The hashes are the substitute: check them before you run anything |
| An updater | The app never phones home for anything but Roblox, so an update is a download, not a push |
| Studio's links | `roblox-studio` and `roblox-studio-auth` stay with Studio. A place editor is not a game launch, and taking it would be a lie about what this app is |
| Naming a server's region | A public server row carries players, ping and frames, never a region or an address. The address only appears in a join script that needs a ticket, so a map of where servers are would be invented. The ping is measured from this machine, and that is the honest answer |
| A friend's account as a pad | A pad is an account this machine can start. Putting a friend on one would mean holding their session, which this app will not do, so friends appear as who is on and one press into the server they are in |

## Seven things this app had to measure, not assume

Roblox's docs are thinner than its behaviour, so the code carries the measurements
that decided its shape. Each one is a comment beside the constant it produced.

**Fast Flags are allowlisted.** The client reads `ClientAppSettings.json` from the
version folder it is about to run, as JSON **strings**, and then silently drops
every key that is not on Roblox's 18-key allowlist. `DFIntTaskSchedulerTargetFps`,
the one flag everybody sets, is not on it. So the Flags page marks every key with
whether the client will honour it, and the launch report counts what will actually
be applied instead of what was written.

**The discovery feed carries ids, not games.** `omni-recommendation` answers six
sorts of `{contentType, contentId}`; names, players and icons are a second call, and
`games?universeIds=` refuses 100 ids with `Too many universe IDs were requested`.
Fifty is the cap, and every grid on the home page is hydrated in batches of it.

**Rate limits differ by two orders of magnitude on the same host.** Search allows
four calls a minute, the public server list three, game details sixty, thumbnails
fifteen hundred. The budget is keyed per endpoint class rather than per host, which
is why the search box submits instead of typing, and why the server list is behind
a tab.

**A game page has four budgets, and one of them is empty without a session.** Badges
answer anonymously at a hundred calls a minute, but their `limit` accepts only 10, 25,
50 or 100 — twenty-five is the one call that fills a strip, and their icons are a second
call keyed by badge id rather than by image id. The favourite count is anonymous at two
hundred. Recommendations answer `200` with an empty `games` array to anyone signed out,
so the row exists only for a signed-in account: an empty answer there is not a claim
about the game. Private servers are nine calls a minute, the tightest ceiling in the
app, so the page asks whether the game offers them at all first — that check is
anonymous and answered `false` for every game tried, which is why the section is drawn
only where there is something to draw.

**A streamed answer is a socket, not a JSON body.** The assistant posts with
`stream: true`, reads `text/event-stream` line by line and forwards each delta as an
event while the command is still running, so the pane paints as the model writes. A
stop flag is checked between deltas, because a Stop that only stops listening leaves
the model talking to nobody.

**Roblox's own tray client writes a player log too.** The updater opens one on its own
schedule, fetches its flags, sits in the notification area and asks for no place. It is
indistinguishable from a launch that died until the log is read for the tray markers, so
the Sessions page counts them on a separate line and hides them by default. Without that
distinction an afternoon of ordinary updater activity reads as six failures, which is
exactly what happened here before it was measured.

**Presence is priced twice.** A friend list is twenty calls a minute, the tightest
budget in the app, and it comes back as ids with empty names, so it is two more calls
to make it readable. Presence then accepts 200 ids with a session and refuses 100
without one (`Too many User Ids being sent in the request`), which is why the cookie
is sent with a call that works without it: the ceiling, not the permission, is what
the session buys.

<p align="center">
  <img src="assets/game.webp" alt="A game page: description, visits, rating, favourites, the badges it hands out and the recommended tiles below" width="100%">
</p>

## How it is built

Rust for everything that touches the machine or the network, React for the window.

```
src-tauri/src/
  discovery/   the request budget, a TTL cache, the wire shapes, feed and search
  identity/    the DPAPI vault, Quick Login, the account store
  launch/      target parsing, ticket minting, the roblox-player string, spawn
  supply/      install roots, the package manifest, direct install, verify, prune
  flags/       the catalogue, profiles, scopes, the allowlist, the lease
  library.rs   this machine's own record of what it launched
  receipts.rs  what the client logged about each launch, and why it stopped
  social.rs    the friend list, names, faces and live presence
  assistant.rs the forwarded conversation: resolved config, SSE streaming, the prompt
  error.rs     every failure has a code, a cause and an action
src/
  screens/     Home, Stage, Search, Game, Launch, Accounts, Flags, Versions, Library, Friends, Sessions
  panels/      the bodies of those pages, plus the palette and settings drawers
  store/       zustand: shell, accounts, versions, flags, discovery, library
tools/
  cdp.mjs         drives the running webview over the Chrome DevTools Protocol
  page-layout.mjs walks every page and fails on overlapping blocks or a pinned element
```

Two rules keep it honest. A session cookie never reaches the page: it is unsealed
inside one Rust call and used there. And `tools/page-layout.mjs` is the reason a
layout bug cannot ship twice: it clicks the rail through every page and asserts the
geometry a screenshot cannot be trusted to show.

## Build it

Needs Node 22, pnpm 11, Rust stable and the WebView2 runtime (Windows 10 and 11
have it).

```bash
pnpm install
pnpm tauri dev            # the app, with hot reload
pnpm tauri build --no-bundle   # a release binary in src-tauri/target/release
```

Checks, the same ones CI runs:

```bash
pnpm exec tsc --noEmit
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo deny --manifest-path src-tauri/Cargo.toml check
```

## The line it does not cross

KURO never touches the game client. It reads the registry to find the handler,
lists version folders, mints a login ticket, builds the same `roblox-player:` string
the website builds, and starts the process. No injection, no memory reads, no
patched files, and the client it launches is byte-identical to the one Roblox
installed.

The one thing it writes is the flag file, and only as a lease: it is put in place
before a launch, and the previous state is restored when that client exits, when the
launcher closes, or on the next start if the last run died.

The one thing it writes on Roblox is a star. The game page can favourite a game for
the signed-in account — one `POST` with your session and the usual XSRF dance — and
pressing it again takes the star back. Nothing else on an account is changed: no
votes, no friends, no follows, no messages.

It also will not publish your account. The sidebar row says how many accounts are
saved and what they are worth, never a face or a name; the Stage draws a numbered,
masked pad and fetches no avatar; and the settings switch that reveals both is off
until somebody turns it on. The pictures in this README and on the site follow the
same rule, which is why the stage there is a masked mark and not somebody's render.

## Licence

MIT. Roblox is a trademark of Roblox Corporation; this project is not affiliated
with or endorsed by it.
