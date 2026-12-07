import { useEffect, useRef, type ReactNode } from "react";

/**
 * The chrome for a page that lives in the main area.
 *
 * A page used to open with a 26 px title and a paragraph explaining itself, which is the
 * shape of a settings tool: every screen introduced itself before showing anything. A
 * client does the opposite. The sidebar already says where you are, so the page spends one
 * 44 px line on its name and its own controls and then gets out of the way. The sentence
 * that used to sit under every title now lives where it is actually needed: in empty
 * states, in errors, and in the surfaces that would otherwise be unexplained.
 *
 * Drawers are for things you open while looking at something else: settings, the palette.
 * A tool with its own job gets this instead, so the sidebar can take you to it and the
 * window keeps the whole width for the work.
 */
export function PageFrame({
  title,
  subtitle,
  aside,
  wide = false,
  footer,
  children,
}: {
  title: string;
  subtitle?: string;
  aside?: ReactNode;
  /** A page of tiles takes the whole window; a page of forms stays a readable column. */
  wide?: boolean;
  /**
   * The page's action bar. It lives here rather than in the scroller so the primary
   * control is on screen at every window height, and so a `sticky` element never has to
   * exist inside a page that only scrolls when it is long.
   */
  footer?: ReactNode;
  children: ReactNode;
}) {
  const scroller = useRef<HTMLDivElement>(null);

  // A page opens at its top. WebView2 restores the scroll offset of a scroller it has
  // seen before, so a second visit could land halfway down a page whose heading is
  // fixed above content that had already been scrolled past.
  useEffect(() => {
    scroller.current?.scrollTo({ top: 0 });
  }, []);

  return (
    <div className="flex h-full flex-col">
      <header className="relative z-[2] flex h-[var(--bar)] shrink-0 items-center gap-3 px-6">
        <h1 className="shrink-0 text-[15px] leading-none font-semibold tracking-[-0.01em] whitespace-nowrap text-body">
          {title}
        </h1>
        {subtitle ? (
          <p className="min-w-0 truncate text-[11.5px] text-[var(--dim)]">{subtitle}</p>
        ) : null}
        {aside ? <div className="ml-auto flex shrink-0 items-center gap-1.5">{aside}</div> : null}
        {/* A rule that fades out instead of a border that runs edge to edge: the page then
            has no box around it, which is the whole point of the veil. */}
        <span
          aria-hidden
          className="absolute inset-x-6 bottom-0 h-px bg-gradient-to-r from-white/10 via-white/[0.045] to-transparent"
        />
      </header>

      {/* Anchor off: a feed that fills in after mount would otherwise drag the viewport
          down as thumbnails arrive, which reads as the page scrolling itself. */}
      <div
        ref={scroller}
        className="min-h-0 flex-1 overflow-y-auto px-6 pb-16 [overflow-anchor:none] [scrollbar-gutter:stable]"
      >
        <div className={wide ? "w-full" : "mx-auto w-full max-w-[880px]"}>{children}</div>
      </div>

      {footer ? <div className="relative shrink-0">{footer}</div> : null}
    </div>
  );
}
