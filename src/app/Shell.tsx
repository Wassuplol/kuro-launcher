import { getCurrentWindow } from "@tauri-apps/api/window";
import { useHotkeys } from "react-hotkeys-hook";
import {
  CircleUserRound,
  History,
  Home,
  Library,
  MessagesSquare,
  PackageCheck,
  PanelLeft,
  Play,
  Search,
  Settings,
  SlidersHorizontal,
  UserRound,
  Users,
  UsersRound,
} from "lucide-react";
import { motion } from "motion/react";
import { useEffect, useRef, useState, type ComponentType } from "react";

import { AssistantPanel } from "../components/AssistantPanel";
import { WindowControls } from "../components/WindowControls";
import { cn } from "../lib/cn";
import { api } from "../lib/ipc";
import { ENTER } from "../lib/motion";
import { revealIcon } from "../lib/revealIcon";
import { useReducedMotion } from "../lib/useReducedMotion";
import type { AccountView } from "../lib/types";
import { NAV, PAGE_LABEL, PAGE_SHORTCUT, type Page } from "./router";
import { useShell } from "../store/shell";

import { AccountsScreen } from "../screens/Accounts";
import { FlagsScreen } from "../screens/Flags";
import { FriendsScreen } from "../screens/Friends";
import { GameScreen } from "../screens/Game";
import { HomeScreen } from "../screens/Home";
import { LaunchScreen } from "../screens/Launch";
import { LibraryScreen } from "../screens/Library";
import { SearchScreen } from "../screens/Search";
import { SessionsScreen } from "../screens/Sessions";
import { StageScreen } from "../screens/Stage";
import { UserScreen } from "../screens/User";
import { VersionsScreen } from "../screens/Versions";

const win = getCurrentWindow();

/**
 * Narrower than this and a 220 px column is a third of the window.
 *
 * The sidebar keeps its labels while there is room for them and becomes a drawer when
 * there is not: the same component, positioned over the page instead of beside it. A rail
 * that stays in the flow at 500 px spends four fifths of the window on navigation.
 */
const COMPACT = 900;

function useViewportWidth(): number {
  const [width, setWidth] = useState(() => window.innerWidth);
  useEffect(() => {
    const read = () => setWidth(window.innerWidth);
    window.addEventListener("resize", read);
    return () => window.removeEventListener("resize", read);
  }, []);
  return width;
}

const ICONS: Partial<Record<Page, typeof Home>> = {
  home: Home,
  search: Search,
  library: Library,
  stage: UsersRound,
  launch: Play,
  friends: Users,
  sessions: History,
  accounts: UserRound,
  flags: SlidersHorizontal,
  versions: PackageCheck,
};

const SCREENS: Record<Page, ComponentType> = {
  home: HomeScreen,
  stage: StageScreen,
  user: UserScreen,
  search: SearchScreen,
  library: LibraryScreen,
  sessions: SessionsScreen,
  friends: FriendsScreen,
  launch: LaunchScreen,
  accounts: AccountsScreen,
  flags: FlagsScreen,
  versions: VersionsScreen,
  game: GameScreen,
};

/**
 * One row of the sidebar.
 *
 * The old rail was a column of glyphs with the label hidden in a tooltip, which meant the
 * window never said what it could do without being interrogated. A label costs fifteen
 * characters and buys the whole navigation map, so it is on the row, and the tooltip is
 * only there for the hotkey.
 *
 * The collapsed state keeps the same row, centred: the label goes, the glyph stays, and
 * the shape is the same shape, so the window does not reflow into a different design.
 */
