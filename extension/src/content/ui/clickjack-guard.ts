/**
 * @file extension/src/content/ui/clickjack-guard.ts
 * @brief Chống clickjacking cho các bề mặt của tiện ích chèn vào trang (ô gợi ý tự điền, hộp passkey).
 *
 * A closed shadow root stops the page from reading or scripting our UI, but the
 * page still owns the element hosting it and the document around it. It can
 * make the host transparent, cover it with its own elements, pop it up under
 * the pointer just before a click, or dispatch synthetic key and mouse events.
 * Any of these could turn a user's click elsewhere (or no click at all) into
 * "fill my password" or "sign in with my passkey" on that page.
 *
 * An action that releases a secret therefore runs only when all of these hold:
 * - the event comes from the user (`isTrusted`), not from page script;
 * - the surface has been on screen for at least {@link MIN_VISIBLE_MS};
 * - the host and its ancestors are displayed, visible and fully opaque;
 * - the control is what the user actually sees at its own centre point
 *   (nothing of the page is layered over it).
 */

/** Activations sooner than this after the surface appears are ignored. */
export const MIN_VISIBLE_MS = 300;

const shownAt = new WeakMap<Element, number>();

/** Records that `host` just appeared, starting its {@link MIN_VISIBLE_MS} delay. */
export function markShown(host: Element): void {
  shownAt.set(host, performance.now());
}

/** Why an activation is refused, or `null` when it is genuine. */
export type RefusalReason = "untrusted" | "too-soon" | "hidden" | "covered";

/**
 * Checks that `event`, aimed at `control` inside `host`'s shadow tree, is a real
 * user action on a surface the user can see. Returns `null` when it is.
 */
export function refuseActivation(
  event: Event,
  host: HTMLElement,
  control: Element,
): RefusalReason | null {
  if (!event.isTrusted) return "untrusted";
  const shown = shownAt.get(host);
  if (shown === undefined || performance.now() - shown < MIN_VISIBLE_MS) return "too-soon";
  if (!isDisplayedOpaque(host)) return "hidden";
  if (!isOnTop(host, control)) return "covered";
  return null;
}

function isDisplayedOpaque(host: HTMLElement): boolean {
  if (!host.isConnected) return false;
  const own = getComputedStyle(host);
  if (own.visibility !== "visible") return false;
  for (let el: Element | null = host; el; el = el.parentElement) {
    const style = getComputedStyle(el);
    if (style.display === "none") return false;
    if (Number.parseFloat(style.opacity) < 0.99) return false;
    // `filter: opacity(0)` hides without touching `opacity`. Other filters
    // (a dark-mode `invert`) keep the surface readable and are allowed.
    if (/opacity\(|blur\(/.test(style.filter)) return false;
  }
  return true;
}

function isOnTop(host: HTMLElement, control: Element): boolean {
  const rect = control.getBoundingClientRect();
  if (rect.width < 1 || rect.height < 1) return false;
  const x = rect.left + rect.width / 2;
  const y = rect.top + rect.height / 2;
  if (x < 0 || y < 0 || x > window.innerWidth || y > window.innerHeight) return false;
  // From the document, a hit anywhere in a closed shadow tree reports its
  // shadow host; for a <dialog> host that is the <div> inside it.
  const hit = document.elementFromPoint(x, y);
  return hit !== null && (hit === host || host.contains(hit));
}
