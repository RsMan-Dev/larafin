type Options = { handle: string; item: string; onDrop(from: number, to: number): void };
type Drag = { id: number; els: HTMLElement[]; from: number; to: number; y: number; scroll: number; tops: number[]; hs: number[] };

const EDGE = 40;
const STEP = 12;

/** Reorders the rows of `list` by dragging their handle (pointer or touch) or with Alt+Arrow; returns the cleanup. */
export function reorderable(list: HTMLElement, opts: Options): () => void {
    let drag: Drag | null = null;
    const rows = () => Array.from(list.querySelectorAll<HTMLElement>(opts.item));
    const rowOf = (t: Element) => t.closest(opts.item) as HTMLElement | null;

    const grip = (e: PointerEvent) => {
        const t = e.target as Element;
        const row = rowOf(t);
        return row && list.contains(row) && t.closest(opts.handle) ? row : null;
    };

    const reset = (d: Drag) => d.els.forEach((row) => { row.style.transform = ''; row.classList.remove('dragging'); });

    const down = (e: PointerEvent) => {
        const row = grip(e);
        if (!row || drag) return;
        const els = rows();
        const top0 = list.getBoundingClientRect().top - list.scrollTop;
        const from = els.indexOf(row);
        drag = {
            id: e.pointerId, els, from, to: from, y: e.clientY, scroll: list.scrollTop,
            tops: els.map((r) => r.getBoundingClientRect().top - top0),
            hs: els.map((r) => r.offsetHeight),
        };
        row.classList.add('dragging');
        (e.target as Element).setPointerCapture(e.pointerId);
    };

    const move = (e: PointerEvent) => {
        const d = drag;
        if (!d || e.pointerId !== d.id) return;
        const box = list.getBoundingClientRect();
        if (list.scrollHeight > list.clientHeight) {
            if (e.clientY < box.top + EDGE) list.scrollTop -= STEP;
            else if (e.clientY > box.bottom - EDGE) list.scrollTop += STEP;
        }
        const { from, els, tops, hs } = d;
        const off = e.clientY - d.y + list.scrollTop - d.scroll;
        const c = tops[from] + hs[from] / 2 + off;
        let to = from;
        while (to < els.length - 1 && c > tops[to + 1] + hs[to + 1] / 2) to++;
        while (to > 0 && c < tops[to - 1] + hs[to - 1] / 2) to--;
        d.to = to;
        els.forEach((row, j) => {
            let shift = 0;
            if (j === from) shift = off;
            else if (from < to && j > from && j <= to) shift = -hs[from];
            else if (to < from && j >= to && j < from) shift = hs[from];
            row.style.transform = shift ? `translateY(${shift}px)` : '';
        });
    };

    const up = (e: PointerEvent) => {
        const d = drag;
        if (!d || e.pointerId !== d.id) return;
        drag = null;
        reset(d);
        if (d.to !== d.from) opts.onDrop(d.from, d.to);
    };

    // Set before the touch starts: touch-action is read when the touch begins, not at pointerdown.
    const over = (e: PointerEvent) => {
        const h = (e.target as Element).closest(opts.handle) as HTMLElement | null;
        if (h && list.contains(h)) h.style.touchAction = 'none';
    };

    const key = (e: KeyboardEvent) => {
        const els = rows();
        const dir = e.key === 'ArrowUp' ? -1 : e.key === 'ArrowDown' ? 1 : 0;
        const i = els.indexOf(rowOf(e.target as Element) as HTMLElement);
        if (!e.altKey || !dir || i < 0 || i + dir < 0 || i + dir >= els.length) return;
        e.preventDefault();
        opts.onDrop(i, i + dir);
    };

    list.addEventListener('pointerdown', down);
    list.addEventListener('pointermove', move);
    list.addEventListener('pointerup', up);
    list.addEventListener('pointercancel', up);
    list.addEventListener('pointerover', over);
    list.addEventListener('keydown', key);

    return () => {
        list.removeEventListener('pointerdown', down);
        list.removeEventListener('pointermove', move);
        list.removeEventListener('pointerup', up);
        list.removeEventListener('pointercancel', up);
        list.removeEventListener('pointerover', over);
        list.removeEventListener('keydown', key);
        if (drag) reset(drag);
        drag = null;
    };
}