function NavItem({
  label,
  page,
  icon: Icon,
  active,
  collapsed,
  onClick,
}: {
  label: string;
  page?: Page;
  icon: typeof Home;
  active?: boolean;
  collapsed: boolean;
  onClick: () => void;
}) {
  const iconRef = useRef<SVGSVGElement>(null);
  const reduced = useReducedMotion();

  // anime.js draws the glyph when its page becomes the live one. It is the same motion a
  // pad gets on the stage, one object deep, and it is the only thing that loops nowhere.
  useEffect(() => {
    if (!active || reduced || !iconRef.current) return;
    revealIcon(iconRef.current);
  }, [active, reduced]);

  const shortcut = page ? PAGE_SHORTCUT[page] : undefined;

  return (
    <button
      type="button"
      aria-label={label}
      aria-current={active ? "page" : undefined}
      title={shortcut ? `${label} (Ctrl ${shortcut})` : label}
      onClick={onClick}
      className={cn(
        "ui relative flex h-[30px] shrink-0 items-center gap-2.5 rounded-[6px] text-[12.5px] whitespace-nowrap",
        collapsed ? "justify-center px-0" : "px-[9px]",
        active ? "bg-white/[0.06] text-body" : "text-muted hover:bg-white/[0.04] hover:text-body",
      )}
    >
      {active ? (
        <span
          aria-hidden
          className="absolute top-[7px] bottom-[7px] left-0 w-[2px] rounded-full bg-gold"
        />
      ) : null}
      <Icon
        ref={iconRef}
        size={15}
        strokeWidth={1.7}
        className={cn("shrink-0", active ? "text-gold" : "text-[var(--dim)]")}
      />
      {collapsed ? null : <span className="truncate">{label}</span>}
    </button>
  );
}

/**
 * The account this machine would launch as, and the balance on it.
 *
 * Masked by default. The face and the name are somebody's, and a window that is
 * screenshotted, streamed or handed across a desk should not open by announcing whose it
 * is. Off, the row says how many accounts are saved and what they are worth, which is the
 * part that belongs to the window rather than to the person. Settings turns it on, and
 * nothing is fetched while it is off.
 *
 * The face, when it is on, comes from the profile call the Profile page already makes, so
 * the card costs one request and knows what the rest of the app knows. An unknown balance
 * is a dash, never a zero: the two mean different things and only one of them is true.
 */
