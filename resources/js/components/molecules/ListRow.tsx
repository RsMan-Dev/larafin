import { Link } from '../../lib/inertia';
import { createSignal, For, Show } from 'solid-js';
import { userId } from '../../lib/api';
import { Items_showForUser } from '../../api/apis/Items';
import { imageUrl, itemHref, toggleFavorite, togglePlayed } from '../../lib/items';
import type { Entry } from '../../lib/items';
import { isTv } from '../../hooks/appearance';
import { createLongPress } from '../../hooks/longPress';
import Icon from '../atoms/Icon';
import { loadItemMenu, openItemMenu } from '../organisms/ItemMenu/open';
import type { MenuContext } from '../organisms/ItemMenu/commands';
import { active, has, toggle } from '../organisms/Library/selectionStore';

// Safari sends no contextmenu on a long press: the hold is timed here, as in Card.
const SAFARI = /safari/i.test(navigator.userAgent) && !/chrome|android/i.test(navigator.userAgent);
const VIDEO = ['Movie', 'Episode', 'MusicVideo', 'Video', 'Trailer', 'Recording'];
const MARKABLE = ['AudioPodcast', 'AudioBook', 'Series', 'Season', 'BoxSet', 'Book'];
const UNRATABLE = ['Program', 'Timer', 'SeriesTimer', 'CollectionFolder', 'UserView', 'Channel'];

/** jellyfin-web's rule: videos, podcasts, audiobooks and containers have a Played button; music tracks do not. */
export const canMarkPlayed = (item: Entry): boolean => VIDEO.includes(item.Type) || MARKABLE.includes(item.Type);

/** Any item with user data can be favourited, except live-TV and library entries. */
export const canRate = (item: Entry): boolean => !!item.UserData && !UNRATABLE.includes(item.Type);

const action = (icon: string, label: string, on: boolean | undefined, click: () => void) => (
    <button
        type="button"
        class={`icon h-[2.1rem] w-[2.1rem] [text-shadow:0_0_2px_rgba(0,0,0,.8)] ${on ? 'text-accent' : 'text-white'}`}
        data-nav
        aria-label={label}
        onClick={click}
    >
        <Icon name={icon} />
    </button>
);

/** A list row: optional image or number, name and lines, side texts, and the Played, Favorite and menu buttons. */
export default function ListRow(props: {
    item: Entry;
    href?: string;
    index?: number | string | null;
    image?: 'none' | 'small' | 'large';
    imageKind?: 'Primary' | 'Thumb';
    lines?: (string | null | undefined)[];
    overview?: boolean;
    side?: string[];
    progress?: boolean;
    onPlay?: () => void;
    played?: boolean;
    favorite?: boolean;
    more?: boolean;
    menu?: MenuContext;
}) {
    const kind = props.image ?? 'none';
    const [data, setData] = createSignal(props.item.UserData);
    const [gone, setGone] = createSignal(false);
    const [failed, setFailed] = createSignal(false);
    const src = () => (failed() || kind === 'none' ? null : imageUrl(props.item, props.imageKind ?? 'Primary', kind === 'large' ? 400 : 200));
    const pct = () => data()?.PlayedPercentage ?? 0;
    const overview = () => ('Overview' in props.item ? props.item.Overview : null);
    // As Card: the menu works on the whole item, a list row lacks the media sources some commands need.
    const openMenu = () => (
        void loadItemMenu(),
        void Items_showForUser({ path: { userId: userId(), itemId: props.item.Id } })
            .catch(() => props.item)
            .then((item) => openItemMenu(item, props.menu))
            .then((outcome) => outcome === 'removed' && setGone(true)));
    let row!: HTMLDivElement;
    createLongPress(() => row, openMenu, 550, (e) => e.pointerType === 'touch' && SAFARI);
    const play = (cls: string) => (
        <button type="button" class={`bare pointer-events-auto ${cls} grid place-items-center text-white`} data-nav aria-label={`Lire ${props.item.Name ?? ""}`} onClick={() => props.onPlay?.()}>
            <Icon name="play_arrow" />
        </button>
    );

    return (
        <div
            ref={row}
            class={`group relative flex items-center space-x-3 rounded-lg px-3 py-2 hover:bg-white/5 ${has(props.item.Id) ? 'bg-white/15' : ''} ${gone() ? 'hidden' : ''}`}
            onContextMenu={(e) => (e.preventDefault(), openMenu())}
        >
            <Link
                href={props.href ?? itemHref(props.item)}
                class="focusable absolute inset-0 rounded-lg"
                data-nav
                onClick={(e: MouseEvent) => active() && (e.preventDefault(), toggle(props.item))}
            />
            <div class="pointer-events-none relative flex min-w-0 flex-1 items-center space-x-3">
                <Show when={kind !== 'none'}>
                    <div class={`relative shrink-0 overflow-hidden rounded bg-raised ${kind === 'large' ? 'h-[5.625rem] w-40' : 'h-12 w-12'}`}>
                        <Show when={src()}>
                            {(s) => <img src={s()} alt="" loading="lazy" class="h-full w-full object-cover" onError={() => setFailed(true)} />}
                        </Show>
                        <Show when={props.onPlay}>{play('absolute inset-0')}</Show>
                        <Show when={props.progress && pct() > 0 && pct() < 100}>
                            <div class="absolute inset-x-0 bottom-0 h-1 bg-black/50">
                                <div class="h-full bg-soft" style={{ width: `${pct()}%` }} />
                            </div>
                        </Show>
                    </div>
                </Show>
                <Show
                    when={props.onPlay && kind === 'none'}
                    fallback={
                        <Show when={props.index != null}>
                            <span class="w-8 shrink-0 text-center text-muted">{props.index}</span>
                        </Show>
                    }
                >
                    {/* a numbered row shows its number, the play button on hover or focus, as Jellyfin's track lists */}
                    <Show when={props.index != null} fallback={play('btn icon')}>
                        <span class="relative grid h-10 w-10 shrink-0 place-items-center text-muted">
                            <span class="group-hover:invisible group-focus-within:invisible">{props.index}</span>
                            {play('absolute inset-0 rounded-full opacity-0 hover:bg-white/10 focus:opacity-100 group-hover:opacity-100')}
                        </span>
                    </Show>
                </Show>
                <div class="min-w-0 flex-1">
                    <For each={(props.lines ?? [props.item.Name]).filter(Boolean)}>
                        {(line, i) => <div class={i() ? 'truncate text-sm text-muted' : 'truncate font-semibold'}>{line}</div>}
                    </For>
                    <Show when={props.overview && overview()}>
                        <p class="line-clamp-3 text-sm text-soft">{overview()}</p>
                    </Show>
                </div>
                <Show when={props.side?.length}>
                    <div class="hidden shrink-0 space-x-4 text-sm text-muted md:block">
                        <For each={props.side}>{(s) => <span>{s}</span>}</For>
                    </div>
                </Show>
            </div>
            <Show when={!isTv()}>
                <div class="pointer-events-auto relative flex shrink-0">
                    <Show when={(props.played ?? true) && canMarkPlayed(props.item)}>
                        {action('check', 'Vu', data()?.Played, () => void togglePlayed({ ...props.item, UserData: data() }).then(setData))}
                    </Show>
                    <Show when={(props.favorite ?? true) && canRate(props.item)}>
                        {action('favorite', 'Favori', data()?.IsFavorite, () => void toggleFavorite({ ...props.item, UserData: data() }).then(setData))}
                    </Show>
                    <Show when={props.more ?? true}>{action('more_vert', 'Plus', false, openMenu)}</Show>
                </div>
            </Show>
        </div>
    );
}
