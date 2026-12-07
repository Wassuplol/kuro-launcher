(() => {
  const q = (s) => document.querySelector(s);
  const r = (e) => {
    if (!e) return null;
    const b = e.getBoundingClientRect();
    return [Math.round(b.x), Math.round(b.y), Math.round(b.width), Math.round(b.height)];
  };
  const rail = q("[data-pin]");
  const scroller = q("main .overflow-y-auto");
  const shelf = q("[data-shelf]");
  const track = shelf ? shelf.querySelector("div.mt-2") : null;
  const tile = shelf ? shelf.querySelector(".group") : null;
  const spot = q("main section");
  const keep = document.querySelector("main section + section");
  return JSON.stringify({
    viewport: innerWidth + "x" + innerHeight,
    sidebar: r(q("nav[aria-label='Main']")),
    pageBar: r(q("main header")),
    spotlight: r(spot),
    keepPlaying: r(keep),
    rail: r(rail),
    railDisplay: rail ? getComputedStyle(rail).display : null,
    railPosition: rail ? getComputedStyle(rail).position : null,
    firstShelf: r(shelf),
    trackWidth: track ? Math.round(track.clientWidth) : null,
    tileWidth: tile ? Math.round(tile.getBoundingClientRect().width) : null,
    perRow: track && tile ? Math.floor(track.clientWidth / (tile.getBoundingClientRect().width + 10)) : null,
    docOverflow: document.documentElement.scrollWidth - innerWidth,
    scrollerOverflow: scroller ? scroller.scrollWidth - scroller.clientWidth : null,
    shelves: document.querySelectorAll("[data-shelf]").length,
    ranked: document.querySelectorAll(".num.absolute").length,
  });
})()
