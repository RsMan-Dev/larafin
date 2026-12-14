import { localPref } from '../lib/prefs';

// TV motion runs on the compositor: the browser's own smooth scroll moves the page and its rows, a CSS transition moves the cursor,
// so a busy main thread (cards being built, a garbage collection) never stops what the eye follows.
type Box = Element | Window;
const scrolls = new Map<Box, { x: number; y: number; at: number }>();
const pos = (box: Box) => (box === window ? { x: window.scrollX, y: window.scrollY } : { x: (box as Element).scrollLeft, y: (box as Element).scrollTop });
const max = (box: Box) =>
    box === window
        ? { x: document.documentElement.scrollWidth - window.innerWidth, y: document.documentElement.scrollHeight - window.innerHeight }
        : { x: (box as Element).scrollWidth - (box as Element).clientWidth, y: (box as Element).scrollHeight - (box as Element).clientHeight };
const clamp = (v: number, hi: number) => Math.max(0, Math.min(v, hi));
const smooth = () => localPref('enableSmoothScroll', 'true') !== 'false';

/** Where `box` is heading: its target while it glides, else where it stands. */
export const heading = (box: Box) => scrolls.get(box) ?? pos(box);

/** A new page drops the previous page's scroll targets. */
export const stopGlides = () => scrolls.clear();

export function glideTo(box: Box, x: number, y: number) {
    const m = max(box);
    const to = { x: clamp(x, m.x), y: clamp(y, m.y) };
    const p = pos(box);
    if (Math.abs(to.x - p.x) < 1 && Math.abs(to.y - p.y) < 1) return void scrolls.delete(box);
    scrolls.set(box, { ...to, at: performance.now() });
    box.scrollTo({ left: to.x, top: to.y, behavior: smooth() ? 'smooth' : 'auto' });
}

// A target is reached once a scroll lands on it. scrollend says so without reading the offset on every scroll event,
// which would force a layout each time; Chrome 61 has none and compares.
const ends = 'onscrollend' in window;
const boxOf = (e: Event) => (e.target === document ? window : (e.target as Element));
const arrived = (e: Event) => {
    const box = boxOf(e);
    const t = scrolls.get(box);
    if (!t) return false;
    if (ends) return true;
    const p = pos(box);
    if (Math.abs(t.x - p.x) < 1 && Math.abs(t.y - p.y) < 1) {
        scrolls.delete(box);
        kick();
    }
    return true;
};

// One ring, as Netflix's cursor, laid out among the content around its control.
const ring = document.createElement('div');
ring.className = 'nav-cursor';
let focused: HTMLElement | null = null;
let shown = false;

// A control about to take the focus (webOS refuses it while a drawer slides in): the ring rides it meanwhile.
let aimed: HTMLElement | null = null;
let aimEnd = 0;
export function aim(el: HTMLElement | null, ms = 600) {
    aimed = el;
    aimEnd = performance.now() + ms;
    kick();
}