function AccountCard({ collapsed }: { collapsed: boolean }) {
  const go = useShell((state) => state.go);
  const showAccounts = useShell((state) => state.showAccounts);
  const [accounts, setAccounts] = useState<AccountView[] | null>(null);
  const [robux, setRobux] = useState<number | null>(null);
  const [face, setFace] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    void api
      .accountsList()
      .then((list) => {
        if (alive) setAccounts(list);
      })
      .catch(() => {
        if (alive) setAccounts([]);
      });
    void api
      .robux()
      .then((balance) => {
        if (alive) setRobux(balance.robux);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, []);

  const account = accounts?.find((entry) => entry.isDefault) ?? accounts?.[0] ?? null;
  const userId = account?.userId ?? null;

  useEffect(() => {
    if (userId === null || !showAccounts) {
      setFace(null);
      return;
    }
    let alive = true;
    void api
      .userProfile(userId)
      .then((profile) => {
        if (alive) setFace(profile.headshot);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [userId, showAccounts]);

  const money =
    robux === null ? "R$ -" : `R$ ${robux.toLocaleString()}`;

  // What the row says when it is not allowed to say who.
  const count = accounts?.length ?? 0;
  const title =
    accounts === null
      ? "Your accounts"
      : count === 0
        ? "Add an account"
        : showAccounts
          ? (account?.display ?? "Your accounts")
          : `${count} ${count === 1 ? "account" : "accounts"}`;
  const under =
    accounts === null ? "" : count === 0 ? "No session here" : money;

  return (
    <button
      type="button"
      onClick={() => go("accounts")}
      title={showAccounts && account ? `${account.display} (${account.name})` : "Your accounts"}
      className={cn(
        "ui mb-1 flex w-full items-center gap-2.5 rounded-[7px] py-1.5 hover:bg-white/[0.045]",
        collapsed ? "justify-center px-0" : "px-2",
      )}
    >
      <span className="grid h-[26px] w-[26px] shrink-0 place-items-center overflow-hidden rounded-[6px] bg-raised text-[11px] font-semibold text-muted ring-1 ring-white/8">
        {face ? (
          <img src={face} alt="" className="h-full w-full object-cover" />
        ) : showAccounts ? (
          (account?.display.slice(0, 1).toUpperCase() ?? "?")
        ) : (
          // A person, not a particular person: the row is still an account, it just is
          // not somebody's.
          <CircleUserRound size={13} strokeWidth={1.7} className="text-[var(--dim)]" />
        )}
      </span>
      {collapsed ? null : (
        <span className="min-w-0 text-left">
          <span className="block truncate text-[12px] text-body">{title}</span>
          <span className="num block truncate text-[10.5px] text-[var(--dim)]">{under}</span>
        </span>
      )}
    </button>
  );
}

function TopBar({ open, onToggle }: { open: boolean; onToggle: () => void }) {
  const page = useShell((state) => state.page);
  const openPalette = useShell((state) => state.openPalette);

  // A frameless window has no frame to drag by, so dragging is asked for. The capability
  // that allows `startDragging` was not in the list once, which is why the window could
  // not be moved at all: the call was refused and nothing said so.
  //
  // The three pixels of slack keep a double click a double click, because a click that
  // never moves never starts a drag and the maximise still reaches the header.
  const beginDrag = (event: React.MouseEvent<HTMLElement>) => {
    if (event.button !== 0) return;
    const target = event.target as HTMLElement;
    if (target.closest("button, input, textarea, a")) return;

    const startX = event.clientX;
    const startY = event.clientY;

    const cleanup = () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", cleanup);
    };

    const move = (cursor: MouseEvent) => {
      if (Math.abs(cursor.clientX - startX) < 3 && Math.abs(cursor.clientY - startY) < 3) {
        return;
      }
      cleanup();
      void (async () => {
        // Explorer restores a maximised window when you drag it, and a window that will
        // not move because it is maximised reads as broken.
        if (await win.isMaximized()) await win.unmaximize();
        await win.startDragging();
      })();
    };

    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", cleanup);
  };

  return (
    <header
      onMouseDown={beginDrag}
      onDoubleClick={() => void win.toggleMaximize()}
      className="flex h-[var(--top)] shrink-0 items-stretch border-b border-white/[0.05] bg-chrome select-none"
    >
      <div
        className={cn(
          "flex shrink-0 items-center gap-2 border-r border-white/[0.05] transition-[width] duration-200 ease-[var(--ease-kuro)]",
          open ? "w-[220px] pl-3" : "w-16 justify-center",
        )}
      >
        <button
          type="button"
          onClick={onToggle}
          title={open ? "Close the sidebar (Ctrl B)" : "Open the sidebar (Ctrl B)"}
          aria-label={open ? "Close the sidebar" : "Open the sidebar"}
          className="ui grid h-[26px] w-[26px] shrink-0 place-items-center rounded-[5px] text-[var(--dim)] hover:bg-white/5 hover:text-body"
        >
          {open ? (
            <PanelLeft size={15} strokeWidth={1.7} />
          ) : (
            // Collapsed, the mark is the handle: the brand is the only thing small enough
            // to survive a sixty-four pixel column, and a square that does nothing is worse
            // than a square that opens the door.
            <span aria-hidden className="h-[13px] w-[13px] rounded-[3px] bg-gold/85" />
          )}
        </button>
        {open ? (
          <span className="flex items-baseline gap-1.5 text-[12.5px] font-semibold tracking-[0.26em] text-body">
            KURO
            <span aria-hidden className="mb-px h-[5px] w-[5px] rounded-[1px] bg-gold/70" />
          </span>
        ) : null}
      </div>

      <div className="flex min-w-0 flex-1 items-center pr-4 pl-5">
        <button
          type="button"
          onClick={openPalette}
          title={`Search and commands (${PAGE_LABEL[page]})`}
          className="ui flex h-[30px] w-full max-w-[430px] items-center gap-2 rounded-[7px] border border-white/8 bg-white/[0.03] px-2.5 text-[12.5px] text-[var(--dim)] hover:border-white/15 hover:bg-white/[0.045]"
        >
          <Search size={14} strokeWidth={1.8} className="shrink-0" />
          <span className="truncate">Search games, people, places</span>
          <kbd className="num ml-auto shrink-0 rounded-[4px] border border-white/8 px-1.5 text-[10px] tracking-[0.04em]">
            Ctrl K
          </kbd>
        </button>
      </div>

      <WindowControls />
    </header>
  );
}

function Sidebar({ open, overlay = false }: { open: boolean; overlay?: boolean }) {
  const page = useShell((state) => state.page);
  const go = useShell((state) => state.go);
  const openSettings = useShell((state) => state.openSettings);
  const settingsOpen = useShell((state) => state.settingsOpen);
  const assistantOpen = useShell((state) => state.assistantOpen);
  const toggleAssistant = useShell((state) => state.toggleAssistant);

  return (
    <nav
      aria-label="Main"
      className={cn(
        "flex h-full shrink-0 flex-col overflow-x-hidden overflow-y-auto border-r border-white/[0.05] bg-chrome pt-1.5 pb-2.5",
        open ? "w-[220px] px-3" : "w-16 px-2",
        // In the flow it animates its width; as a drawer it arrives over the page, and a
        // width transition there would fight the shadow that separates it from the content.
        overlay
          ? "shadow-[18px_0_40px_-18px_rgba(0,0,0,0.85)]"
          : "transition-[width] duration-200 ease-[var(--ease-kuro)]",
      )}
    >
      {NAV.map((group) => (
        <div key={group.label} role="group" aria-label={group.label}>
          {open ? (
            <p className="mt-[18px] mb-1.5 px-[9px] text-[9.5px] font-semibold tracking-[0.16em] text-[var(--dim)] uppercase first:mt-2">
              {group.label}
            </p>
          ) : (
            <span aria-hidden className="my-2.5 block h-px bg-white/8" />
          )}
          <div className="flex flex-col gap-px">
            {group.pages.map((entry) => (
              <NavItem
                key={entry}
                page={entry}
                label={PAGE_LABEL[entry]}
                icon={ICONS[entry] ?? Home}
                active={page === entry}
                collapsed={!open}
                onClick={() => go(entry)}
              />
            ))}
          </div>
        </div>
      ))}

      <div className="mt-auto flex flex-col gap-px pt-2">
        <AccountCard collapsed={!open} />
        <NavItem
          label="Assistant"
          icon={MessagesSquare}
          active={assistantOpen}
          collapsed={!open}
          onClick={() => toggleAssistant()}
        />
        <NavItem
          label="Settings"
          icon={Settings}
          active={settingsOpen}
          collapsed={!open}
          onClick={openSettings}
        />
      </div>
    </nav>
  );
}

function PageOutlet() {
  const page = useShell((state) => state.page);
  const reduced = useReducedMotion();
  const Screen = SCREENS[page];

  return (
    <motion.div
      key={page}
      initial={reduced ? false : { opacity: 0, y: 6 }}
      animate={{ opacity: 1, y: 0 }}
      transition={ENTER}
      className="h-full"
    >
      <Screen />
    </motion.div>
  );
}

export function Shell() {
  const go = useShell((state) => state.go);
  const sideOpen = useShell((state) => state.sideOpen);
  const toggleSide = useShell((state) => state.toggleSide);
  const assistantOpen = useShell((state) => state.assistantOpen);
  const toggleAssistant = useShell((state) => state.toggleAssistant);
  const openPalette = useShell((state) => state.openPalette);
  const closePalette = useShell((state) => state.closePalette);
  const closeSettings = useShell((state) => state.closeSettings);

  useHotkeys("ctrl+1", () => go("home"), { preventDefault: true });
  useHotkeys("ctrl+2", () => go("search"), { preventDefault: true });
  useHotkeys("ctrl+3", () => go("library"), { preventDefault: true });
  useHotkeys("ctrl+0", () => go("sessions"), { preventDefault: true });
  useHotkeys("ctrl+4", () => go("friends"), { preventDefault: true });
  useHotkeys("ctrl+5", () => go("launch"), { preventDefault: true });
  useHotkeys("ctrl+6", () => go("accounts"), { preventDefault: true });
  useHotkeys("ctrl+7", () => go("flags"), { preventDefault: true });
  useHotkeys("ctrl+8", () => go("versions"), { preventDefault: true });
  useHotkeys("ctrl+9", () => toggleAssistant(), { preventDefault: true, enableOnFormTags: true });
  useHotkeys("ctrl+b", () => toggleSide(), { preventDefault: true, enableOnFormTags: true });
  // The hotkey library matches physical key codes, so the search key is "slash", not "/".
  // Layout independent, which is what a launcher wants.
  useHotkeys("slash", () => go("search"), { preventDefault: true });
  useHotkeys(
    "ctrl+k",
    () => {
      if (useShell.getState().paletteOpen) closePalette();
      else openPalette();
    },
    { preventDefault: true, enableOnFormTags: true },
  );

  // Escape closes one layer per press, never two.
  useHotkeys(
    "escape",
    () => {
      const state = useShell.getState();
      // Only overlays close on Escape. A page is a place you are, not a layer on top of
      // one, so Escape never throws you out of it.
      if (state.paletteOpen) closePalette();
      else if (state.settingsOpen) closeSettings();
    },
    { enableOnFormTags: true },
  );

  const width = useViewportWidth();
  const compact = width < COMPACT;
  // Below the breakpoint the drawer is what the toggle opens; above it, the column. The
  // drawer is its own state on purpose: a window that opens narrow should open on the
  // page, not on a menu somebody has to dismiss.
  const [drawerOpen, setDrawerOpen] = useState(false);
  const open = compact ? false : sideOpen;
  const drawer = compact && drawerOpen;
  const page = useShell((state) => state.page);

  // Going somewhere closes the drawer, the same way going somewhere closes the palette.
  useEffect(() => {
    setDrawerOpen(false);
  }, [page]);

  useEffect(() => {
    if (!compact) setDrawerOpen(false);
  }, [compact]);

  const toggle = () => {
    if (compact) setDrawerOpen((was) => !was);
    else toggleSide();
  };

  return (
    <div className="relative flex h-full w-full flex-col overflow-hidden bg-page">
      <TopBar open={open} onToggle={toggle} />
      <div className="flex min-h-0 flex-1">
        {compact ? null : <Sidebar open={open} />}
        {/* A narrow window keeps the rail's sixty-four pixels so the page never shifts
            sideways when the drawer opens over it. */}
        {compact ? <div aria-hidden className="w-16 shrink-0" /> : null}
        <main className="veil relative min-w-0 flex-1 overflow-hidden">
          <PageOutlet />
        </main>
        {assistantOpen ? (
          <div className="w-[360px] shrink-0">
            <AssistantPanel />
          </div>
        ) : null}
      </div>

      {compact ? (
        <div className="absolute top-[var(--top)] bottom-0 left-0 z-30">
          <Sidebar open={drawer} overlay={drawer} />
        </div>
      ) : null}

      {drawer ? (
        // One press anywhere else closes it, which is the whole contract of a drawer.
        <div
          className="absolute inset-0 z-20 bg-page/55"
          onClick={() => setDrawerOpen(false)}
          aria-hidden
        />
      ) : null}
    </div>
  );
}
