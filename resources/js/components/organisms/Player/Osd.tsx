import { For, Show, createEffect, createSignal, onCleanup, onMount } from 'solid-js';
import { makeEventListener } from '@solid-primitives/event-listener';
import type { JSX } from 'solid-js';
import Icon from '../../atoms/Icon';
import { Thumb, preloadSheets } from './Trickplay';
import Slot from '../../../extensions/Slot';
import type { TrickInfo } from './Trickplay';
import { clock } from '../../../lib/time';
import { t } from '../../../lib/i18n';
import { isTv } from '../../../hooks/appearance';
import type { ProtocolRoute } from '../../../player/protocols';
import RouteButtons from './RouteButtons';

export type MenuName = 'subtitle' | 'audio' | 'speed' | 'chapters' | 'settings' | 'quality' | 'aspect' | 'repeat';

export const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), hi);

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
    /** The protocols offered here; each button shows while its target is available. */
    routes?: ProtocolRoute[];
    next: boolean;
    previous: boolean;
    /** A live channel: nothing to seek, as Jellyfin's CanSeek false. */
    live?: boolean;
    chapters: { name: string; ratio: number }[];
    itemId: string;
    /** The playing element, for the `player.controls` extensions. */
    video: () => HTMLVideoElement | undefined;
    trick: TrickInfo | null;
    remaining: boolean;
    onToggleRemaining: () => void;
    popup: JSX.Element;
    record?: JSX.Element;
    onBack: () => void;
    onTogglePlay: () => void;
    onSkip: (sec: number) => void;
    onSeek: (sec: number) => void;
    /** A position chosen with the arrows, not played yet. */
    preview?: number | null;
    onVolume: (v: number) => void;
    onMute: () => void;
    onNext: () => void;
    onPrevious: () => void;
    /** Plays another item as next and previous do: stop reported, tracks carried; for the `player.controls` extensions. */
    onPlay: (id: string) => void;
    onChapter: (dir: -1 | 1) => void;
    onMenu: (name: MenuName) => void;
    /** Closes the menu open, for the `player.controls` extensions. */
    onCloseMenus: () => void;
    onFullscreen: () => void;
    onPip: () => void;
}) {
    let bar!: HTMLDivElement;
    const [hover, setHover] = createSignal<number | null>(null);
    const [drag, setDrag] = createSignal<number | null>(null);
    const many = () => props.chapters.length > 1;
    // The chapter holding a ratio of the bar: the last one starting at or before it.
    const chapterAt = (r: number) => props.chapters.filter((c) => c.ratio <= r).pop()?.name; // i18n-ignore

    // Position of the bar as a ratio of the total, following the drag while it lasts.
    const keyed = () => (props.preview != null && props.total ? props.preview / props.total : null);
    const ratio = () => drag() ?? keyed() ?? (props.total ? props.time / props.total : 0);
    const tip = () => hover() ?? keyed();
    const shown = () => ratio() * props.total;
    // The bar's width, measured on resize only: ResizeObserver (createElementSize) is missing from Chrome 61's WebView.
    const [width, setWidth] = createSignal(0);
    const measure = () => setWidth(bar.clientWidth);
    onMount(measure);
    makeEventListener(window, 'resize', measure);
    // The bubble's centre, kept so that the thumbnail stays inside the bar's width.
    const bubbleX = () => {
        const half = props.trick ? props.trick.Width / 2 : 0;
        return clamp((tip() ?? 0) * width(), half, width() - half);
    };
    createEffect(() => {
        const info = props.trick;
        if (info) onCleanup(preloadSheets(props.itemId, info));
    });
    const at = (e: PointerEvent) => {
        const r = bar.getBoundingClientRect();
        return clamp((e.clientX - r.left) / r.width, 0, 1);
    };

    return (
        <div
            class={`pointer-events-none absolute inset-0 flex flex-col justify-between transition-opacity ${props.visible ? '' : 'invisible opacity-0'}`}
        >
            <div class="pointer-events-auto relative flex items-center space-x-3 fade px-3 pt-3 pb-10" data-top>
                <button type="button" data-nav aria-label={t('common.back')} class="icon big" onClick={props.onBack}>
                    <Icon name="arrow_back" />
                </button>
                <p class="min-w-0 flex-1 truncate text-lg font-medium">{props.title}</p>
                {props.record}
                <Show when={props.endsAt}>{(end) => <p class="shrink-0 text-sm text-soft">{end()}</p>}</Show>
            </div>
            <div class="pointer-events-auto space-y-1 relative fade fade-up px-3 pt-10 pb-3">
                <div class="flex items-center space-x-3 text-sm">
                    <span class="w-14 text-right tabular-nums">{clock(shown())}</span>
                    <div
                        ref={bar}
                        role="slider"
                        // A remote starts on the bar: OK there pauses, where the back button would leave.
                        data-autofocus={isTv() ? '' : undefined}
                        tabindex="0"
                        data-nav
                        aria-label={t('player.controls.position')}
                        aria-valuemin={0}
                        aria-valuemax={props.total}
                        aria-valuenow={shown()}
                        aria-valuetext={t('player.controls.positionOf', { time: clock(shown()), total: clock(props.total) })}
                        class="focusable relative flex h-6 flex-1 cursor-pointer touch-none items-center"
                        onPointerDown={(e) => {
                            bar.setPointerCapture(e.pointerId);
                            setDrag(at(e));
                            setHover(drag());
                        }}
                        onPointerMove={(e) => {
                            const v = at(e);
                            setHover(v);
                            if (drag() !== null) setDrag(v);
                        }}
                        onPointerUp={() => {
                            const v = drag();
                            if (v !== null && !props.live) props.onSeek(v * props.total);
                            setDrag(null);
                        }}
                        onPointerLeave={() => drag() === null && setHover(null)}
                    >
                        {/* explicit top: old WebViews misplace absolute children of a flex box */}
                        <div class="seek-line rounded bg-white/25" />
                        <For each={many() ? props.chapters.slice(1) : []}>
                            {(c) => (
                                <div
                                    class="absolute top-1/2 -mt-1.5 h-2.5 w-0.5 bg-white/60"
                                    style={{ left: `${c.ratio * 100}%` }}
                                />
                            )}
                        </For>
                        {/* Moved by transform on every tick: a width or a left would lay the page out again each time. */}
                        <div
                            class="seek-line origin-left rounded bg-accent"
                            style={{ transform: `scaleX(${ratio()})` }}
                        />
                        <div class="pointer-events-none absolute inset-x-0 top-1/2 h-0" style={{ transform: `translateX(${ratio() * 100}%)` }}>
                            <div class="absolute left-0 top-0 -ml-2 -mt-2 h-3.5 w-3.5 rounded-full bg-accent" data-cursor />
                        </div>
                        {/* One box kept in place and moved by transform (compositor only); shown or hidden by visibility, never re-created. */}
                        <div
                            class="pointer-events-none absolute bottom-full left-0 mb-2 flex flex-col items-center space-y-1 will-change-transform"
                            classList={{ invisible: tip() === null }}
                            style={{ transform: `translate3d(${bubbleX()}px,0,0) translateX(-50%)` }}
                        >
                            <div class="relative">
                                <Show when={props.trick}>{(t) => <Thumb id={props.itemId} info={t()} seconds={(tip() ?? 0) * props.total} />}</Show>
                                {/* Around the frame, the box positioned for it: `keys` says the position comes from the arrows, not a pointer. */}
                                <Show when={tip() !== null}>
                                <Slot
                                    name="player.preview"
                                    ctx={{ itemId: props.itemId, trick: props.trick ?? null, seconds: (tip() ?? 0) * props.total, total: props.total, keys: hover() === null }}
                                />
                                </Show>
                            </div>
                            <span class="rounded bg-black/80 px-2 py-1 text-xs">
                                {clock((tip() ?? 0) * props.total)}
                                {many() && chapterAt(tip() ?? 0) ? ` · ${chapterAt(tip() ?? 0)}` : ''}
                            </span>
                        </div>
                    </div>
                    <button type="button" data-nav class="bare focusable w-14 tabular-nums" onClick={props.onToggleRemaining}>
                        {props.remaining ? `-${clock(props.total - shown())}` : clock(props.total)}
                    </button>
                </div>
                <div class="relative flex items-center space-x-1 sm:space-x-2" data-controls>
                    {props.popup}
                    {props.previous && (
                        <button type="button" data-nav aria-label={t('player.controls.previousEpisode')} class="icon big" onClick={props.onPrevious}>
                            <Icon name="skip_previous" />
                        </button>
                    )}
                    {many() && (
                        <button
                            type="button"
                            data-nav
                            aria-label={t('player.controls.chapterPrevious')}
                            class="icon big"
                            onClick={() => props.onChapter(-1)}
                        >
                            <Icon name="skip_previous" />
                        </button>
                    )}
                    {!props.live && (
                        <button
                            type="button"
                            data-nav
                            aria-label={t('player.controls.rewind')}
                            class="icon big"
                            onClick={() => props.onSkip(-10)}
                        >
                            <Icon name="replay_10" />
                        </button>
                    )}
                    <button
                        type="button"
                        data-nav
                        data-play
                        aria-label={props.paused ? t('player.controls.play') : t('player.controls.pause')}
                        class="icon big"
                        onClick={props.onTogglePlay}
                    >
                        <Icon name={props.paused ? 'play_arrow' : 'pause'} size={32} />
                    </button>
                    {!props.live && (
                        <button
                            type="button"
                            data-nav
                            aria-label={t('player.controls.forward')}
                            class="icon big"
                            onClick={() => props.onSkip(30)}
                        >
                            <Icon name="forward_30" />
                        </button>
                    )}
                    {many() && (
                        <button
                            type="button"
                            data-nav
                            aria-label={t('player.controls.chapterNext')}
                            class="icon big"
                            onClick={() => props.onChapter(1)}
                        >
                            <Icon name="skip_next" />
                        </button>
                    )}
                    {props.next && (
                        <button
                            type="button"
                            data-nav
                            aria-label={t('player.controls.nextEpisode')}
                            class="icon big"
                            onClick={props.onNext}
                        >
                            <Icon name="skip_next" />
                        </button>
                    )}
                    <button
                        type="button"
                        data-nav
                        aria-label={props.muted ? t('player.controls.unmute') : t('player.controls.mute')}
                        class="icon big max-sm:hidden"
                        onClick={props.onMute}
                    >
                        <Icon name={props.muted || props.volume === 0 ? 'volume_off' : 'volume_up'} />
                    </button>
                    {/* A remote has its own volume keys, and a range would keep the arrows that reach the buttons after it. */}
                    <Show when={!isTv()}>
                        <input
                            type="range"
                            min="0"
                            max="1"
                            step="0.05"
                            data-nav
                            aria-label={t('player.controls.volume')}
                            class="focusable hidden w-24 accent-accent sm:block"
                            value={props.muted ? 0 : props.volume}
                            onInput={(e) => props.onVolume(e.currentTarget.valueAsNumber)}
                        />
                    </Show>
                    <span class="flex-1" />
                    {many() && (
                        <button
                            type="button"
                            data-nav
                            aria-label={t('player.controls.chapters')}
                            aria-haspopup="menu"
                            class="icon big"
                            onClick={() => props.onMenu('chapters')}
                        >
                            <Icon name="list" />
                        </button>
                    )}
                    <button
                        type="button"
                        data-nav
                        aria-label={t('player.controls.subtitles')}
                        aria-haspopup="menu"
                        class="icon big"
                        onClick={() => props.onMenu('subtitle')}
                    >
                        <Icon name="subtitles" />
                    </button>
                    <button
                        type="button"
                        data-nav
                        aria-label={t('player.controls.audioTracks')}
                        aria-haspopup="menu"
                        class="icon big"
                        onClick={() => props.onMenu('audio')}
                    >
                        <Icon name="audiotrack" />
                    </button>
                    <button
                        type="button"
                        data-nav
                        aria-label={t('player.controls.speed')}
                        aria-haspopup="menu"
                        class="icon big text-sm"
                        onClick={() => props.onMenu('speed')}
                    >
                        {props.speed}x
                    </button>
                    {props.pip && (
                        <button
                            type="button"
                            data-nav
                            aria-label={t('player.controls.pip')}
                            class="icon big max-sm:hidden"
                            onClick={props.onPip}
                        >
                            <Icon name="picture_in_picture_alt" />
                        </button>
                    )}
                    <RouteButtons routes={props.routes ?? []} class="icon big" />
                    <Slot name="player.controls" class="contents" ctx={{ itemId: props.itemId, video: props.video, play: props.onPlay, closeMenus: props.onCloseMenus }} />
                    <button
                        type="button"
                        data-nav
                        aria-label={t('player.controls.settings')}
                        aria-haspopup="menu"
                        class="icon big"
                        onClick={() => props.onMenu('settings')}
                    >
                        <Icon name="settings" />
                    </button>
                    <button
                        type="button"
                        data-nav
                        aria-label={props.fullscreen ? t('player.controls.exitFullscreen') : t('player.controls.fullscreen')}
                        class="icon big"
                        onClick={props.onFullscreen}
                    >
                        <Icon name={props.fullscreen ? 'fullscreen_exit' : 'fullscreen'} />
                    </button>
                </div>
                {/* Under the controls, where the position's bubble never covers it: the whole video at a glance. */}
                <Slot name="player.timeline" class="block" ctx={{ itemId: props.itemId, total: props.total, seconds: (tip() ?? ratio()) * props.total }} />
            </div>
        </div>
    );
}
