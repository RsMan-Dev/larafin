import { createResource, For, Show } from 'solid-js';
import { Link } from 'inertia-adapter-solid';
import { api, formatRuntime, userId } from '../../api';
import type { BaseItem, ItemsResult } from '../../types';
import Icon from '../Icon';
import { playIds } from './playback';
import Shelf from './Shelf';

type Named = { Name: string; Id: string };

/** The tracks of an album: disc headings when there are several, one play button per track that queues the rest. */
export function Tracks(props: { id: string }) {
    const [tracks] = createResource(() =>
        api<ItemsResult>(`/Users/${userId()}/Items`, {
            query: { ParentId: props.id, SortBy: 'ParentIndexNumber,IndexNumber,SortName', Limit: 500, Fields: 'ArtistItems' },
        }).then((r) => r.Items, () => [] as BaseItem[]),
    );
    const discs = () => new Set((tracks() ?? []).map((t) => t.ParentIndexNumber ?? 1));
    const multi = () => discs().size > 1;
    const from = (at: number) => () => playIds((tracks() ?? []).slice(at).map((t) => t.Id));

    return (
        <Show when={tracks()?.length}>
            <section class="mb-10">
                <h2 class="mb-3 text-[1.4rem] font-semibold">Pistes</h2>
                <ol class="divide-y divide-line">
                    <For each={tracks()}>
                        {(t, i) => (
                            <>
                                <Show when={multi() && (i() === 0 || (tracks()![i() - 1].ParentIndexNumber ?? 1) !== (t.ParentIndexNumber ?? 1))}>
                                    <li class="px-3 pb-1 pt-4 font-semibold text-soft">Disque {t.ParentIndexNumber ?? 1}</li>
                                </Show>
                                <li class="flex items-center">
                                    <button type="button" class="focusable grid h-10 w-10 shrink-0 place-items-center rounded-full text-soft hover:bg-white/10" data-nav aria-label={`Lire ${t.Name}`} onClick={from(i())}>
                                        <Icon name="play_arrow" />
                                    </button>
                                    <Link href={`/web/items/${t.Id}`} class="focusable flex min-w-0 flex-1 justify-between space-x-4 px-3 py-2" data-nav>
                                        <span class="truncate">
                                            {t.IndexNumber != null ? `${t.IndexNumber}. ` : ''}
                                            {t.Name}
                                        </span>
                                        <span class="shrink-0 text-muted">{formatRuntime(t.RunTimeTicks)}</span>
                                    </Link>
                                </li>
                            </>
                        )}
                    </For>
                </ol>
            </section>
        </Show>
    );
}

/** Other albums of the artist: "Appears on" for an artist page, "More from X" for an album or a track. */
export function MoreFromArtist(props: { item: BaseItem }) {
    const artist = () => props.item.Type === 'MusicArtist';
    const owners = () => ((props.item.AlbumArtists ?? props.item.ArtistItems ?? []) as Named[]);
    const query = () => {
        const base = { IncludeItemTypes: 'MusicAlbum', Recursive: true, ExcludeItemIds: props.item.Id, SortBy: 'PremiereDate,ProductionYear,SortName', SortOrder: 'Descending', Limit: 50 };
        return artist() ? { ...base, ContributingArtistIds: props.item.Id } : { ...base, AlbumArtistIds: owners().map((a) => a.Id).join(',') };
    };

    return (
        <Show when={artist() || owners().length}>
            <Shelf
                title={artist() ? 'Apparaît sur' : `Plus de ${owners()[0]?.Name}`}
                path={`/Users/${userId()}/Items`}
                query={query()}
                shape="square"
            />
        </Show>
    );
}
