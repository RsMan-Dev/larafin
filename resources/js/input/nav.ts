import { router } from '../lib/inertia';
import { localPref } from '../lib/prefs';
import { isTv } from '../hooks/appearance';
import { glideTo, heading, installCursor, stopGlides } from './glide';
import { scroller } from '../lib/scroller';

const DIRS: Record<string, [number, number]> = {
    ArrowUp: [0, -1],
    ArrowDown: [0, 1],
    ArrowLeft: [-1, 0],
    ArrowRight: [1, 0],
};

// Every control a remote must reach, not only the ones marked `data-nav`.
const TARGETS =
    '[data-nav]:not([disabled]), a[href]:not([tabindex="-1"]), button:not([disabled]):not([tabindex="-1"]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

const isField = (el: EventTarget | null): boolean =>
    el instanceof HTMLTextAreaElement || (el instanceof HTMLInputElement && !['checkbox', 'radio', 'range', 'button', 'submit'].includes(el.type));

// In a text field the sideways arrows move the caret and leave only from its end (right) or start (left).
// A number field has no readable caret (selectionStart is null): its sideways arrows always leave it.
const atEdge = (el: HTMLElement, dx: number) => {
    const f = el as HTMLInputElement;
    return f.selectionStart === null || (dx > 0 ? f.selectionEnd === f.value.length : f.selectionStart === 0);
};

// What opens over the page: a dialog, a menu, the side drawer.
const LAYERS = 'dialog[open], .popover, [data-drawer]:not([aria-hidden])';
const topLayer = (): HTMLElement | undefined => [...document.querySelectorAll<HTMLElement>(LAYERS)].filter((el) => el.getClientRects().length).pop();

/** The open dialog, menu or drawer holds the focus; otherwise the whole page. */
const scope = (): ParentNode => topLayer() ?? document;

// The control that opened a layer gets the focus back when it closes, so the remote never loses its place.
let opener: HTMLElement | null = null;
let last: HTMLElement | undefined;
document.addEventListener('focusin', (e) => {
    last = e.target as HTMLElement;
    if (!(e.target as Element).closest(LAYERS)) opener = e.target as HTMLElement;
});

/** Back closes the top layer instead of leaving the page: dialogs through `cancel`, menus through their toggle or Escape. */
function closeLayer(layer: HTMLElement, e: KeyboardEvent) {
    if (layer instanceof HTMLDialogElement) {
        if (!e.isTrusted) layer.dispatchEvent(new Event('cancel', { cancelable: true }));
    } else document.querySelector<HTMLElement>('[aria-expanded="true"]')?.click();
    refocus(layer);
}

/** Once `layer` has closed, the control that opened it takes the focus back. */
const refocus = (layer: HTMLElement) =>
    setTimeout(() => {
        const active = document.activeElement;
        if ((!active || active === document.body || layer.contains(active)) && opener?.isConnected) opener.focus();
    });

// checkVisibility also leaves out a row skipped by content-visibility, without forcing its layout as reading its rects would.
// Chrome 105-120 (webOS 24's WebView) knows only the old name `checkVisibilityCSS`, and would count a closed drawer's links as shown.
const SHOWN = { contentVisibilityAuto: true, visibilityProperty: true, checkVisibilityCSS: true } as CheckVisibilityOptions;
const visible = (el: HTMLElement) =>
    el.checkVisibility ? el.checkVisibility(SHOWN) : el.getClientRects().length > 0 && getComputedStyle(el).visibility !== 'hidden';

// Content the browser skips (content-visibility: auto, far from the screen) is marked as it goes: its controls are left out unmeasured.
document.addEventListener('contentvisibilityautostatechange', (e) => (e.target as Element).toggleAttribute('data-skipped', (e as Event & { skipped: boolean }).skipped), true);
const near = (el: HTMLElement) => !el.closest('[data-skipped]') && visible(el);

const ROW = '.scroller, [data-row]';
// A control never moves to another row: its row is looked up once, not on every move.
const rows = new WeakMap<Element, Element | null>();
const rowOf = (el: Element) => {
    let row = rows.get(el);
    if (row === undefined) rows.set(el, (row = el.closest(ROW)));
    return row;
};

