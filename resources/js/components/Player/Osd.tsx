import { For, Show, createSignal } from 'solid-js';
import type { JSX } from 'solid-js';
import Icon from '../Icon';
import { Thumb } from './Trickplay';
import type { TrickInfo } from './Trickplay';

export type MenuName = 'subtitle' | 'audio' | 'speed' | 'chapters' | 'settings' | 'quality' | 'aspect' | 'repeat';

export const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), hi);

/** « 4:05 » or « 1:02:03 ». */
export function clock(sec: number): string {
    const t = Math.max(0, Math.floor(sec));
    const h = Math.floor(t / 3600);
    const m = Math.floor((t % 3600) / 60);
    const s = String(t % 60).padStart(2, '0');
    return h ? `${h}:${String(m).padStart(2, '0')}:${s}` : `${m}:${s}`;
}

export default function Osd(props: {
    title: string;
    endsAt: string | null;
    visible: boolean;
    paused: boolean;
    time: number;
    total: number;
    volume: number;
    muted: boolean;
    speed: number;
    fullscreen: boolean;
    pip: boolean;
    next: boolean;
    chapters: { name: string; ratio: number }[];
    itemId: string;
    trick: TrickInfo | null;
    remaining: boolean;
    onToggleRemaining: () => void;
    popup: JSX.Element;
    record?: JSX.Element;
    onBack: () => void;
    onTogglePlay: () => void;
    onSkip: (sec: number) => void;
    onSeek: (sec: number) => void;
    onVolume: (v: number) => void;
    onMute: () => void;
    onNext: () => void;
    onChapter: (dir: -1 | 1) => void;
    onMenu: (name: MenuName) => void;
    onFullscreen: () => void;
    onPip: () => void;
}) {
    let bar!: HTMLDivElement;
    const [hover, setHover] = createSignal<number | null>(null);
    const [drag, setDrag] = createSignal<number | null>(null);
    const many = () => props.chapters.length > 1;
    // The chapter holding a ratio of the bar: the last one starting at or before it.
    const chapterAt = (r: number) => props.chapters.filter((c) => c.ratio <= r).pop()?.name;

    // Position of the bar as a ratio of the total, following the drag while it lasts.
    const ratio = () => drag() ?? (props.total ? props.time / props.total : 0);
    const shown = () => ratio() * props.total;
    // The bubble's centre, kept so that the thumbnail stays inside the bar's width.
    const bubbleX = () => {
        const half = props.trick ? props.trick.Width / 2 : 0;
        return clamp((hover() ?? 0) * bar.clientWidth, half, bar.clientWidth - half);
    };
    const at = (e: PointerEvent) => {
        const r = bar.getBoundingClientRect();
        return clamp((e.clientX - r.left) / r.width, 0, 1);
    };
    const onDown = (e: PointerEvent) => {
        bar.setPointerCapture(e.pointerId);
        setDrag(at(e));
        setHover(drag());
    };
    const onMove = (e: PointerEvent) => {
        const v = at(e);
        setHover(v);
        if (drag() !== null) setDrag(v);
    };
    const onUp = () => {
        const v = drag();
        if (v !== null) props.onSeek(v * props.total);
        setDrag(null);
    };

    return (
        <div
            class={`pointer-events-none absolute inset-0 flex flex-col justify-between transition-opacity ${props.visible ? '' : 'invisible opacity-0'}`}
        >
            <div class="pointer-events-auto flex items-center space-x-3 bg-gradient-to-b from-black/80 to-transparent px-3 pt-3 pb-10">
                <button type="button" data-nav aria-label="Retour" class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10" onClick={props.onBack}>
                    <Icon name="arrow_back" />
                </button>
                <p class="min-w-0 flex-1 truncate text-lg font-medium">{props.title}</p>
                {props.record}
                <Show when={props.endsAt}>{(end) => <p class="shrink-0 text-sm text-soft">{end()}</p>}</Show>
            </div>
            <div class="pointer-events-auto space-y-1 bg-gradient-to-t from-black/85 to-transparent px-3 pt-10 pb-3">
                <div class="flex items-center space-x-3 text-sm">
                    <span class="w-14 text-right tabular-nums">{clock(shown())}</span>
                    <div
                        ref={bar}
                        role="slider"
                        tabindex="0"
                        data-nav
                        aria-label="Position"
                        aria-valuemin={0}
                        aria-valuemax={props.total}
                        aria-valuenow={shown()}
                        class="focusable relative flex h-6 flex-1 cursor-pointer touch-none items-center"
                        onPointerDown={onDown}
                        onPointerMove={onMove}
                        onPointerUp={onUp}
                        onPointerLeave={() => drag() === null && setHover(null)}
                    >
                        {/* explicit top: old WebViews misplace absolute children of a flex box */}
                        <div class="absolute inset-x-0 top-1/2 -mt-[2px] h-[4px] rounded bg-white/25" />
                        <For each={many() ? props.chapters.slice(1) : []}>
                            {(c) => (
                                <div
                                    class="absolute top-1/2 -mt-[5px] h-[10px] w-[2px] bg-white/60"
                                    style={{ left: `${c.ratio * 100}%` }}
                                />
                            )}
                        </For>
                        <div
                            class="absolute left-0 top-1/2 -mt-[2px] h-[4px] rounded bg-accent"
                            style={{ width: `${ratio() * 100}%` }}
                        />
                        <div
                            class="absolute top-1/2 -ml-[7px] -mt-[7px] h-[14px] w-[14px] rounded-full bg-accent"
                            style={{ left: `${ratio() * 100}%` }}
                        />
                        <Show when={hover() !== null}>
                            <div
                                class="pointer-events-none absolute bottom-full mb-2 flex -translate-x-1/2 flex-col items-center space-y-1"
                                style={{ left: `${bubbleX()}px` }}
                            >
                                <Show when={props.trick}>
                                    {(t) => <Thumb id={props.itemId} info={t()} seconds={(hover() ?? 0) * props.total} />}
                                </Show>
                                <span class="rounded bg-black/80 px-2 py-1 text-xs">
                                    {clock((hover() ?? 0) * props.total)}
                                    {many() && chapterAt(hover() ?? 0) ? ` · ${chapterAt(hover() ?? 0)}` : ''}
                                </span>
                            </div>
                        </Show>
                    </div>
                    <button type="button" data-nav class="focusable w-14 tabular-nums" onClick={props.onToggleRemaining}>
                        {props.remaining ? `-${clock(props.total - shown())}` : clock(props.total)}
                    </button>
                </div>
                <div class="relative flex items-center space-x-1 sm:space-x-2">
                    {props.popup}
                    <Show when={many()}>
                        <button
                            type="button"
                            data-nav
                            aria-label="Chapitre précédent"
                            class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10"
                            onClick={() => props.onChapter(-1)}
                        >
                            <Icon name="skip_previous" />
                        </button>
                    </Show>
                    <button
                        type="button"
                        data-nav
                        aria-label="Reculer de 10 secondes"
                        class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10"
                        onClick={() => props.onSkip(-10)}
                    >
                        <Icon name="replay_10" />
                    </button>
                    <button
                        type="button"
                        data-nav
                        aria-label={props.paused ? 'Lecture' : 'Pause'}
                        class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10"
                        onClick={props.onTogglePlay}
                    >
                        <Icon name={props.paused ? 'play_arrow' : 'pause'} size={32} />
                    </button>
                    <button
                        type="button"
                        data-nav
                        aria-label="Avancer de 30 secondes"
                        class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10"
                        onClick={() => props.onSkip(30)}
                    >
                        <Icon name="forward_30" />
                    </button>
                    <Show when={many()}>
                        <button
                            type="button"
                            data-nav
                            aria-label="Chapitre suivant"
                            class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10"
                            onClick={() => props.onChapter(1)}
                        >
                            <Icon name="skip_next" />
                        </button>
                    </Show>
                    <Show when={props.next}>
                        <button
                            type="button"
                            data-nav
                            aria-label="Épisode suivant"
                            class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10"
                            onClick={props.onNext}
                        >
                            <Icon name="skip_next" />
                        </button>
                    </Show>
                    <button
                        type="button"
                        data-nav
                        aria-label={props.muted ? 'Activer le son' : 'Couper le son'}
                        class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10 max-sm:hidden"
                        onClick={props.onMute}
                    >
                        <Icon name={props.muted || props.volume === 0 ? 'volume_off' : 'volume_up'} />
                    </button>
                    <input
                        type="range"
                        min="0"
                        max="1"
                        step="0.05"
                        data-nav
                        aria-label="Volume"
                        class="focusable hidden w-24 accent-accent sm:block"
                        value={props.muted ? 0 : props.volume}
                        onInput={(e) => props.onVolume(e.currentTarget.valueAsNumber)}
                    />
                    <span class="flex-1" />
                    <Show when={many()}>
                        <button
                            type="button"
                            data-nav
                            aria-label="Chapitres"
                            aria-haspopup="menu"
                            class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10"
                            onClick={() => props.onMenu('chapters')}
                        >
                            <Icon name="list" />
                        </button>
                    </Show>
                    <button
                        type="button"
                        data-nav
                        aria-label="Sous-titres"
                        aria-haspopup="menu"
                        class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10"
                        onClick={() => props.onMenu('subtitle')}
                    >
                        <Icon name="subtitles" />
                    </button>
                    <button
                        type="button"
                        data-nav
                        aria-label="Pistes audio"
                        aria-haspopup="menu"
                        class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10"
                        onClick={() => props.onMenu('audio')}
                    >
                        <Icon name="audiotrack" />
                    </button>
                    <button
                        type="button"
                        data-nav
                        aria-label="Vitesse de lecture"
                        aria-haspopup="menu"
                        class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10 text-sm"
                        onClick={() => props.onMenu('speed')}
                    >
                        {props.speed}x
                    </button>
                    <Show when={props.pip}>
                        <button
                            type="button"
                            data-nav
                            aria-label="Image dans l'image"
                            class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10 max-sm:hidden"
                            onClick={props.onPip}
                        >
                            <Icon name="picture_in_picture_alt" />
                        </button>
                    </Show>
                    <button
                        type="button"
                        data-nav
                        aria-label="Réglages de lecture"
                        aria-haspopup="menu"
                        class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10"
                        onClick={() => props.onMenu('settings')}
                    >
                        <Icon name="settings" />
                    </button>
                    <button
                        type="button"
                        data-nav
                        aria-label={props.fullscreen ? 'Quitter le plein écran' : 'Plein écran'}
                        class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10"
                        onClick={props.onFullscreen}
                    >
                        <Icon name={props.fullscreen ? 'fullscreen_exit' : 'fullscreen'} />
                    </button>
                </div>
            </div>
        </div>
    );
}
