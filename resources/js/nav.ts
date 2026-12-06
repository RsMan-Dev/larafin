import { localPref } from './components/organisms/Preferences/fields';

const DIRS: Record<string, [number, number]> = {
    ArrowUp: [0, -1],
    ArrowDown: [0, 1],
    ArrowLeft: [-1, 0],
    ArrowRight: [1, 0],
};

const isField = (el: EventTarget | null): boolean =>
    el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement;

const center = (el: Element): [number, number] => {
    const r = el.getBoundingClientRect();
    return [r.left + r.width / 2, r.top + r.height / 2];
};

/** The TV layout, chosen in the display preferences or, in auto, on a TV browser as jellyfin-web detects it. */
export const isTv = (): boolean => {
    const layout = localPref('layout', 'auto');
    return layout === 'tv' || ((layout === 'auto' || layout === 'experimental') && /\btv\b|tizen|web0s|webos|smart-?tv|xbox|\baft[a-z]/i.test(navigator.userAgent));
};

// The smooth-scroll preference only animates focus-follow scrolling, and only in the TV layout.
const follow = (el: HTMLElement) => {
    el.focus();
    el.scrollIntoView(
        isTv()
            ? { block: 'center', inline: 'center', behavior: localPref('enableSmoothScroll', 'false') === 'true' ? 'smooth' : 'auto' }
            : { block: 'nearest', inline: 'nearest' },
    );
};

/** Arrow-key focus navigation over every `[data-nav]` element; returns the listener remover. */
export function installNav(): () => void {
    // A remote has no pointer: on TV the page opens with its main action focused, as jellyfin-web's autoFocuser does.
    // Pages fill in after their fetch, so wait up to 2 s for the main action, then take the first control.
    let timer = 0;
    const autofocus = (tries: number) => {
        if (document.activeElement && document.activeElement !== document.body) return;
        const el =
            document.querySelector<HTMLElement>('[data-autofocus]') ??
            (tries ? null : document.querySelector<HTMLElement>('main [data-nav]'));
        if (el) el.focus();
        else if (tries) timer = window.setTimeout(() => autofocus(tries - 1), 100);
    };
    if (isTv()) autofocus(20);
    const onKey = (e: KeyboardEvent) => {
        if (e.key === 'Backspace' || e.key === 'Escape') {
            // An open <dialog> takes Escape for itself (cancel).
            if (!isField(e.target) && !document.querySelector('dialog[open]')) history.back();
            return;
        }
        const dir = DIRS[e.key];
        if (e.defaultPrevented) return;
        if (!dir || (isField(e.target) && (e.key === 'ArrowLeft' || e.key === 'ArrowRight'))) return;

        const items = [...document.querySelectorAll<HTMLElement>('[data-nav]')];
        const cur = items.find((el) => el === document.activeElement);
        e.preventDefault();
        if (!cur) {
            if (items[0]) follow(items[0]);
            return;
        }

        const [cx, cy] = center(cur);
        let best: HTMLElement | undefined;
        let score = Infinity;
        for (const el of items) {
            if (el === cur) continue;
            const [x, y] = center(el);
            const along = dir[0] * (x - cx) + dir[1] * (y - cy);
            if (along <= 0) continue;
            const across = Math.abs(dir[0] ? y - cy : x - cx);
            if (along + 2 * across < score) {
                score = along + 2 * across;
                best = el;
            }
        }
        if (best) follow(best);
    };
    document.addEventListener('keydown', onKey);
    return () => {
        clearTimeout(timer);
        document.removeEventListener('keydown', onKey);
    };
}
