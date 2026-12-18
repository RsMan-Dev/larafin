import { Link } from '../../lib/inertia';
import { For, Show, createEffect, createSignal, onCleanup, onMount } from 'solid-js';
import { userId } from '../../lib/api';
import { Items_showForUser } from '../../api/apis/Items';
import { imageUrl, itemHref, toggleFavorite, togglePlayed, yearLine } from '../../lib/items';
import type { Entry, ImageKind } from '../../lib/items';
import type { CardShape } from '../../types';
import { shapeOf, type Family } from '../../lib/shapes';
import Icon from '../atoms/Icon';
import { loadItemMenu, openItemMenu } from '../organisms/ItemMenu/open';
import { isTv } from '../../hooks/appearance';
import { isHeld, popWidth } from '../../input/nav';
import { createLongPress } from '../../hooks/longPress';
import type { MenuContext } from '../organisms/ItemMenu/commands';
import { active, gone as isGone, has, mountSelectionBar, patched, register, start, toggle as toggleSelect } from '../organisms/Library/selectionStore';
import type { CardLook } from '../organisms/Library/viewSettings';
import '../../platform/playLink';
import Slot from '../../extensions/Slot';
import { t } from '../../lib/i18n';
import { queueDecode } from '../../lib/decodeQueue';

export const playable = (item: Entry) =>
    ['Video', 'Audio', 'Photo', 'Book'].includes(item.MediaType ?? '') || ['Series', 'Season', 'BoxSet', 'PhotoAlbum'].includes(item.Type);

// Folds the open panel, handing it to the card given.
let shown: ((to: Node | null) => void) | null = null;
const SAFARI = /safari/i.test(navigator.userAgent) && !/chrome|android/i.test(navigator.userAgent);