// Rows that cannot hold the next control, one rect each, so their cards are never measured: those a screen or more away,
// those behind the focus, every row past the first one up or down, and for a sideways move every row but the focus's own.
const ruledOut = (root: ParentNode, cur: Element | null | undefined, [dx, dy]: [number, number]) => {
    const own = cur?.closest(ROW);
    const c = cur?.getBoundingClientRect();
    const out = new Set<Element | null>();
    pending = false;
    let first: Element | undefined;
    let gap = Infinity;
    for (const row of root.querySelectorAll(ROW)) {
        if (row === own) continue;
        const r = row.getBoundingClientRect();
        // A screen from the focus, not from the window: behind a held key the page glides rows late, and the next row may lie far below it.
        const far = c ? r.bottom < c.top - window.innerHeight || r.top > c.bottom + window.innerHeight : r.bottom < -window.innerHeight || r.top > 2 * window.innerHeight;
        if (far || (c && (dx ? own : dy > 0 ? r.bottom <= c.top : r.top >= c.bottom))) out.add(row);
        else if (c && !dx) {
            const g = dy > 0 ? r.top - c.top : c.bottom - r.bottom;
            if (g >= gap) out.add(row);
            else {
                if (first) out.add(first);
                [first, gap] = [row, g];
            }
        }
    }
    // The next row up or down is still filling, with no card yet: the move waits for it instead of jumping past it.
    pending = !!first && first.matches('[data-filling]') && !first.querySelector(TARGETS);
    // A lone control past that row (a button under the next one) is not nearer than the row's cards, however centred it stands.
    const fr = first?.getBoundingClientRect();
    beyond = fr ? (el) => !rowOf(el) && (dy > 0 ? el.getBoundingClientRect().top >= fr.bottom : el.getBoundingClientRect().bottom <= fr.top) : () => false;
    return out;
};
let pending = false;
let beyond: (el: Element) => boolean = () => false;

// shortcut: a sideways move within a row measures only its DOM neighbours, as a row lays its cards out in order; a wrapping grid wider than this would miss the line below.
const WINDOW = 8;
const neighbours = (row: Element, cur: Element) => {
    const list = [...row.querySelectorAll<HTMLElement>(TARGETS)];
    const i = list.indexOf(cur as HTMLElement);
    return list.slice(Math.max(0, i - WINDOW), i + WINDOW + 1);
};

/** Where `el` will stand once its row has glided to its target (glide.ts): a row mid-glide, or left at another scrollLeft, must not skew which card lies above. */
const settled = (el: Element) => {
    const r = el.getBoundingClientRect();
    const row = el.closest('.scroller');
    const ahead = row ? heading(row).x - row.scrollLeft : 0;
    return { left: r.left - ahead, right: r.right - ahead, top: r.top, bottom: r.bottom, width: r.width, height: r.height };
};

/** On screen: inside the window and, for a card, inside its row's box rather than scrolled out of it. */
const shown = (el: HTMLElement) => {
    const r = settled(el);
    const box = el.closest('.scroller')?.getBoundingClientRect() ?? { left: 0, right: window.innerWidth, top: 0, bottom: window.innerHeight };
    const x = r.left + r.width / 2;
    const y = r.top + r.height / 2;
    return x > Math.max(0, box.left) && x < Math.min(window.innerWidth, box.right) && y > Math.max(0, box.top) && y < Math.min(window.innerHeight, box.bottom);
};

/** Two controls this close along the move stand on the same line: alignment chooses between them. */
const LINE = 12;

/** The first control met in `dir`, by the gap between edges; among those on that same line, the best aligned. */
function nearest(cur: HTMLElement, items: HTMLElement[], [dx, dy]: [number, number], anyLine = false): HTMLElement | undefined {
    // Visibility is checked only on a control about to win: checking every one cost more than the measuring.
    // Across lines (`anyLine`) it must also be on screen: a card scrolled out of another row is not where the eye goes.
    const c = settled(cur);
    const found: { el: HTMLElement; gap: number; off: number }[] = [];
    for (const el of items) {
        if (el === cur || el.contains(cur) || cur.contains(el)) continue;
        const r = settled(el);
        // The target's centre must lie beyond the current one's in the direction pressed.
        const along = dx ? dx * (r.left + r.width / 2 - (c.left + c.width / 2)) : dy * (r.top + r.height / 2 - (c.top + c.height / 2));
        // Half the smaller size: a neighbour on the same line, a pixel lower, is not below.
        if (along <= (dx ? Math.min(c.width, r.width) : Math.min(c.height, r.height)) / 2) continue;
        const across = dx ? Math.max(0, r.top - c.bottom, c.top - r.bottom) : Math.max(0, r.left - c.right, c.left - r.right);
        // Left and right try the current line first; only when it ends there do they look above and below.
        // The fixed header is a line of its own, even over a card scrolled beneath it.
        if ((dx && across > 0 && !anyLine) || (dx && !el.closest('header') !== !cur.closest('header'))) continue;
        // Up or down, a control's sideways offset counts too: the field under the current one beats a sidebar link a few pixels lower.
        const gap = Math.max(0, dx ? (dx > 0 ? r.left - c.right : c.left - r.right) : dy > 0 ? r.top - c.bottom : c.top - r.bottom) + (!dx && !rowOf(cur) && !rowOf(el) ? across : 0);
        // Among cards equally near, the one whose centre lies straight ahead wins, never the first in DOM order.
        const off = across + (dx ? Math.abs(r.top + r.height / 2 - (c.top + c.height / 2)) : Math.abs(r.left + r.width / 2 - (c.left + c.width / 2))) / 100;
        found.push({ el, gap, off });
    }
    found.sort((a, b) => a.gap - b.gap);
    let line = Infinity;
    let best: (typeof found)[number] | undefined;
    for (const f of found) {
        if (f.gap > line + LINE) break;
        if (!near(f.el) || (anyLine && !shown(f.el))) continue;
        line = Math.min(line, f.gap);
        if (!best || f.off < best.off) best = f;
    }
    return best?.el;
}

