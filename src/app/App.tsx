import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";
import { Toaster } from "sonner";

import { cn } from "../lib/cn";
import { api } from "../lib/ipc";
import { CommandPalette } from "../panels/CommandPalette";
import { Onboarding } from "../panels/Onboarding";
import { Opening } from "../panels/Opening";
import { SettingsPanel } from "../panels/SettingsPanel";
import { useShell } from "../store/shell";
import { Shell } from "./Shell";

// The opening plays once per process, whatever the settings say.
let played = false;

export function App() {
  const ready = useShell((state) => state.ready);
  const info = useShell((state) => state.info);
  const settings = useShell((state) => state.settings);
  const onboardingOpen = useShell((state) => state.onboardingOpen);
  const bootFailed = useShell((state) => state.bootFailed);
  const boot = useShell((state) => state.boot);
  const openOnboarding = useShell((state) => state.openOnboarding);
  const closeOnboarding = useShell((state) => state.closeOnboarding);

  /** The size the window is now, which the opening will grow back to. */
  const [target, setTarget] = useState<{ width: number; height: number } | null>(null);
  const [opening, setOpening] = useState(false);
  const [appearing, setAppearing] = useState(false);
  const decided = useRef(false);

  useEffect(() => {
    // The page reads the size the window-state plugin restored, remembers it as
    // the destination, then hands the window back at the opening scene's size.
    // A read during setup would get the config default instead, because the
    // plugin restores after the window is created.
    // A client is not a dialog: it opens wide enough for six tiles across instead of
    // restoring a size that leaves the catalogue four to a row. The floor is a share of
    // the screen rather than a number, so a small panel still gets a window that fits.
    const avail = {
      width: window.screen.availWidth || 1920,
      height: window.screen.availHeight || 1080,
    };
    const floor = {
      width: Math.min(1320, Math.round(avail.width * 0.78)),
      height: Math.min(820, Math.round(avail.height * 0.82)),
    };
    const width = Math.max(window.innerWidth, floor.width);
    const height = Math.max(window.innerHeight, floor.height);
    setTarget({ width, height });

    void api.windowOpen(520, 360).catch(() => undefined);
    void boot();
  }, [boot]);

  // A `kuro://` link arrives as a command-line argument, either before this page exists
  // or by waking the copy that is already running. Both end up in the same place: the
  // Launch page, with the destination already in the field.
  useEffect(() => {
    if (!ready) return;
    void useShell.getState().readLink();
    const stop = listen("link", () => void useShell.getState().readLink());
    return () => {
      void stop.then((unlisten) => unlisten());
    };
  }, [ready]);

  useEffect(() => {
    if (!ready || !target || decided.current) return;
    decided.current = true;

    const openQuestions = () => {
      if (settings && !settings.identity.onboarded && !bootFailed) openOnboarding();
    };

    // No opening: the window still has to be taken back to the size the person
    // left it at, so the settle runs either way.
    if (settings?.intro.instantStart === true || played || info?.startedByLink === true) {
      void api.windowGrow(target.width, target.height, 0).catch(() => undefined);
      setAppearing(true);
      openQuestions();
      return;
    }

    played = true;
    setOpening(true);
  }, [ready, target, settings, bootFailed, openOnboarding]);

  const settle = () => {
    setOpening(false);
    setAppearing(true);
    if (settings && !settings.identity.onboarded && !bootFailed) openOnboarding();
  };

  return (
    <div className="relative h-full w-full overflow-hidden bg-page">
      {/*
        The real interface is laid out at its final size from the first frame,
        even while the window is still small. The window then opens around it, so
        what the growth reveals is a finished page rather than a reflow.
      */}
      {ready ? (
        <div
          className={cn(
            "transition-opacity",
            opening
              ? "pointer-events-none absolute top-1/2 left-1/2 -translate-x-1/2 -translate-y-1/2"
              : "h-full w-full",
            appearing ? "opacity-100" : "opacity-0",
          )}
          style={
            opening && target
              ? {
                  width: target.width,
                  height: target.height,
                  transitionDuration: "560ms",
                  transitionDelay: "120ms",
                  transitionTimingFunction: "cubic-bezier(0.2,0.8,0.2,1)",
                }
              : { transitionDuration: "160ms" }
          }
        >
          <Shell />
        </div>
      ) : null}

      {opening && target ? <Opening target={target} onDone={settle} /> : null}

      {onboardingOpen ? <Onboarding onDone={closeOnboarding} /> : null}

      {ready ? <CommandPalette /> : null}
      {ready ? <SettingsPanel /> : null}

      <Toaster
        theme="dark"
        position="bottom-right"
        toastOptions={{
          classNames: {
            toast: "!bg-panel !border !border-white/10 !text-body !text-[13px]",
            description: "!text-muted",
          },
        }}
      />
    </div>
  );
}
