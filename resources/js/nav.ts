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

/** Arrow-key focus navigation over every `[data-nav]` element; returns the listener remover. */
export function installNav(): () => void {
    const onKey = (e: KeyboardEvent) => {
        if (e.key === 'Backspace' || e.key === 'Escape') {
            if (!isField(e.target)) history.back();
            return;
        }
        const dir = DIRS[e.key];
        if (!dir || (isField(e.target) && (e.key === 'ArrowLeft' || e.key === 'ArrowRight'))) return;

        const items = [...document.querySelectorAll<HTMLElement>('[data-nav]')];
        const cur = items.find((el) => el === document.activeElement);
        e.preventDefault();
        if (!cur) {
            items[0]?.focus();
            items[0]?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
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
        if (best) {
            best.focus();
            best.scrollIntoView({ block: 'nearest', inline: 'nearest' });
        }
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
}
