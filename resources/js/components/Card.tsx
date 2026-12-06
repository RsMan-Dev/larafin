import { Link } from 'inertia-adapter-solid';
import { For, Show, createSignal, onCleanup, onMount } from 'solid-js';
import { api, imageUrl, itemHref, toggleFavorite, togglePlayed, userId, yearLine } from '../api';
import type { ImageKind } from '../api';
import type { BaseItem, CardShape, UserData } from '../types';
import { playable } from './CardMenu';
import Icon from './Icon';
import { openItemMenu } from './ItemMenu';
import { isTv } from '../nav';
import type { MenuContext } from './ItemMenu/commands';
import { mountSelectionBar } from './Library/Selection';
import { active, gone as isGone, has, patched, register, start, toggle as toggleSelect } from './Library/selectionStore';
import type { CardLook } from './Library/viewSettings';

const SAFARI = /safari/i.test(navigator.userAgent) && !/chrome|android/i.test(navigator.userAgent);

type Shape = CardShape | 'banner';

export const SIZE: Record<Shape, [number, number]> = {
    portrait: [200, 300],
    backdrop: [320, 180],
    square: [200, 200],
    banner: [1000, 185],
};

const ICONS: Record<string, string> = {
    Movie: 'movie',
    Series: 'tv',
    Season: 'tv',
    Episode: 'tv',
    BoxSet: 'video_library',
    Person: 'person',
    MusicAlbum: 'album',
    Audio: 'album',
    Genre: 'theater_comedy',
};