const follow = (el: HTMLElement, repeat: boolean) => {
    // The arrows drive a keyboard as a remote, on every layout: the page glides and the cursor slides.
    const glide = !el.closest(LAYERS);
    // Measured before the focus moves: after it, every read would restyle the cards it leaves and enters.
    if (glide) aimAt(el);
    // On TV a focused text field opens the on-screen keyboard: arrows only land on it, Enter opens it for typing.
    if (isTv() && isField(el) && !(el as HTMLInputElement).readOnly) {
        (el as HTMLInputElement).readOnly = true;
        el.dataset.navLocked = '';
        el.addEventListener('blur', () => unlock(el), { once: true });
    }
    el.focus({ preventScroll: true });
    if (glide) return;
    // A held key moves at once: queued smooth scrolls would lag behind the focus.
    const smooth = !repeat && localPref('enableSmoothScroll', 'true') !== 'false';
    el.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: smooth ? 'smooth' : 'auto' });
};

/** The width a focused card opens to (card.css): max(frame height * 16/9, 1.3 * card width). */
export const popWidth = (card: HTMLElement) => {
    const frame = card.dataset.shape && card.dataset.shape !== 'banner' ? card.querySelector<HTMLElement>('.card-frame') : null;
    return frame ? Math.max((frame.offsetHeight * 16) / 9, 1.3 * card.offsetWidth) : card.offsetWidth;
};

/** On TV the page and its rows glide toward targets (glide.ts): reckoned from where they are heading, a held key never queues scrolls. */
const aimAt = (el: HTMLElement) => {
    const r = el.getBoundingClientRect();
    const row = el.closest<HTMLElement>('.scroller');
    let dx = 0;
    if (row) {
        const box = row.getBoundingClientRect();
        const now = { x: row.scrollLeft, y: row.scrollTop };
        const to = heading(row);
        // The card's place once the row reaches its current target, and once the focused card before it no longer makes room for its panel.
        const card = el.closest<HTMLElement>('.scroller > [data-pops]');
        const lead = document.activeElement?.closest<HTMLElement>('.scroller > [data-pops]');
        const room = card && lead && lead !== card && lead.parentElement === row && lead.compareDocumentPosition(card) & Node.DOCUMENT_POSITION_FOLLOWING ? popWidth(lead) - lead.offsetWidth : 0;
        const left = card ? card.offsetLeft - room - to.x : r.left - box.left - (to.x - now.x);
        const pad = Math.min(r.width / 2, box.width / 8);
        // To the right the whole panel stays on screen, the gap and the whole next card, to show the list goes on.
        const next = card?.nextElementSibling as HTMLElement | null | undefined;
        const need = card ? left + popWidth(card) + (next ? next.offsetLeft - card.offsetLeft - card.offsetWidth + next.offsetWidth : 0) : left + r.width + pad;
        if (left < pad) dx = left - pad;
        else if (need > box.width) dx = Math.min(need - box.width, left - pad);
        if (dx) glideTo(row, to.x + dx, to.y);
    }
    const frame = scroller();
    const view = frame instanceof Element ? { top: frame.getBoundingClientRect().top, h: frame.clientHeight, at: frame.scrollTop } : { top: 0, h: window.innerHeight, at: window.scrollY };
    const page = heading(frame);
    // The header goes back to the top; anything else is centred, as webOS's scrollIntoView left the top row half under the header.
    // `data-nav-align="bottom"` puts the control at the foot of the screen instead: what stands above it stays in sight.
    const top = el.closest('header')
        ? 0
        : el.dataset.navAlign === 'bottom'
          ? Math.max(0, view.at + r.bottom - view.top - view.h + 24)
          : view.at + r.top - view.top + r.height / 2 - view.h / 2;
    glideTo(frame, page.x, top);
};

