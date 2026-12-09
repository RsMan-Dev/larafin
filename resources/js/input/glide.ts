import { localPref } from '../lib/prefs';

// TV motion: scroll positions and the focus cursor ease toward their targets in one frame loop, so a held arrow only moves targets.
type Box = Element | Window;
const scrolls = new Map<Box, { x: number; y: number }>();
const pos = (box: Box) => (box === window ? { x: window.scrollX, y: window.scrollY } : { x: (box as Element).scrollLeft, y: (box as Element).scrollTop });
const max = (box: Box) =>
    box === window
        ? { x: document.documentElement.scrollWidth - window.innerWidth, y: document.documentElement.scrollHeight - window.innerHeight }
        : { x: (box as Element).scrollWidth - (box as Element).clientWidth, y: (box as Element).scrollHeight - (box as Element).clientHeight };
const clamp = (v: number, hi: number) => Math.max(0, Math.min(v, hi));

/** Where `box` is heading: its target while it glides, else where it stands. */
export const heading = (box: Box) => scrolls.get(box) ?? pos(box);

/** A new page drops the previous page's scroll targets. */
export const stopGlides = () => scrolls.clear();

export function glideTo(box: Box, x: number, y: number) {
    const m = max(box);
    scrolls.set(box, { x: clamp(x, m.x), y: clamp(y, m.y) });
    kick();
}

// One ring drawn above everything, so a list's overflow never crops it, as Netflix's cursor.
const ring = document.createElement('div');
ring.className = 'nav-cursor';
let focused: HTMLElement | null = null;
let at: { x: number; y: number; w: number; h: number } | null = null;
// Scroll offsets under the cursor last frame: the ring moves with scrolled content at once, only its own moves ease.
let under: { row: Element | null; wx: number; wy: number; rx: number; ry: number } | null = null;
const offsets = (el: HTMLElement) => {
    const row = el.closest('.scroller');
    return { row, wx: window.scrollX, wy: window.scrollY, rx: row?.scrollLeft ?? 0, ry: row?.scrollTop ?? 0 };
};

// A control about to take the focus (webOS refuses it while a drawer slides in): the ring rides it meanwhile.
let aimed: HTMLElement | null = null;
let aimEnd = 0;
export function aim(el: HTMLElement | null, ms = 600) {
    aimed = el;
    aimEnd = performance.now() + ms;
    kick();
}

const target = () => {
    const el = aimed?.isConnected && performance.now() < aimEnd ? aimed : focused?.isConnected && document.activeElement === focused ? focused : null;
    // A hidden control (the player's OSD faded out) shows no ring.
    if (!el || getComputedStyle(el).visibility === 'hidden') return null;
    // `data-cursor-box="<id>"` on the control or an ancestor: a panel grown over it (an extension's preview) takes the ring, the focus stays.
    const named = el.closest<HTMLElement>('[data-cursor-box]')?.dataset.cursorBox;
    const box = (named && document.getElementById(named)) || el.querySelector<HTMLElement>('.card-frame') || el;
    const r = box.getBoundingClientRect();
    // A modal dialog sits in the top layer: the ring must live inside it to be seen.
    const host = el.closest('dialog') ?? document.body;
    if (ring.parentNode !== host) host.appendChild(ring);
    ring.style.borderRadius = getComputedStyle(box).borderRadius;
    return { x: r.left, y: r.top, w: r.width, h: r.height };
};

let frame = 0;
let last = 0;
let running = false;
function step(now: number) {
    frame = 0;
    // Frame-rate independent ease: 30 % of the way every 16.7 ms; no easing when smooth scrolling is off.
    const k = localPref('enableSmoothScroll', 'true') === 'false' ? 1 : 1 - Math.pow(0.7, Math.min(now - last, 100) / 16.7);
    last = now;
    let busy = false;
    scrolls.forEach((t, box) => {
        const p = pos(box);
        const done = Math.abs(t.x - p.x) < 1 && Math.abs(t.y - p.y) < 1;
        const x = done ? t.x : p.x + (t.x - p.x) * k;
        const y = done ? t.y : p.y + (t.y - p.y) * k;
        if (box === window) window.scrollTo(x, y);
        else {
            (box as Element).scrollLeft = x;
            (box as Element).scrollTop = y;
        }
        if (done) scrolls.delete(box);
        else busy = true;
    });
    const t = target();
    const riding = !!aimed && now < aimEnd;
    ring.style.opacity = t ? '1' : '0';
    if (t) {
        const o = offsets(riding ? aimed! : focused!);
        if (at && under) {
            // Into another row: only the page's own scroll carries the ring along.
            const same = under.row === o.row;
            const dx = o.wx - under.wx + (same ? o.rx - under.rx : 0);
            const dy = o.wy - under.wy + (same ? o.ry - under.ry : 0);
            at = { ...at, x: at.x - dx, y: at.y - dy };
        }
        under = o;
        const from = at ?? t;
        const lerp = (a: number, b: number) => (Math.abs(b - a) < 0.5 ? b : a + (b - a) * k);
        at = { x: lerp(from.x, t.x), y: lerp(from.y, t.y), w: lerp(from.w, t.w), h: lerp(from.h, t.h) };
        ring.style.transform = `translate(${at.x}px, ${at.y}px)`;
        ring.style.width = `${at.w}px`;
        ring.style.height = `${at.h}px`;
        busy ||= at.x !== t.x || at.y !== t.y || at.w !== t.w || at.h !== t.h;
    } else {
        at = null;
        under = null;
    }
    running = busy ||= riding;
    if (busy) kick();
}

function kick() {
    if (frame) return;
    // From rest the first frame eases from now, not from the last motion long ago.
    if (!running) last = performance.now() - 16.7;
    running = true;
    frame = requestAnimationFrame(step);
}

/** Turns the cursor on: it follows every focus change, scroll and resize. */
export function installCursor() {
    document.addEventListener('focusin', (e) => {
        focused = e.target as HTMLElement;
        aimed = null;
        kick();
    });
    document.addEventListener('focusout', () => setTimeout(kick));
    // Capture: a row scrolling sideways does not bubble its scroll to the document.
    document.addEventListener('scroll', kick, { capture: true, passive: true });
    window.addEventListener('resize', kick);
    // A control fading out or sliding in moves without a scroll: its transition's end shows where it settled.
    document.addEventListener('transitionend', kick, true);
    // A click that adds or removes content shifts the layout without any scroll; so does an image arriving.
    // Not attributes: the ring's own style changes every frame and would keep the loop running.
    new MutationObserver(kick).observe(document.body, { childList: true, subtree: true, characterData: true });
    // Not a picture in a row: its card's frame keeps its size, and measuring at each of them forced a style pass per poster.
    document.addEventListener('load', (e) => !(e.target as Element).closest?.('.scroller') && kick(), true);
}
