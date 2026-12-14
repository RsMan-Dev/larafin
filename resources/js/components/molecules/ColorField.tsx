import { For, Show, createEffect, createSignal, on } from 'solid-js';
import { makeEventListener } from '@solid-primitives/event-listener';

// Colours that read well over a video: subtitle text and background.
const COLORS = ['#ffffff', '#e0e0e0', '#808080', '#404040', '#000000', '#ff0000', '#ff8000', '#ffff00', '#00ff00', '#00ffff', '#0080ff', '#0000ff', '#8000ff', '#ff00ff', '#8b4513', '#000080'];
const HEX = /^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/;
// Arrow steps as [x, y] signs: the remote moves the thumb by these.
const DIRS: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] };

// Chrome 61 has no #rrggbbaa: an alpha is drawn as rgba().
const css = (hex?: string | null) => {
    if (!hex || !HEX.test(hex)) return undefined;
    if (hex.length === 7) return hex;
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
    return `rgba(${r}, ${g}, ${b}, ${(parseInt(hex.slice(7), 16) / 255).toFixed(3)})`;
};

type Hsv = [number, number, number];
const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n));
const toHsv = (hex: string): Hsv => {
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
    const max = Math.max(r, g, b);
    const d = max - Math.min(r, g, b);
    const h = d === 0 ? 0 : (max === r ? (g - b) / d : max === g ? (b - r) / d + 2 : (r - g) / d + 4) * 60;
    return [(h + 360) % 360, max ? d / max : 0, max];
};
const fromHsv = (h: number, s: number, v: number) => {
    const f = (n: number) => {
        const k = (n + h / 60) % 6;
        return v - v * s * Math.max(0, Math.min(k, 4 - k, 1));
    };
    return '#' + [f(5), f(3), f(1)].map((c) => Math.round(c * 255).toString(16).padStart(2, '0')).join('');
};