const unlock = (el: HTMLElement) => {
    (el as HTMLInputElement).readOnly = false;
    delete el.dataset.navLocked;
};

let moving = false;
// A held arrow moves at most this often, so the eye can follow the cursor.
const REPEAT_MS = 150;
let lastMove = 0;
/** When the remote last moved the focus: work that can wait skips that frame, so a move and a batch of cards never share one. */
export const movedAt = () => lastMove;
// Whether the last move came from a held key: what it opens and folds goes at once, as the page's own scroll does.
let held = false;
export const isHeld = () => held;
function onKey(e: KeyboardEvent) {
    // The player reads its own keys; only the arrows that move the focus through its shown OSD come here.
    const inPlayer = location.pathname.endsWith('/play');
    const target = e.target as HTMLElement | null;
    const onShownControl = !!target?.closest('[data-nav]') && getComputedStyle(target!).visibility !== 'hidden';
    if (e.defaultPrevented || (inPlayer && !isTv() && !onShownControl)) return;
    if (e.key === 'Backspace' || e.key === 'Escape') {
        if (inPlayer || isField(target) || target?.isContentEditable) return;
        const layer = topLayer();
        if (layer) closeLayer(layer, e);
        else router.back();
        return;
    }
    if (e.key === 'Enter' && target?.dataset.navLocked !== undefined) {
        e.preventDefault();
        unlock(target);
        // The same press would otherwise submit the form, empty, through its keypress.
        const swallow = (k: Event) => k.preventDefault();
        target.addEventListener('keypress', swallow);
        setTimeout(() => target.removeEventListener('keypress', swallow));
        target.blur();
        target.focus();
        return;
    }
    // Enter ticks a checkbox or a switch, or opens a file picker's label, the way a click does; buttons and links already answer it.
    if (e.key === 'Enter' && ((target instanceof HTMLInputElement && (target.type === 'checkbox' || target.type === 'radio')) || target instanceof HTMLLabelElement)) {
        e.preventDefault();
        target.click();
        return;
    }
    const dir = DIRS[e.key];
    // A slider keeps its sideways arrows: they move its value.
    if (dir?.[0] && (target?.getAttribute('role') === 'slider' || (target instanceof HTMLInputElement && target.type === 'range'))) return;
    // Arrows leave a closed select instead of changing its value; Enter opens its list.
    if (!dir || (isField(target) && target?.dataset.navLocked === undefined && dir[0] && !atEdge(target!, dir[0]))) return;
    e.preventDefault();
    // One move per frame: a held key on a slow TV must not pile up layouts.
    if (moving || (e.repeat && e.timeStamp - lastMove < REPEAT_MS)) return;
    // A held key waits for the page to come within a quarter screen: the ring holds the centre, but the cards under it must not fall far behind.
    const frame = scroller();
    if (e.repeat && isTv() && Math.abs(heading(frame).y - (frame instanceof Element ? frame.scrollTop : window.scrollY)) > window.innerHeight / 4) return;
    lastMove = e.timeStamp;
    held = e.repeat;
    moving = true;
    requestAnimationFrame(() => (moving = false));
    const root = scope();
    const active = document.activeElement as HTMLElement | null;
    // A control moved in the page (a list re-ordering its entries) drops the focus to the body: the move goes on from it, not from the top.
    const was = active && active !== document.body ? active : last;
    const cur = was?.isConnected && root.contains(was) && was.matches(TARGETS) && near(was) ? was : undefined;
    const all = [...root.querySelectorAll<HTMLElement>(TARGETS)];
    // Up from the page reaches the fixed header only once nothing of the page lies above: over the page, it stands nearer than the row above.
    const up = dir[1] < 0 && !!cur?.closest('main');
    const among = (skip: Set<Element | null>) => all.filter((el) => !skip.has(rowOf(el)) && !(up && el.closest('header')) && !beyond(el));
    // Only what lies on screen in that direction counts, never the document order.
    // Left or right with nothing on this line takes the nearest control that way above or below (a season list starting left of the buttons).
    const own = cur?.closest(ROW);
    const skip = cur && !(dir[0] && own) ? ruledOut(root, cur, dir) : undefined;
    // The next row up or down still waits for its first card: the move waits too, rather than jump past it.
    const next = cur
        ? skip && dir[1] && pending
            ? undefined
            : (nearest(cur, skip ? among(skip) : neighbours(own!, cur), dir) ??
          // The end of a row of cards stops the move: it never jumps to a row above or below.
          (dir[0] ? (own?.matches('.scroller') ? undefined : nearest(cur, among(ruledOut(root, undefined, dir)), dir, true)) : nearest(cur, among(ruledOut(root, undefined, dir)), dir)) ??
          (up ? nearest(cur, all.filter((el) => el.closest('header')), dir) : undefined))
        : (firstOnScreen() ?? all.find(near));
    if (next) follow(next, e.repeat);
    // On TV, Left with nothing further left anywhere opens the side drawer, as the remote has no other way to it.
    else if (isTv() && dir[0] < 0 && !topLayer()) document.querySelector<HTMLElement>('[data-drawer-open]')?.click();
    // And Right closes it again (AppShell listens), handing the focus back to the page.
    else if (isTv() && dir[0] > 0 && topLayer()?.matches('[data-drawer]')) refocus(topLayer()!);
}
document.addEventListener('keydown', onKey);