function place() {
    frame = 0;
    const riding = !!aimed?.isConnected && performance.now() < aimEnd;
    const el = riding ? aimed : focused?.isConnected && document.activeElement === focused ? focused : null;
    // A hidden control (the player's OSD faded out) shows no ring.
    if (!el || getComputedStyle(el).visibility === 'hidden') {
        ring.style.opacity = '0';
        shown = false;
        return;
    }
    // `data-cursor-box="<id>"` on the control or an ancestor: a panel grown over it (an extension's preview) takes the ring, the focus stays.
    const named = el.closest<HTMLElement>('[data-cursor-box]')?.dataset.cursorBox;
    // A card's link laid over the whole card (picture and caption) rings its picture only.
    const box = (named && document.getElementById(named)) || el.querySelector<HTMLElement>('.card-frame, [data-cursor]') || (el.matches('.group > .focusable') && el.parentElement!.querySelector<HTMLElement>('.card-frame')) || el;
    // The ring is content of the nearest box that scrolls or stays put (a row, a dialog's list, the fixed header), else of the page:
    // every scroll carries it as it carries its control, with no reckoning. A box mid-way through its own opening transform
    // (a card's panel) is taken by layout, not by its rect.
    const op = box.offsetParent && getComputedStyle(box).transform !== 'none' ? box.offsetParent : null;
    const o = op?.getBoundingClientRect();
    const r = op && o ? new DOMRect(o.left + op.clientLeft + box.offsetLeft, o.top + op.clientTop + box.offsetTop, box.offsetWidth, box.offsetHeight) : box.getBoundingClientRect();
    if (el !== hostOf) [host, hostOf] = [frameOf(el), el];
    const h = host === document.body ? new DOMRect(-window.scrollX, -window.scrollY) : host.getBoundingClientRect();
    // Its control may still be moving (a card widening for its panel): it is measured again each frame for a while.
    if (performance.now() < followEnd) kick();
    // Appearing, or moving into a dialog: no slide from the old place.
    const layer = el.closest('dialog');
    const jump = !shown || ringLayer !== layer || riding || !smooth() || !r.width || !r.height;
    // While glides carry its control, the ring waits on screen where they will bring it: carried by them, it would reach the
    // control first and then ride back with it. It goes back among the content once they land.
    let rx = 0;
    let ry = 0;
    for (const [b, g] of scrolls) {
        if (!(b === window ? !pinned : b === host || (b as Element).contains(host))) continue;
        const p = pos(b);
        rx += g.x - p.x;
        ry += g.y - p.y;
    }
    const wait = !jump && Math.abs(rx) + Math.abs(ry) >= 1;
    const into = wait ? (layer as HTMLElement | null) ?? document.body : host;
    const fixed = wait ? 'fixed' : '';
    const to = wait
        ? { x: r.left - rx, y: r.top - ry, w: r.width, h: r.height }
        : { x: r.left - h.left - host.clientLeft + host.scrollLeft, y: r.top - h.top - host.clientTop + host.scrollTop, w: r.width, h: r.height };
    const moved = ring.parentNode !== into || ring.style.position !== fixed;
    if (jump || moved || Math.abs(to.x - at.x) + Math.abs(to.y - at.y) + Math.abs(to.w - at.w) + Math.abs(to.h - at.h) >= 1) {
        // FLIP: read where the ring is seen, lay it on its control, then play the difference back to nothing. A change of size
        // alone (the same control growing) needs no slide.
        const was = jump || !ring.isConnected || (el === ringOf && !moved) ? null : ring.getBoundingClientRect();
        ringOf = el;
        if (ring.parentNode !== into) into.appendChild(ring);
        ringLayer = layer;
        ring.style.borderRadius = getComputedStyle(box).borderRadius;
        Object.assign(ring.style, { position: fixed, left: `${to.x}px`, top: `${to.y}px`, width: `${to.w}px`, height: `${to.h}px`, opacity: '1' });
        if (jump) slide?.cancel();
        if (was && ring.animate) {
            slide?.cancel();
            const now = ring.getBoundingClientRect();
            // Played by the compositor: a busy main thread never stops it, and the scrolls carry it with its control.
            slide = ring.animate(
                [{ transform: `translate(${was.left - now.left}px, ${was.top - now.top}px) scale(${was.width / to.w}, ${was.height / to.h})` }, { transform: 'none' }],
                { duration: SLIDE_MS, easing: 'ease-out' },
            );
        }
        at = to;
    }
    shown = true;
    if (riding) kick();
}
// The nearest box the ring lives in, made its frame if it was not positioned.
function frameOf(el: Element): HTMLElement {
    for (let p = el.parentElement; p && p !== document.body; p = p.parentElement) {
        const s = getComputedStyle(p);
        if (p.tagName !== 'DIALOG' && !/fixed|sticky/.test(s.position) && !/auto|scroll/.test(s.overflowX + s.overflowY)) continue;
        if (s.position === 'static') p.style.position = 'relative';
        pinned = p.tagName === 'DIALOG' || s.position === 'fixed' || !!p.closest('dialog, header');
        return p;
    }
    pinned = false;
    return document.body;
}
let host: HTMLElement = document.body;
let hostOf: Element | null = null;
let ringOf: Element | null = null;
// The ring's box stays put as the page scrolls (a dialog, the fixed header).
let pinned = false;
let followEnd = 0;
const follow = () => {
    followEnd = performance.now() + 700;
    kick();
};
// Where the ring was sent last, the layer it is drawn in, and its slide.
const SLIDE_MS = 140;
let at = { x: 0, y: 0, w: 0, h: 0 };
let ringLayer: Element | null = null;
let slide: Animation | null = null;

let frame = 0;
function kick() {
    if (!frame) frame = requestAnimationFrame(place);
}

/** Turns the cursor on: it follows every focus change and every change of layout. */
let installed = false;
export function installCursor() {
    if (installed) return;
    installed = true;
    document.addEventListener('focusin', (e) => {
        focused = e.target as HTMLElement;
        aimed = null;
        follow();
    });
    document.addEventListener('focusout', () => setTimeout(kick));
    // Capture: a row scrolling sideways does not bubble its scroll to the document. Scrolls carry the ring: only Chrome 61 hears them, to know a glide landed.
    if (!ends) document.addEventListener('scroll', arrived, { capture: true, passive: true });
    // A glide cut short by the next one ends too: that one's target stays, unless a pointer stopped it since.
    if (ends)
        document.addEventListener(
            'scrollend',
            (e) => {
                const box = boxOf(e);
                const t = scrolls.get(box);
                const p = pos(box);
                if (t && ((Math.abs(t.x - p.x) < 1 && Math.abs(t.y - p.y) < 1) || performance.now() - t.at > 100)) {
                    scrolls.delete(box);
                    kick();
                }
            },
            { capture: true, passive: true },
        );
    window.addEventListener('resize', kick);
    // A control fading out or sliding in moves without a scroll: its transition's end shows where it settled.
    document.addEventListener('transitionend', (e) => e.target !== ring && follow(), true);
    // A click that adds or removes content shifts the layout without any scroll; so does an image arriving.
    // Not attributes: the ring's own style changes and would keep it busy. Not inside a row: cards appended at its end,
    // a badge or a title filled in a card move no card, and measuring after each would force a layout per frame while rows fill.
    const shifts = (ms: MutationRecord[]) => ms.some((m) => !(m.target instanceof Element ? m.target : m.target.parentElement)?.closest('.scroller'));
    new MutationObserver((ms) => shifts(ms) && kick()).observe(document.body, { childList: true, subtree: true, characterData: true });
    // Not a picture in a row: its card's frame keeps its size, and measuring at each of them forced a style pass per poster.
    document.addEventListener('load', (e) => !(e.target as Element).closest?.('.scroller') && kick(), true);
    // A row above filling grows the page and shifts the focused card down, with no mutation the observer above reports.
    if (window.ResizeObserver) new ResizeObserver(kick).observe(document.body);
}