/** A poster card: image or placeholder, badges, hover actions, caption, selection. */
export default function Card(props: {
    item: BaseItem;
    shape?: Shape;
    /** Look of a Browse view: its shape, image type, frame and caption flags. */
    look?: CardLook;
    selectable?: boolean;
    title?: boolean;
    subtitle?: boolean;
    href?: string;
    image?: string | null;
    /** The list the card sits in, for the menu's "play from here" and "select". */
    menu?: MenuContext;
}) {
    const look = props.look;
    const shape = look?.shape ?? props.shape ?? 'portrait';
    const [w, h] = SIZE[shape];
    const [data, setData] = createSignal<UserData | undefined>(props.item.UserData);
    const [gone, setGone] = createSignal(false);
    const info = () => ({ ...data(), ...patched(props.item.Id) });
    const sel = () => props.selectable !== false && !isTv();
    const pick = () => (mountSelectionBar(), start(props.item));
    const menu = (): MenuContext => ({ onSelect: sel() ? pick : undefined, ...props.menu });
    // As jellyfin-web, the menu works on the whole item: a list row lacks the media sources some commands need.
    const openMenu = () =>
        void api<BaseItem>(`/Users/${userId()}/Items/${props.item.Id}`)
            .catch(() => props.item)
            .then((item) => openItemMenu(item, menu()))
            .then((outcome) => outcome === 'removed' && setGone(true));
    // jellyfin-web's multiSelect: in a list, holding a card selects it; touch browsers but Safari hold through contextmenu.
    const select = () => (sel() ? menu().onSelect : undefined);
    let touch = false;
    const hold = (e: PointerEvent) => {
        touch = e.pointerType === 'touch';
        const onSelect = select();
        if (!onSelect || e.button > 0 || (touch && !SAFARI)) return;
        const [x, y] = [e.clientX, e.clientY];
        const move = (m: PointerEvent) => (Math.abs(m.clientX - x) >= 5 || Math.abs(m.clientY - y) >= 5) && stop();
        const stop = () => {
            clearTimeout(timer);
            removeEventListener('pointerup', stop);
            removeEventListener('pointercancel', stop);
            removeEventListener('pointermove', move);
        };
        const timer = setTimeout(() => {
            stop();
            onSelect();
            // The release that ends the hold must not open the card nor untick it.
            const swallow = (c: Event) => (c.preventDefault(), c.stopPropagation());
            addEventListener('click', swallow, true);
            addEventListener('pointerup', () => setTimeout(() => removeEventListener('click', swallow, true)), { once: true });
        }, 550);
        addEventListener('pointerup', stop);
        addEventListener('pointercancel', stop);
        addEventListener('pointermove', move);
    };
    let el!: HTMLDivElement;
    onMount(() => {
        if (sel()) onCleanup(register(el, props.item));
    });
    const [failed, setFailed] = createSignal(false);
    const [loaded, setLoaded] = createSignal(false);
    const backdrop = shape === 'backdrop';
    const library = props.item.Type === 'CollectionFolder';
    const kind: ImageKind = look ? (look.image === 'Disc' && !props.item.ImageTags?.Disc ? 'Primary' : look.image) : backdrop && !library ? 'Thumb' : 'Primary';
    const image = () =>
        failed() ? null : props.image !== undefined ? props.image : imageUrl(props.item, kind, backdrop || shape === 'banner' ? 640 : 400);
    const name = () => (props.item.Type === 'Episode' ? props.item.SeriesName : props.item.Name);
    const count = () => info().UnplayedItemCount ?? 0;
    const pct = () => info().PlayedPercentage ?? 0;
    // Without an image the name stays in the caption; with one, a framed look may move it onto the picture.
    const overlay = () => !!look && !look.title && !!image();
    const titled = () => (look ? look.title || !image() : (props.title ?? true));
    const yeared = () => (look ? look.year : (props.subtitle ?? true));
    const width = shape === 'banner' ? '100%' : `var(--card-${shape})`;

    return (
        <div
            ref={el}
            class={`group relative shrink-0 ${gone() || isGone(props.item.Id) ? 'hidden' : ''} ${look?.framed ? 'rounded-2xl border border-edge bg-raised p-2' : ''}`}
            style={{ width }}
            onPointerDown={hold}
            onContextMenu={(e) => {
                e.preventDefault();
                const onSelect = select();
                if (touch && onSelect) onSelect();
                else openMenu();
            }}
        >
            <Link
                href={props.href ?? (props.item.MediaType === 'Photo' ? `/web/items/${props.item.Id}/play` : itemHref(props.item))}
                data-media={props.item.MediaType}
                class="focusable absolute inset-0 z-0 rounded-2xl"
                data-nav
                onClick={(e) => {
                    if (!active()) return;
                    e.preventDefault();
                    toggleSelect(props.item);
                }}
            />
            <div class="pointer-events-none relative">
                <div
                    class={`card-frame relative overflow-hidden rounded-2xl border border-edge transition-colors group-hover:border-white group-focus-within:border-white ${has(props.item.Id) ? 'ring-4 ring-accent' : ''}`}
                    style={{ 'aspect-ratio': `${w} / ${h}`, contain: 'layout paint' }}
                >
                    <Show
                        when={image()}
                        fallback={
                            <div class="flex h-full w-full items-center justify-center p-4 text-center">
                                <Show
                                    when={props.item.Type === 'CollectionFolder' && backdrop}
                                    fallback={<Icon name={ICONS[props.item.Type] ?? 'folder'} size={48} class="text-white/25" />}
                                >
                                    <span class="text-2xl font-bold text-white">{props.item.Name}</span>
                                </Show>
                            </div>
                        }
                    >
                        {(src) => (
                            <img
                                src={src()}
                                alt=""
                                loading="lazy"
                                width={w}
                                height={h}
                                class="poster h-full w-full object-cover"
                                style={{ opacity: loaded() ? 1 : 0 }}
                                onLoad={() => setLoaded(true)}
                                onError={() => setFailed(true)}
                            />
                        )}
                    </Show>
                    <Show when={overlay()}>
                        <div class="absolute inset-x-0 bottom-0 truncate bg-gradient-to-t from-black/80 to-transparent px-2 pt-8 pb-2 text-center font-bold text-white">
                            {name()}
                        </div>
                    </Show>
                    <Show when={info().Played}>
                        <span class="absolute top-2 right-2 flex h-6 w-6 items-center justify-center rounded-full bg-badge text-white">
                            <Icon name="check" size={16} />
                        </span>
                    </Show>
                    <Show when={!info().Played && count() > 0}>
                        <span class="absolute top-2 right-2 min-w-6 rounded-full bg-badge px-1.5 text-center text-xs leading-6 font-bold text-white">
                            {count() > 99 ? '99+' : count()}
                        </span>
                    </Show>
                    <Show when={pct() > 0 && pct() < 100}>
                        <div class="absolute inset-x-0 bottom-0 h-1 bg-black/50">
                            <div class="h-full bg-soft" style={{ width: `${pct()}%` }} />
                        </div>
                    </Show>
                    <Show when={active()}>
                        <Icon name={has(props.item.Id) ? 'check_circle' : 'radio_button_unchecked'} class="absolute top-2 left-2 text-white" />
                    </Show>
                </div>
                <Show when={!active()}>
                    <div class="pointer-events-auto absolute inset-x-2 bottom-2 hidden items-end justify-between opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100 [@media(hover:hover)]:flex">
                        <Show when={playable(props.item)}>
                            <Link
                                href={`/web/items/${props.item.Id}/play`}
                                data-ticks={info().PlaybackPositionTicks}
                                data-media={props.item.MediaType}
                                class="focusable grid h-[2.1rem] w-[2.1rem] place-items-center rounded-full border border-play-edge bg-play text-white"
                                data-nav
                                aria-label="Lire"
                            >
                                <Icon name="play_arrow" />
                            </Link>
                        </Show>
                        <div class="ml-auto flex">
                            <For
                                each={[
                                    ['check', 'Vu', () => info().Played, togglePlayed],
                                    ['favorite', 'Favori', () => info().IsFavorite, toggleFavorite],
                                    ['more_vert', 'Plus', () => false, undefined],
                                ] as const}
                            >
                                {([icon, label, on, toggle]) => (
                                    <button
                                        type="button"
                                        class={`focusable grid h-[2.1rem] w-[2.1rem] place-items-center rounded-full [text-shadow:0_0_2px_rgba(0,0,0,.8)] ${on() ? 'text-accent' : 'text-white'}`}
                                        data-nav
                                        aria-label={label}
                                        onClick={() => (toggle ? void toggle(props.item).then(setData) : openMenu())}
                                    >
                                        <Icon name={icon} />
                                    </button>
                                )}
                            </For>
                        </div>
                    </div>
                </Show>
            </div>
            {/* ElegantFin hides library captions: the tile carries the name */}
            <Show when={!library}>
                <div class="mt-[0.75rem] px-2 text-center">
                    <Show when={titled()}>
                        <div class="truncate">{name()}</div>
                    </Show>
                    <Show when={yeared()}>
                        <div class="truncate text-[0.86rem] text-muted">{yearLine(props.item)}</div>
                    </Show>
                </div>
            </Show>
        </div>
    );
}