/**
 * Called on every page change: arrows already work everywhere once this module is loaded; this only gives a remote,
 * which has no pointer, the page's main action, as jellyfin-web's autoFocuser does. Pages fill in after their fetch: wait up to 0.5 s for it, then take the first control that is not a text field.
 */
/** Where the focus starts from nothing, on TV as on a computer: the page's first control on screen, the header left out. */
function firstOnScreen() {
    // A page outside the app's shell (the login) has no inner main: its whole body then.
    const page = document.querySelector('main main') ?? document;
    return [...page.querySelectorAll<HTMLElement>(TARGETS)].find((el) => {
        if (!near(el) || isField(el)) return false;
        const r = el.getBoundingClientRect();
        return r.bottom > 0 && r.top < window.innerHeight;
    });
}

let timer = 0;
// Any key or click since the page changed: from then on the focus is the user's.
let pressed = false;
// On window: handlers there (the player's) stop the keys they take before they reach the document.
window.addEventListener('keydown', () => (pressed = true), true);
// The cursor answers the arrows (a remote's or a keyboard's) only; a mouse or a finger drives the page as anywhere else:
// `data-pointer` hides the ring and the focus outline until the next arrow (Chrome 61 has no :focus-visible).
// `data-keys`: the arrows hold the page, the mouse is ignored there (shell.css) until it moves.
const flags = document.documentElement.dataset;
// The mouse taking over leaves nothing focused: the ring's element would keep its focus look.
const pointing = () => {
    if (!('pointer' in flags)) (document.activeElement as HTMLElement | null)?.blur();
    flags.pointer = '';
    delete flags.keys;
};
window.addEventListener('keydown', (e) => e.key in DIRS && (delete flags.pointer, (flags.keys = '')), true);
window.addEventListener('pointerdown', () => ((pressed = true), pointing()), true);
window.addEventListener('wheel', pointing, { capture: true, passive: true });
// A move without displacement (a layout change under a still mouse) is not the mouse taking over.
window.addEventListener('pointermove', (e) => (e.movementX || e.movementY) && pointing(), { capture: true, passive: true });
let navPath = '';
export function installNav(url: string) {
    // A visit that keeps its page (a search being typed, a filter) must leave the focus where it is.
    const path = url.split('?')[0];
    if (path === navPath) return;
    navPath = path;
    // Here, not at import: the layout preference is per user, known only once the page's props are read.
    installCursor();
    clearTimeout(timer);
    stopGlides();
    pressed = false;
    // Counted in time, not ticks: webOS slows a page's timers to one a second at times.
    const start = performance.now();
    const autofocus = () => {
        const waited = performance.now() - start;
        const active = document.activeElement;
        // Until the user presses a key, a control loaded higher up takes the focus over: rows arrive in any order.
        // Not 'until the focus moves': a control of the page left behind can hold it a moment, then drop it to the body.
        if (pressed) return;
        const el = document.querySelector<HTMLElement>('[data-autofocus]') ?? (waited < 500 ? undefined : firstOnScreen());
        if (el && el !== active) {
            // In the webOS app the page sits in an iframe: until the page asks for the focus, no key reaches it.
            window.focus();
            el.focus({ preventScroll: true });
            scroller().scrollTo(0, 0);
        }
        if (waited < 3000) timer = window.setTimeout(autofocus, 100);
    };
    if (isTv()) autofocus();
}
