import { localPref } from '../lib/prefs';

// TV motion runs on the compositor: the browser's own smooth scroll moves the page and its rows, a CSS transition moves the cursor,
// so a busy main thread (cards being built, a garbage collection) never stops what the eye follows.
type Box = Element | Window;
const scrolls = new Map<Box, { x: number; y: number }>();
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
    scrolls.set(box, to);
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
    if (Math.abs(t.x - p.x) < 1 && Math.abs(t.y - p.y) < 1) scrolls.delete(box);
    return true;
};

// One ring drawn above everything, so a list's overflow never crops it, as Netflix's cursor.
// Always in the viewport's coordinates: one frame of reference, so every change of place or shape slides.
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
    // A panel inside a row's card (card-pop) rides the card: the ring lives in it and scrolls with it on the compositor.
    const card = box !== el ? box.closest<HTMLElement>('.scroller > *') : null;
    const cr = card?.getBoundingClientRect();
    // A panel is measured where it will stand, not mid-way through its own opening transform: by layout size, not by its rect.
    const r = cr
        ? new DOMRect(cr.left + box.offsetLeft, cr.top + box.offsetTop, box.offsetWidth, box.offsetHeight)
        : box !== el && box.offsetParent === document.body
          ? new DOMRect(box.offsetLeft - window.scrollX, box.offsetTop - window.scrollY, box.offsetWidth, box.offsetHeight)
          : box.getBoundingClientRect();
    // A modal dialog sits in the top layer: the ring must live inside it to be seen.
    const layer = el.closest('dialog') ?? document.body;
    // The ring of a card's panel lives in the card, so a row or a page lagging behind its glide never leaves it over another card.
    const host = card ?? layer;
    const origin = cr ?? { left: 0, top: 0 };
    // Elsewhere the ring is fixed: it goes where the control will stand once the page has glided, and the page slides it in under it.
    const row = card ? null : el.closest('.scroller');
    const ahead = row ? heading(row).x - row.scrollLeft : 0;
    const down = !card && layer === document.body && !el.closest('header') ? heading(window).y - window.scrollY : 0;
    const x = r.left - origin.left - ahead;
    const y = r.top - origin.top - down;
    const to = { x, y, w: r.width, h: r.height };
    // Appearing, or moving into a dialog: no slide from the old place.
    const jump = !shown || ringLayer !== layer || riding || !smooth() || !to.w || !to.h;
    if (!jump && ring.parentNode === host && Math.abs(to.x - at.x) + Math.abs(to.y - at.y) + Math.abs(to.w - at.w) + Math.abs(to.h - at.h) < 1) return;
    // The slide starts where the ring is seen now, mid-slide included, in the new host's frame.
    const was = jump || !ring.isConnected ? null : (left ?? ring.getBoundingClientRect());
    left = null;
    if (ring.parentNode !== host) host.appendChild(ring);
    ringLayer = layer;
    ring.style.position = card ? 'absolute' : '';
    // Place and shape slide in one transform animation, run by the compositor: a width or height transition would need the busy main thread every frame.
    slide?.cancel();
    slide = null;
    ring.style.borderRadius = getComputedStyle(box).borderRadius;
    ring.style.width = `${to.w}px`;
    ring.style.height = `${to.h}px`;
    ring.style.transform = `translate(${x}px, ${y}px)`;
    ring.style.opacity = '1';
    if (was && ring.animate) {
        const from = { x: was.left - origin.left, y: was.top - origin.top };
        slide = ring.animate(
            [{ transform: `translate(${from.x}px, ${from.y}px) scale(${was.width / to.w}, ${was.height / to.h})` }, { transform: `translate(${x}px, ${y}px) scale(1, 1)` }],
            { duration: SLIDE_MS, easing: 'ease-out' },
        );
    }
    at = to;
    shown = true;
    if (riding) kick();
}
// Where the ring was sent last, in its host's frame, the layer it is drawn in, and its slide.
const SLIDE_MS = 140;
let at = { x: 0, y: 0, w: 0, h: 0 };
let ringLayer: Element | null = null;
let slide: Animation | null = null;
// Where the ring stood as the focus left its control: the control's card may shift once the next one takes the focus, and the ring with it.
let left: DOMRect | null = null;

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
        kick();
    });
    // Measured as the key goes down, while the focus still holds its control: in focusout no card has room for its panel, and reading the layout then clamps a row's scroll back.
    let pending: DOMRect | null = null;
    document.addEventListener('keydown', () => (pending = shown && ring.isConnected ? ring.getBoundingClientRect() : null), true);
    document.addEventListener('focusout', () => {
        left = pending;
        pending = null;
        setTimeout(kick);
    });
    // Capture: a row scrolling sideways does not bubble its scroll to the document. A glide's own scroll was already reckoned with;
    // only other scrolls (a dialog's list, a pointer, a fixed header over the page) move the ring.
    document.addEventListener(
        'scroll',
        (e) => {
            if (!arrived(e)) kick();
        },
        { capture: true, passive: true },
    );
    if (ends) document.addEventListener('scrollend', (e) => scrolls.delete(boxOf(e)), { capture: true, passive: true });
    window.addEventListener('resize', kick);
    // A control fading out or sliding in moves without a scroll: its transition's end shows where it settled.
    document.addEventListener('transitionend', (e) => e.target !== ring && kick(), true);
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