type Shape = CardShape | 'banner';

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
    item: Entry;
    shape?: Shape;
    /** In a row: the card's shape follows its item in this family. */
    family?: Family;
    /** Look of a Browse view: its shape, image type, frame and caption flags. */
    look?: CardLook;
    selectable?: boolean;
    title?: boolean;
    subtitle?: boolean;
    href?: string;
    image?: string | null;
    /** The list the card sits in, for the menu's "play from here" and "select". */
    menu?: MenuContext;
    /** False for an entry outside the library: a link alone, no play, menu or selection. */
    actions?: boolean;
}) {
    // A view's look changes in place (its settings): what derives from it stays reactive.
    const look = () => props.look;
    const shape = () => look()?.shape ?? props.shape ?? (props.family ? shapeOf(props.item, props.family) : 'portrait');
    const [data, setData] = createSignal(props.item.UserData);
    const [gone, setGone] = createSignal(false);
    const info = () => ({ ...data(), ...patched(props.item.Id) });
    const acts = props.actions !== false;
    const sel = () => acts && props.selectable !== false && !isTv();
    const menu = (): MenuContext => ({ onSelect: sel() ? () => (mountSelectionBar(), start(props.item)) : undefined, ...props.menu });
    // As jellyfin-web, the menu works on the whole item: a list row lacks the media sources some commands need.
    // The menu's chunk downloads while the item loads.
    const openMenu = () => (
        void loadItemMenu(),
        void Items_showForUser({ path: { userId: userId(), itemId: props.item.Id } })
            .catch(() => props.item)
            // The fresh item has no playlist entry: keep the card's, so the menu can remove or expand it.
            .then((item) => openItemMenu('PlaylistItemId' in props.item ? ({ ...item, PlaylistItemId: props.item.PlaylistItemId } as Entry) : item, menu()))
            .then((outcome) => {
                if (outcome === 'removed') setGone(true);
                else if (outcome === 'changed') props.menu?.refresh?.();
            }));
    // jellyfin-web's multiSelect: in a list, holding a card selects it; touch browsers but Safari hold through contextmenu.
    const select = () => (sel() ? menu().onSelect : undefined);
    let touch = false;
    let el!: HTMLDivElement;
    createLongPress(() => el, () => select()?.(), 550, (e) => !!select() && e.button === 0 && !(e.pointerType === 'touch' && !SAFARI));
    // OK held on the link opens the menu (card.css shows the hold); a short press opens the item as before.
    let hold = 0;
    const cancelHold = () => (clearTimeout(hold), hold = 0, el.removeAttribute('data-hold'));
    onCleanup(() => clearTimeout(hold));
    onMount(() => {
        if (sel()) onCleanup(register(el, props.item));
    });
    const [failed, setFailed] = createSignal(false);
    const [loaded, setLoaded] = createSignal(false);
    // A failed picture is tried again when the card takes the focus, and later while the card is still on screen, waiting longer each time.
    let retry = 0;
    let wait = 5000;
    const again = () => failed() && (clearTimeout(retry), setFailed(false));
    const fail = () => {
        setFailed(true);
        retry = window.setTimeout(() => {
            const r = el.getBoundingClientRect();
            if (el.isConnected && r.bottom > 0 && r.top < innerHeight && r.right > 0 && r.left < innerWidth) again();
        }, wait);
        wait = Math.min(wait * 2, 60000);
    };
    onCleanup(() => clearTimeout(retry));
    // In a row, the focused card on TV, the hovered one elsewhere, opens a panel (card.css) with its poster at once, its backdrop once the cursor rests.
    const [pop, setPop] = createSignal<'open' | 'closing' | false>(false);
    let poster: HTMLImageElement | undefined;
    let media: HTMLDivElement | undefined;
    let rest = 0;
    let shut = 0;
    const loadBackdrop = () => {
        const src = imageUrl(props.item, 'Backdrop', 1280);
        if (!src || !media) return;
        const bg = document.createElement('img');
        bg.alt = '';
        bg.className = 'card-pop-bg';
        // Attached before queued: a panel closed meanwhile drops it from the queue.
        media.appendChild(bg);
        queueDecode(bg, src, () => bg.classList.add('ready'));
        bg.onerror = () => bg.remove();
    };
    const openPop = () => {
        if (pop() === 'open' || !pops() || !el.parentElement?.classList.contains('scroller')) return;
        // The last card opens to the left when its panel needs room there: a margin on it would widen the row past its end (card.css).
        el.toggleAttribute('data-end', !el.nextElementSibling && el.offsetLeft >= popWidth(el) - el.offsetWidth);
        // One panel at a time, whichever opened it: the pointer on a card folds the one the keys left open, and the other way round.
        if (shown && shown !== closeSelf) shown(el);
        shown = closeSelf;
        clearTimeout(shut);
        clearTimeout(rest);
        setPop('open');
        rest = window.setTimeout(loadBackdrop, 250);
    };
    const closePop = (to: Node | null) => {
        if (!pop()) return;
        clearTimeout(rest);
        clearTimeout(shut);
        // Leaving the row folds the panel, unless a held key runs on; moving along it hands the panel to the next card at once (Row.tsx slides it).
        if (isHeld() || (to && el.parentElement?.contains(to))) return setPop(false);
        setPop('closing');
        shut = window.setTimeout(() => setPop(false), 200);
    };
    const closeSelf = (to: Node | null) => closePop(to);
    const keys = () => document.documentElement.hasAttribute('data-keys');
    onCleanup(() => (clearTimeout(rest), clearTimeout(shut), shown === closeSelf && (shown = null)));
    const backdrop = () => shape() === 'backdrop';
    // A library, or a view standing for one (Live TV, grouped libraries, playlists): the tile carries the name.
    const library = props.item.Type === 'CollectionFolder' || props.item.Type === 'UserView';
    // A library opens no panel: it has no backdrop, no trailer, nothing more to show than its card.
    const pops = () => shape() !== 'banner' && !library;
    const kind = (): ImageKind => {
        const l = look();
        return l ? (l.image === 'Disc' && !props.item.ImageTags?.Disc ? 'Primary' : l.image) : backdrop() && !library ? 'Thumb' : 'Primary';
    };
    // In a row, a tall episode shows its series' poster, a wide card with no thumb or backdrop its own poster.
    const image = () => {
        if (failed()) return null;
        if (props.image !== undefined) return props.image;
        const width = backdrop() || shape() === 'banner' ? 640 : 400;
        const it = props.item;
        if (!props.family) return imageUrl(it, kind(), width);
        const series = it.Type === 'Episode' && 'SeriesId' in it && it.SeriesId ? { ...it, Id: it.SeriesId, ImageTags: { Primary: it.SeriesPrimaryImageTag } } : null;
        return (!backdrop() && series && imageUrl(series as Entry, 'Primary', width)) || imageUrl(it, kind(), width) || (kind() === 'Thumb' ? imageUrl(it, 'Primary', width) : null);
    };
    // A season shown away from its series (the latest rows) is titled by the series, as jellyfin-web does; on the series' own pages, by itself.
    const it = props.item;
    const away = it.Type === 'Season' && 'SeriesName' in it && !!it.SeriesName && !(it.SeriesId && location.pathname.includes(it.SeriesId));
    const name = () => (it.Type === 'Episode' || away ? ('SeriesName' in it ? it.SeriesName : it.Name) : it.Name);
    const count = () => info().UnplayedItemCount ?? 0;
    const pct = () => info().PlayedPercentage ?? 0;
    // ElegantFin hides library captions: the tile carries the name
    const caption = () =>
        !library && (
            <div class="card-caption mt-3 px-2 text-center">
                {(look() ? look()!.title || !image() : (props.title ?? true)) && <div class="truncate" title={name() ?? undefined}>{name()}</div>}
                {(look() ? look()!.year : (props.subtitle ?? true)) && <div class="truncate text-sm text-muted">{away ? props.item.Name : yearLine(props.item)}</div>}
            </div>
        );
    // Without an image the name stays in the caption; with one, a framed look may move it onto the picture.

    return (
        <div
            ref={el}
            class={`group relative shrink-0 ${gone() || isGone(props.item.Id) ? 'hidden' : ''} ${look()?.framed ? 'surface p-2' : ''}`}
            data-shape={shape()}
            data-pops={pops() ? '' : undefined}
            onPointerDown={(e) => (touch = e.pointerType === 'touch')}
            data-open={pop() === 'open' ? '' : undefined}
            data-cursor-box={pop() === 'open' ? 'card-pop' : undefined}
            // The focus and the pointer open the same panel, in every layout; the pointer leaving folds it, the focus leaving folds it unless the pointer holds it.
            onFocusIn={() => (again(), openPop())}
            onFocusOut={(e) => {
                cancelHold();
                if (!el.contains(e.relatedTarget as Node | null) && !el.matches(':hover')) closePop(e.relatedTarget as Node | null);
            }}
            onKeyDown={(e) => {
                if (e.key !== 'Enter' || !acts || active() || !(e.target as Element).matches('.focusable')) return;
                // Enter would click the link at once: the click comes from keyup instead, when the hold is short.
                e.preventDefault();
                if (e.repeat || hold) return;
                el.setAttribute('data-hold', '');
                hold = window.setTimeout(() => {
                    hold = 0;
                    el.removeAttribute('data-hold');
                    el.setAttribute('data-held', '');
                    setTimeout(() => el.removeAttribute('data-held'), 250);
                    openMenu();
                }, 500);
            }}
            onKeyUp={(e) => {
                // No hold pending: the menu already opened on this press, so its release does nothing.
                if (e.key !== 'Enter' || !hold) return;
                cancelHold();
                (e.target as HTMLElement).click();
            }}
            // While the arrows drive (data-keys, input/nav.ts) the mouse is ignored: the page moving under it opens and folds nothing.
            onMouseEnter={() => !touch && !keys() && openPop()}
            onMouseLeave={(e) => !keys() && closePop((e.relatedTarget as Element | null)?.closest?.('.scroller > [data-pops]') ?? null)}
            onContextMenu={(e) => {
                if (!acts) return;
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
                aria-label={name() ?? undefined}
                onClick={(e) => {
                    if (!active()) return;
                    e.preventDefault();
                    toggleSelect(props.item);
                }}
            />
            {/* Outside the clipped frame: an extension may move the played mark onto the card's corner (.card-mark). */}
            <div class="pointer-events-none relative">
                <div
                    class={`card-frame pointer-events-none relative overflow-clip rounded-2xl border border-edge transition-colors group-hover:border-white group-focus-within:border-white ${has(props.item.Id) ? 'ring-4 ring-accent' : ''}`}
                    style={{ contain: 'layout paint' }}
                >
                    <Show
                        when={image()}
                        fallback={
                            <div class="flex h-full w-full items-center justify-center p-4 text-center">
                                {library && backdrop() ? (
                                    <span class="text-2xl font-bold text-white">{props.item.Name}</span>
                                ) : (
                                    <Icon name={ICONS[props.item.Type] ?? 'folder'} size={48} class="text-white/25" />
                                )}
                            </div>
                        }
                    >
                        {(src) => (
                            <img
                                ref={(img) => {
                                    poster = img;
                                    isTv() && createEffect(() => queueDecode(img, src(), () => setLoaded(true)));
                                }}
                                // On TV no src until its turn: card.css hides a src-less poster, else Chromium builds its alt-text fallback tree.
                                src={isTv() ? undefined : src()}
                                alt=""
                                // On TV the queue is the lazy loading: a deferred image would hold its slot forever.
                                loading={isTv() ? 'eager' : 'lazy'}
                                decoding="async"
                                class="poster h-full w-full object-cover"
                                style={{ opacity: loaded() ? 1 : 0 }}
                                onLoad={() => !isTv() && setLoaded(true)}
                                onError={fail}
                            />
                        )}
                    </Show>
                    {/* The library's name over its darkened picture, readable on any image. */}
                    {library && !!image() && (
                        <div class="absolute inset-0 flex items-center justify-center bg-black/50 p-4 text-center text-2xl font-bold text-white [text-shadow:0_1px_4px_rgba(0,0,0,.8)]">
                            {props.item.Name}
                        </div>
                    )}
                    {!!look() && !look()!.title && !!image() && (
                        <div class="absolute inset-x-0 bottom-0 truncate fade fade-up px-2 pt-8 pb-2 text-center font-bold text-white">
                            {name()}
                        </div>
                    )}
                    {/* Over the picture, under the badges: an extension may play a preview there. */}
                    <Slot name="card.media" ctx={props.item} class="absolute inset-0" />
                    {/* The whole picture, clicks passing through: each extension places its badges in the corner it wants. They give way to the hover actions. */}
                    {/* Before the badges: they read it (card.css) to lift what sits at the bottom above it. */}
                    {pct() > 0 && pct() < 100 && (
                        <div class="card-progress">
                            <div style={{ width: `${pct()}%` }} />
                        </div>
                    )}
                    <Slot name="card.badges" ctx={props.item} class="pointer-events-none absolute inset-0 transition-opacity [@media(hover:hover)]:group-hover:opacity-0" />
                    {active() && <Icon name={has(props.item.Id) ? 'check_circle' : 'radio_button_unchecked'} class="absolute top-2 left-2 text-white" />}
                </div>
                    {/* Outside the clipped frame, to follow an open panel (card.css). A remote has no hover: on TV these never show, and every card would build, style and offer them to the arrows for nothing. */}
                    {acts && !active() && !isTv() && (
                        <div class="card-actions pointer-events-auto absolute inset-x-2 bottom-2 hidden items-end justify-between opacity-0 transition-opacity group-hover:opacity-100 [@media(hover:hover)]:flex">
                            {playable(props.item) && (
                                <Link
                                    href={`/web/items/${props.item.Id}/play`}
                                    data-ticks={info().PlaybackPositionTicks}
                                    data-media={props.item.MediaType}
                                    class="btn icon h-8.5 w-8.5 border border-play-edge bg-play text-accent-on"
                                    tabindex={-1}
                                    aria-label={t('common.play')}
                                    title={t('common.play')}
                                >
                                    <Icon name="play_arrow" />
                                </Link>
                            )}
                            <div class="ml-auto flex">
                                <For
                                    each={[
                                        ['check', 'library.card.played', () => info().Played, togglePlayed],
                                        ['favorite', 'library.card.favorite', () => info().IsFavorite, toggleFavorite],
                                        ['more_vert', 'library.card.more', () => false, undefined],
                                    ] as const}
                                >
                                    {([icon, label, on, toggle]) => (
                                        <button
                                            type="button"
                                            class={`icon h-8.5 w-8.5 [text-shadow:0_0_2px_rgba(0,0,0,.8)] ${on() ? 'text-accent' : 'text-white'}`}
                                            tabindex={-1}
                                            aria-label={t(label)}
                                            title={t(label)}
                                            onClick={() => (toggle ? void toggle(props.item).then(setData) : openMenu())}
                                        >
                                            <Icon name={icon} />
                                        </button>
                                    )}
                                </For>
                            </div>
                        </div>
                    )}
                    {info().Played && (
                        <span class="card-mark absolute top-2 right-2 flex h-6 w-6 items-center justify-center rounded-full bg-badge text-accent-on">
                            <Icon name="check" size={16} />
                        </span>
                    )}
                    {!info().Played && count() > 0 && (
                        <span class="card-mark absolute top-2 right-2 min-w-6 rounded-full bg-badge px-1.5 text-center text-xs leading-6 font-bold text-accent-on">
                            {count() > 99 ? '99+' : count()}
                        </span>
                    )}
            </div>
            {caption()}
            <Show when={pop()}>
                <div id={pop() === 'open' ? 'card-pop' : undefined} class="card-pop" data-closing={pop() === 'closing' ? '' : undefined}>
                    <div
                        class="card-pop-media"
                        ref={(m) => {
                            media = m;
                            // The poster already decoded: it shows now, where the backdrop will take over.
                            if (poster?.getAttribute('src')) m.appendChild(poster.cloneNode());
                        }}
                    />
                </div>
            </Show>
        </div>
    );
}
