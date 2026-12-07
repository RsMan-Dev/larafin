import { createResource, For, Show } from 'solid-js';
import { userId } from '../../../lib/api';
import { isItem, listItems, type Entry } from '../../../lib/items';
import { clock } from '../../../lib/time';
import { Items_indexUsersByUserId } from '../../../api/apis/Items';
import ListRow from '../../molecules/ListRow';
import { start } from '../Library/selectionStore';
import { playIds } from './playback';
import Shelf from '../../molecules/Shelf';

// The disc a track sits on; 1 when the server gives none.
const disc = (t: Entry) => (isItem(t) ? t.ParentIndexNumber : null) ?? 1;

/** The tracks of an album: disc headings when there are several, one play button per track that queues the rest. */
export function Tracks(props: { id: string }) {
    const [tracks] = createResource(() =>
        listItems<Entry>(Items_indexUsersByUserId({ path: { userId: userId() }, query: { parentId: props.id, sortBy: 'ParentIndexNumber,IndexNumber,SortName', limit: 500, fields: 'ArtistItems' } })),
    );
    const discs = () => new Set((tracks() ?? []).map(disc));
    const multi = () => discs().size > 1;
    const from = (at: number) => () => playIds((tracks() ?? []).slice(at).map((t) => t.Id));
    // The track's artists, named only when they differ from the album artist (as jellyfin-web does).
    const credit = (t: Entry) => {
        const i = isItem(t) ? t : undefined;
        const names = (i?.ArtistItems ?? []).map((a) => a.Name).join(', ');
        return names !== i?.AlbumArtist ? names : null;
    };

    return (
        <Show when={tracks()?.length}>
            <section class="mb-10">
                <h2 class="mb-3 text-[1.4rem] font-semibold">Pistes</h2>
                <ol class="divide-y divide-line">
                    <For each={tracks()}>
                        {(t, i) => (
                            <>
                                <Show when={multi() && (i() === 0 || disc(tracks()![i() - 1]) !== disc(t))}>
                                    <li class="px-3 pb-1 pt-4 font-semibold text-soft">Disque {disc(t)}</li>
                                </Show>
                                <li>
                                    <ListRow
                                        item={t}
                                        image="none"
                                        index={isItem(t) ? t.IndexNumber : undefined}
                                        onPlay={from(i())}
                                        lines={[t.Name, credit(t)]}
                                        side={isItem(t) && t.RunTimeTicks ? [clock(t.RunTimeTicks / 1e7)] : []}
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
export function MoreFromArtist(props: { item: Entry }) {
    const artist = () => props.item.Type === 'MusicArtist';
    const owners = () => (isItem(props.item) ? (props.item.AlbumArtists ?? props.item.ArtistItems) : null) ?? [];
    const query = () => {
        const base = { includeItemTypes: 'MusicAlbum', recursive: true, excludeItemIds: props.item.Id, sortBy: 'PremiereDate,ProductionYear,SortName', sortOrder: 'Descending', limit: 50 };
        return artist() ? { ...base, contributingArtistIds: props.item.Id } : { ...base, albumArtistIds: owners().map((a) => a.Id ?? '').join(',') };
    };

    return (
        <Show when={artist() || owners().length}>
            <Shelf
                title={artist() ? 'Apparaît sur' : `Plus de ${owners()[0]?.Name}`}
                load={() => listItems<Entry>(Items_indexUsersByUserId({ path: { userId: userId() }, query: query() }))}
                shape="square"
            />
        </Show>
    );
}