/** A labelled colour: a chip and its hex value; Enter opens a palette, a hue bar and a free hex field. */
export default function ColorField(props: {
    label: string;
    value: string | null | undefined;
    help?: string;
    onInput: (value: string) => void;
}) {
    let root!: HTMLDivElement;
    let button!: HTMLButtonElement;
    let pop!: HTMLDivElement;
    const [open, setOpen] = createSignal(false);
    // What the hex field shows while it is typed in; null shows the value.
    const [draft, setDraft] = createSignal<string | null>(null);
    const [hue, setHue] = createSignal(0);
    const [editing, setEditing] = createSignal<'sv' | 'hue' | null>(null);
    const close = () => {
        setOpen(false);
        setEditing(null);
    };
    // The button takes the focus before the panel goes: the focused thumb or cell is removed with it.
    const dismiss = () => {
        button.focus();
        close();
    };
    const same = (c: string) => props.value?.slice(0, 7).toLowerCase() === c;
    const alpha = () => (props.value?.length === 9 ? props.value.slice(7) : '');
    const choose = (hex: string) => {
        dismiss();
        props.onInput(hex);
    };
    const openPanel = () => {
        setOpen(true);
        // The panel is rendered by now: the current colour takes the focus, else the first one.
        setTimeout(() => (pop.querySelector<HTMLElement>('[aria-current]') ?? pop.querySelector<HTMLElement>('button'))?.focus());
    };
    // A palette colour keeps the alpha of the current value.
    const pick = (c: string) => choose(c + alpha());

    const hsv = (): Hsv => (props.value && HEX.test(props.value) ? toHsv(props.value) : [0, 0, 0]);
    // A grey or black colour has no hue: the hue kept here moves only when the colour is set from outside.
    createEffect(on(() => props.value, () => {
        const [h, s, v] = hsv();
        if (s > 0 && v > 0 && fromHsv(hue(), s, v) !== (props.value ?? '').slice(0, 7).toLowerCase()) setHue(h);
    }));
    const setColor = (hex: string) => props.onInput(hex + alpha());
    const moveHue = (h: number) => {
        setHue(h);
        const [, s, v] = hsv();
        setColor(fromHsv(h, s, v));
    };
    const onSv = (e: PointerEvent) => {
        const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
        setColor(fromHsv(hue(), clamp((e.clientX - r.left) / r.width, 0, 1), 1 - clamp((e.clientY - r.top) / r.height, 0, 1)));
    };
    const onHue = (e: PointerEvent) => {
        const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
        moveHue(clamp((e.clientX - r.left) / r.width, 0, 1) * 360);
    };
    // Pointer capture keeps a drag on its square or bar, past the edge too.
    const drag = (move: (e: PointerEvent) => void) => (e: PointerEvent) => {
        const el = e.currentTarget as HTMLElement;
        if (e.type === 'pointerdown') el.setPointerCapture(e.pointerId);
        if (el.hasPointerCapture(e.pointerId)) move(e);
    };
    // Enter takes the thumb; taken, the arrows move it and no other key gets through (nav.ts would move the focus).
    const onKey = (kind: 'sv' | 'hue') => (e: KeyboardEvent) => {
        if (editing() !== kind) {
            if (e.key === 'Enter') setEditing(kind);
            return;
        }
        e.preventDefault();
        e.stopPropagation();
        const [, s, v] = hsv();
        const d = DIRS[e.key];
        if (d && kind === 'hue') moveHue(clamp(hue() + d[0] * 6, 0, 360));
        else if (d) setColor(fromHsv(hue(), clamp(s + d[0] * 0.05, 0, 1), clamp(v + d[1] * 0.05, 0, 1)));
        else if (e.key === 'Enter' || e.key === 'Escape') setEditing(null);
    };
    const take = (kind: 'sv' | 'hue') => (el: HTMLElement) => el.addEventListener('keydown', onKey(kind));
    // The panel answers its own Escape: nav.ts would close it by clicking the button and lose the focus.
    const panelKey = (e: KeyboardEvent) => {
        if (e.key !== 'Escape') return;
        e.stopPropagation();
        dismiss();
    };

    makeEventListener(document, 'pointerdown', (e) => {
        if (open() && !root.contains(e.target as Node)) close();
    });
    makeEventListener(document, 'keydown', (e) => {
        if (e.key === 'Escape' && open()) dismiss();
    });

    return (
        <div class="form-field">
            {props.label}
            <div ref={root} class="relative">
                <button
                    ref={button}
                    type="button"
                    class="field color-field"
                    data-nav
                    aria-label={props.label}
                    aria-haspopup="true"
                    aria-expanded={open() ? 'true' : 'false'}
                    onClick={() => (open() ? close() : openPanel())}
                >
                    <span class="color-chip" style={{ 'background-color': css(props.value) }} />
                    <code class="font-mono text-sm">{props.value}</code>
                </button>
                <Show when={open()}>
                    <div
                        ref={(el) => {
                            pop = el;
                            el.addEventListener('keydown', panelKey);
                        }}
                        class="popover color-pop"
                    >
                        <div
                            ref={take('sv')}
                            class="color-sv"
                            role="slider"
                            tabindex="0"
                            data-nav
                            aria-label={props.label}
                            aria-valuetext={props.value ?? ''}
                            data-editing={editing() === 'sv' ? '' : undefined}
                            style={{ 'background-color': fromHsv(hue(), 1, 1) }}
                            onPointerDown={drag(onSv)}
                            onPointerMove={drag(onSv)}
                            onBlur={() => setEditing(null)}
                        >
                            <span
                                class="color-thumb"
                                data-cursor
                                style={{ left: `${hsv()[1] * 100}%`, top: `${(1 - hsv()[2]) * 100}%` }}
                            />
                        </div>
                        <div
                            ref={take('hue')}
                            class="color-hue"
                            role="slider"
                            tabindex="0"
                            data-nav
                            aria-label={props.label}
                            aria-valuemin={0}
                            aria-valuemax={360}
                            aria-valuenow={Math.round(hue())}
                            aria-valuetext={props.value ?? ''}
                            data-editing={editing() === 'hue' ? '' : undefined}
                            onPointerDown={drag(onHue)}
                            onPointerMove={drag(onHue)}
                            onBlur={() => setEditing(null)}
                        >
                            <span class="color-thumb" data-cursor style={{ left: `${(hue() / 360) * 100}%` }} />
                        </div>
                        <div class="color-grid">
                            <For each={COLORS}>
                                {(c) => (
                                    <button
                                        type="button"
                                        class="color-cell"
                                        data-nav
                                        aria-label={c}
                                        aria-current={same(c) ? 'true' : undefined}
                                        style={{ 'background-color': c }}
                                        onClick={() => pick(c)}
                                    />
                                )}
                            </For>
                        </div>
                        <input
                            type="text"
                            class="color-hex"
                            data-nav
                            aria-label={props.label}
                            value={draft() ?? props.value ?? ''}
                            onKeyDown={(e) => e.key === 'Enter' && e.preventDefault()}
                            onBlur={() => setDraft(null)}
                            onInput={(e) => {
                                setDraft(e.currentTarget.value);
                                if (HEX.test(e.currentTarget.value)) props.onInput(e.currentTarget.value);
                            }}
                        />
                    </div>
                </Show>
            </div>
            <Show when={props.help}>
                <small class="text-muted">{props.help}</small>
            </Show>
        </div>
    );
}
