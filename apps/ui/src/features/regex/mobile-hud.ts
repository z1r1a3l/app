/**
 * Fork-only: phone layout for messages whose display regex draws an HTML HUD
 * (Vexa, Sola and similar presets). The preset's own markup is never edited;
 * only the bubble around it and the Shadow DOM base styles change.
 */
import { useSyncExternalStore } from "react";
import type { MessageAppearance } from "@lettuceai/crisp";

const NARROW = "(max-width: 640px)";

function subscribe(change: () => void) {
  const query = globalThis.matchMedia?.(NARROW);
  query?.addEventListener("change", change);
  return () => query?.removeEventListener("change", change);
}

/** Phone-width screen (OnePlus 13 is ~412 CSS px wide). */
export function useNarrowScreen(): boolean {
  return useSyncExternalStore(subscribe, () => globalThis.matchMedia?.(NARROW).matches ?? false, () => false);
}

/**
 * On a phone a HUD message gets the full chat width: no avatar column,
 * compact padding, the widest bubble and no backdrop blur behind it (a blur
 * under a 300 KB HUD is the costliest thing to repaint while scrolling).
 */
export function hudAppearance(base: MessageAppearance, rich: boolean, narrow: boolean): MessageAppearance {
  if (!rich || !narrow) return base;
  return { ...base, avatar: "hidden", padding: "compact", maxWidth: "wide", bubbleBlur: "none" };
}

/** Base styles inside every HUD's Shadow DOM, mobile-first. */
export const HUD_BASE_CSS = `
:host { display: block; max-width: 100%; overflow-wrap: anywhere; line-height: 1.6; contain: layout paint style; }
.lettuce-rich { color: inherit; font: inherit; max-width: 100%; overflow-x: auto; overscroll-behavior-x: contain; }
.lettuce-rich > :first-child { margin-top: 0; }
.lettuce-rich > :last-child { margin-bottom: 0; }
p { margin: 0 0 0.75em; }
em { color: color-mix(in oklab, currentColor 72%, transparent); }
a { color: var(--color-accent, #7aa2ff); }
img, video, canvas, svg { max-width: 100%; height: auto; }
pre, code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 0.9em; }
pre { white-space: pre-wrap; overflow-x: auto; }
blockquote { margin: 0.5em 0; padding-left: 0.8em; border-left: 3px solid color-mix(in oklab, currentColor 25%, transparent); }
table { border-collapse: collapse; max-width: 100%; }
details > summary { cursor: pointer; }
label, button, summary, select, input, [popovertarget] { touch-action: manipulation; -webkit-tap-highlight-color: transparent; }
[popover] { max-width: calc(100vw - 16px); max-height: calc(100dvh - 32px); overflow: auto; box-sizing: border-box; }
@media (max-width: 640px) {
  table { display: block; overflow-x: auto; }
}
@media (pointer: coarse) {
  /* Backdrop blur inside a scrolling chat is repainted every frame on phones. */
  *, *::before, *::after { -webkit-backdrop-filter: none !important; backdrop-filter: none !important; }
}
`;
