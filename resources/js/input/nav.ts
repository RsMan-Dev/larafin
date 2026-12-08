import { localPref } from '../lib/prefs';
import { isTv } from '../hooks/appearance';

const DIRS: Record<string, [number, number]> = {
    ArrowUp: [0, -1],
    ArrowDown: [0, 1],
    ArrowLeft: [-1, 0],
    ArrowRight: [1, 0],
};

// Every control a remote must reach, not only the ones marked `data-nav`.
const TARGETS =
    '[data-nav]:not([disabled]), a[href], button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

const isField = (el: EventTarget | null): boolean =>
    el instanceof HTMLTextAreaElement || (el instanceof HTMLInputElement && !['checkbox', 'radio', 'range', 'button', 'submit'].includes(el.type));

/** The open dialog or popover holds the focus; otherwise the whole page. */
const scope = (): ParentNode => {
    const open = [...document.querySelectorAll<HTMLElement>('dialog[open], .popover')].filter((el) => el.getClientRects().length);
    return open[open.length - 1] ?? document;
};

const visible = (el: HTMLElement) => el.getClientRects().length > 0 && getComputedStyle(el).visibility !== 'hidden';

// A row remembers its last focused card, so coming back to it lands where the user left, as on Netflix.
const ROW = '.scroller, [data-row]';
const lastInRow = new WeakMap<Element, HTMLElement>();

/** The nearest control in `dir`: by the gap between edges, a sideways offset counting double. */
function nearest(cur: HTMLElement, items: HTMLElement[], [dx, dy]: [number, number]): HTMLElement | undefined {
    const c = cur.getBoundingClientRect();
    let best: HTMLElement | undefined;
    let score = Infinity;
    for (const el of items) {
        if (el === cur || el.contains(cur) || cur.contains(el)) continue;
        const r = el.getBoundingClientRect();
        // The target's centre must lie beyond the current one's in the direction pressed.
        const along = dx ? dx * (r.left + r.width / 2 - (c.left + c.width / 2)) : dy * (r.top + r.height / 2 - (c.top + c.height / 2));
        if (along <= 1) continue;
        const gap = Math.max(0, dx ? (dx > 0 ? r.left - c.right : c.left - r.right) : dy > 0 ? r.top - c.bottom : c.top - r.bottom);
        const across = dx ? Math.max(0, r.top - c.bottom, c.top - r.bottom) : Math.max(0, r.left - c.right, c.left - r.right);
        const s = gap + 2 * across + (across ? along / 4 : 0);
        if (s < score) {
            score = s;
            best = el;
        }
    }
    const row = best?.closest(ROW);
    const back = row && row !== cur.closest(ROW) ? lastInRow.get(row) : undefined;
    return back?.isConnected && visible(back) ? back : best;
}

const follow = (el: HTMLElement, repeat: boolean) => {
    const row = el.closest(ROW);
    if (row) lastInRow.set(row, el);
    // On TV a focused text field opens the on-screen keyboard: arrows only land on it, Enter opens it for typing.
    if (isTv() && isField(el) && !(el as HTMLInputElement).readOnly) {
        (el as HTMLInputElement).readOnly = true;
        el.dataset.navLocked = '';
        el.addEventListener('blur', () => unlock(el), { once: true });
    }
    el.focus({ preventScroll: true });
    // A held key moves at once: queued smooth scrolls would lag behind the focus.
    const smooth = isTv() && !repeat && localPref('enableSmoothScroll', 'true') !== 'false';
    el.scrollIntoView(
        isTv() ? { block: 'center', inline: 'nearest', behavior: smooth ? 'smooth' : 'auto' } : { block: 'nearest', inline: 'nearest' },
    );
};

const unlock = (el: HTMLElement) => {
    (el as HTMLInputElement).readOnly = false;
    delete el.dataset.navLocked;
};

let moving = false;
function onKey(e: KeyboardEvent) {
    if (e.defaultPrevented || location.pathname.endsWith('/play')) return;
    const target = e.target as HTMLElement | null;
    if (e.key === 'Backspace' || e.key === 'Escape') {
        // An open <dialog> takes Escape for itself (cancel).
        if (!isField(target) && !target?.isContentEditable && !document.querySelector('dialog[open]')) history.back();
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
    // Enter ticks a checkbox or a switch the way a click does; buttons and links already answer it.
    if (e.key === 'Enter' && target instanceof HTMLInputElement && (target.type === 'checkbox' || target.type === 'radio')) {
        e.preventDefault();
        target.click();
        return;
    }
    const dir = DIRS[e.key];
    if (!dir || (isField(target) && target?.dataset.navLocked === undefined && dir[0]) || target instanceof HTMLSelectElement) return;
    e.preventDefault();
    // One move per frame: a held key on a slow TV must not pile up layouts.
    if (moving) return;
    moving = true;
    requestAnimationFrame(() => (moving = false));
    const items = [...scope().querySelectorAll<HTMLElement>(TARGETS)].filter(visible);
    const cur = items.find((el) => el === document.activeElement);
    const next = cur ? nearest(cur, items, dir) : (items.find((el) => el.closest('main')) ?? items[0]);
    if (next) follow(next, e.repeat);
}
document.addEventListener('keydown', onKey);

/**
 * Called by a page on mount: arrows already work everywhere once this module is loaded; this only gives a remote,
 * which has no pointer, the page's main action, as jellyfin-web's autoFocuser does. Pages fill in after their fetch: wait up to 0.5 s for it, then take the first control that is not a text field.
 */
export function installNav(): () => void {
    let timer = 0;
    const autofocus = (tries: number) => {
        if (document.activeElement && document.activeElement !== document.body) return;
        // In the webOS app the page sits in an iframe: until something inside takes the focus, no key reaches it.
        const first = () =>
            [...document.querySelectorAll<HTMLElement>('main [data-nav]:not([disabled])'), ...document.querySelectorAll<HTMLElement>(TARGETS)].find(
                (el) => visible(el) && !isField(el),
            ) ?? null;
        const el = document.querySelector<HTMLElement>('[data-autofocus]') ?? (tries > 15 ? null : first());
        if (el) {
            // The webOS app's frame holds the keys until the page asks for them.
            window.focus();
            el.focus();
        }
        else if (tries) timer = window.setTimeout(() => autofocus(tries - 1), 100);
    };
    if (isTv()) autofocus(20);
    return () => clearTimeout(timer);
}
