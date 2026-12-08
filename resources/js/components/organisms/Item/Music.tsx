import { createResource, For } from 'solid-js';
import { userId } from '../../../lib/api';
import { isItem, listItems, type Entry } from '../../../lib/items';
import { clock } from '../../../lib/time';
import { t } from '../../../lib/i18n';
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
    const from = (at: number) => () => playIds((tracks() ?? []).slice(at).map((t) => t.Id));
    // The track's artists, named only when they differ from the album artist (as jellyfin-web does).
    const credit = (t: Entry) => {
        const i = isItem(t) ? t : undefined;
        const names = (i?.ArtistItems ?? []).map((a) => a.Name).join(', ');
        return names !== i?.AlbumArtist ? names : null;
    };

    return (
        <>
            {
        !!tracks()?.length && (
            <section class="mb-10">
                <h2 class="mb-3 text-[1.4rem] font-semibold">{t('item.details.music.tracks')}</h2>
                <ol class="divide-y divide-line">
                    <For each={tracks()}>
                        {(track, i) => (
                            <>
                                {new Set((tracks() ?? []).map(disc)).size > 1 && (i() === 0 || disc(tracks()![i() - 1]) !== disc(track)) && (
                                    <li class="px-3 pb-1 pt-4 font-semibold text-soft">{t('item.details.music.disc', { disc: disc(track) })}</li>
                                )}
                                <li>
                                    <ListRow
                                        item={track}
                                        image="none"
                                        index={isItem(track) ? track.IndexNumber : undefined}
                                        onPlay={from(i())}
                                        lines={[track.Name, credit(track)]}
                                        side={isItem(track) && track.RunTimeTicks ? [clock(track.RunTimeTicks / 1e7)] : []}
                                        menu={{ inList: true, siblings: tracks(), onSelect: () => start(track) }}
                                    />
                                </li>
                            </>
                        )}
                    </For>
                </ol>
            </section>
        )
            }
        </>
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
        (artist() || owners().length > 0) && (
            <Shelf
                title={artist() ? t('item.details.music.appearsOn') : t('item.details.music.moreFrom', { name: owners()[0]?.Name ?? '' })}
                load={() => Items_indexUsersByUserId({ path: { userId: userId() }, query: query() })}
                shape="square"
            />
        )
    );
}
