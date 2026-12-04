import { Link } from 'inertia-adapter-solid';
import { Show, createSignal } from 'solid-js';
import { imageUrl, itemHref, yearLine } from '../api';
import type { BaseItem, CardShape, UserData } from '../types';
import CardMenu, { playable } from './CardMenu';
import Icon from './Icon';

export const SIZE: Record<CardShape, [number, number]> = {
    portrait: [200, 300],
    backdrop: [320, 180],
    square: [200, 200],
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

/** A poster card: image or placeholder, badges, hover actions, caption. */
export default function Card(props: {
    item: BaseItem;
    shape?: CardShape;
    title?: boolean;
    subtitle?: boolean;
    href?: string;
    image?: string | null;
}) {
    const shape = props.shape ?? 'portrait';
    const [w, h] = SIZE[shape];
    const [data, setData] = createSignal<UserData | undefined>(props.item.UserData);
    const [menu, setMenu] = createSignal(false);
    const [failed, setFailed] = createSignal(false);
    const backdrop = shape === 'backdrop';
    const image = () =>
        failed() ? null : props.image !== undefined ? props.image : imageUrl(props.item, backdrop ? 'Thumb' : 'Primary', backdrop ? 640 : 400);
    const name = () => (props.item.Type === 'Episode' ? props.item.SeriesName : props.item.Name);
    const count = () => data()?.UnplayedItemCount ?? 0;
    const pct = () => data()?.PlayedPercentage ?? 0;

    return (
        <div class="group relative shrink-0" style={{ width: `var(--card-${shape})` }}>
            <Link href={props.href ?? itemHref(props.item)} class="focusable absolute inset-0 z-0 rounded-lg" data-nav />
            <div class="pointer-events-none relative">
                <div
                    class="relative overflow-hidden rounded-lg border-2 border-transparent bg-raised transition-colors group-hover:border-white group-focus-within:border-white"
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
                        {(src) => <img src={src()} alt="" loading="lazy" width={w} height={h} class="h-full w-full object-cover" onError={() => setFailed(true)} />}
                    </Show>
                    <Show when={data()?.Played}>
                        <span class="absolute top-2 right-2 flex h-6 w-6 items-center justify-center rounded-full bg-accent text-ink">
                            <Icon name="check" size={16} />
                        </span>
                    </Show>
                    <Show when={!data()?.Played && count() > 0}>
                        <span class="absolute top-2 right-2 min-w-6 rounded-full bg-accent px-1.5 text-center text-xs leading-6 font-bold text-ink">
                            {count() > 99 ? '99+' : count()}
                        </span>
                    </Show>
                    <Show when={pct() > 0 && pct() < 100}>
                        <div class="absolute inset-x-0 bottom-0 h-1 bg-black/50">
                            <div class="h-full bg-accent" style={{ width: `${pct()}%` }} />
                        </div>
                    </Show>
                </div>
                <div class="pointer-events-auto absolute inset-x-2 bottom-2 hidden items-end justify-between opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100 [@media(hover:hover)]:flex">
                    <Show when={playable(props.item)}>
                        <Link
                            href={`/web/items/${props.item.Id}/play`}
                            class="focusable grid h-9 w-9 place-items-center rounded-full bg-accent text-ink"
                            data-nav
                            aria-label="Lire"
                        >
                            <Icon name="play_arrow" />
                        </Link>
                    </Show>
                    <button
                        type="button"
                        class="focusable ml-auto grid h-9 w-9 place-items-center rounded-full bg-black/60 text-white"
                        data-nav
                        aria-label="Plus"
                        onClick={() => setMenu(!menu())}
                    >
                        <Icon name="more_vert" />
                    </button>
                </div>
                <Show when={menu()}>
                    <CardMenu item={props.item} userData={data()} onChange={setData} onClose={() => setMenu(false)} />
                </Show>
            </div>
            <div class="mt-2 px-1 text-center">
                <Show when={props.title ?? true}>
                    <div class="truncate text-sm">{name()}</div>
                </Show>
                <Show when={props.subtitle ?? true}>
                    <div class="truncate text-xs text-muted">{yearLine(props.item)}</div>
                </Show>
            </div>
        </div>
    );
}
