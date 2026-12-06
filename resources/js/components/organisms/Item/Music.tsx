import { createResource, For, Show } from 'solid-js';
import { api, userId } from '../../../lib/api';
import { clock } from '../../../lib/time';
import type { BaseItem, ItemsResult } from '../../../types';
import ListRow from '../../molecules/ListRow';
import { start } from '../Library/selectionStore';
import { playIds } from './playback';
import Shelf from '../../molecules/Shelf';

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
    // The track's artists, named only when they differ from the album artist (as jellyfin-web does).
    const credit = (t: BaseItem) => {
        const names = ((t.ArtistItems ?? []) as Named[]).map((a) => a.Name).join(', ');
        return names !== t.AlbumArtist ? names : null;
    };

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
                                <li>
                                    <ListRow
                                        item={t}
                                        image="none"
                                        index={t.IndexNumber}
                                        onPlay={from(i())}
                                        lines={[t.Name, credit(t)]}
                                        side={t.RunTimeTicks ? [clock(t.RunTimeTicks / 1e7)] : []}
                                        menu={{ inList: true, siblings: tracks(), onSelect: () => start(t) }}
                                    />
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
