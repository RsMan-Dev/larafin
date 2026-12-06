import { router } from '../../../lib/inertia';
import { api, userId } from '../../../lib/api';
import { downloadUrl } from '../../../lib/items';
import type { BaseItem, ItemsResult } from '../../../types';
import { openEditor, type EditorKind } from '../Editors';
import { player } from '../../../player/controller';
import { addToCollection, addToPlaylist } from './AddTo';
import type { MenuContext } from './commands';
import { deleteItem } from './Delete';
import { showMediaInfo } from './MediaInfo';
import { editPlaylist } from './PlaylistEdit';
import { playItem } from '../Item/playback';
import { refreshItem } from './Refresh';
import { Collections_remove } from '../../../api/apis/Collections';
import { Playlists_moveItem, Playlists_remove } from '../../../api/apis/Playlists';
import { Recordings_cancelSeriesTimer, Recordings_cancelTimer } from '../../../api/apis/Recordings';

/** What the host should do afterwards: nothing, reload the item, or drop it from its list. */
export type Outcome = 'none' | 'changed' | 'removed';

const EDITORS: Record<string, EditorKind> = {
    edit: 'metadata',
    editimages: 'images',
    editsubtitles: 'subtitles',
    editlyrics: 'lyrics',
    identify: 'identify',
};

// Queue controls are optional parts of the player contract.
type Queue = { stop?: () => void; enqueue?: (ids: string[]) => void; playNext?: (ids: string[]) => void; clearQueue?: () => void };
const queue = player as unknown as Queue;

const visit = (url: string) => void router.visit(url);
const changed = (ok: boolean): Outcome => (ok ? 'changed' : 'none');

/** Items to play for a folder, artist or genre, shuffled when asked. */
async function expand(item: BaseItem, shuffle: boolean): Promise<string[]> {
    const scope: Record<string, string> =
        item.Type === 'MusicArtist' ? { ArtistIds: item.Id } : item.Type === 'MusicGenre' || item.Type === 'Genre' ? { GenreIds: item.Id } : { ParentId: item.Id };
    const r = await api<ItemsResult>('/Items', {
        query: { ...scope, Recursive: true, MediaTypes: 'Audio,Video', SortBy: shuffle ? 'Random' : 'SortName', Limit: 300, userId: userId() },
    });
    return r.Items.map((i) => i.Id);
}

function download(id: string) {
    const a = document.createElement('a');
    a.href = downloadUrl(id);
    a.download = '';
    a.click();
}

/** Runs one menu command on an item. */
export async function runCommand(id: string, item: BaseItem, ctx: MenuContext): Promise<Outcome> {
    const ids = () => (item.IsFolder ? expand(item, false) : Promise.resolve([item.Id]));
    if (EDITORS[id]) return changed(await openEditor(EDITORS[id], item));
    switch (id) {
        case 'slideshow':
            return await playItem(item), 'none';
        case 'resume':
            return visit(`/web/items/${item.Id}/play`), 'none';
        case 'playallfromhere': {
            const list = ctx.siblings ?? [item];
            await player.play(list.slice(Math.max(0, list.findIndex((i) => i.Id === item.Id))).map((i) => i.Id));
            return 'none';
        }
        case 'stop':
            return (queue.stop ?? player.pause)(), 'none';
        case 'clearqueue':
            return queue.clearQueue?.(), 'none';
        case 'queue':
            return queue.enqueue?.(await ids()), 'none';
        case 'queuenext':
            return queue.playNext?.(await ids()), 'none';
        case 'shuffle':
            await player.play(await expand(item, true));
            return 'none';
        case 'instantmix': {
            const mix = await api<ItemsResult>(`/Items/${item.Id}/InstantMix`, { query: { userId: userId(), limit: 200 } });
            await player.play(mix.Items.map((i) => i.Id));
            return 'none';
        }
        case 'multiselect':
            return ctx.onSelect?.(), 'none';
        case 'record':
            return ctx.onRecord?.(), 'none';
        case 'addtocollection':
            return changed(await addToCollection([item]));
        case 'addtoplaylist':
            return changed(await addToPlaylist([item]));
        case 'editplaylist':
            return changed(await editPlaylist(item));
        case 'canceltimer':
            await Recordings_cancelTimer({ path: { id: String(item.TimerId ?? item.Id) } });
            return 'changed';
        case 'cancelseriestimer':
            await Recordings_cancelSeriesTimer({ path: { id: String(item.SeriesTimerId ?? item.Id) } });
            return 'changed';
        case 'download':
            return download(item.Id), 'none';
        case 'downloadall': {
            const r = await api<ItemsResult>('/Items', { query: { ParentId: item.Id, Recursive: true, MediaTypes: 'Audio,Video', userId: userId() } });
            r.Items.forEach((i) => download(i.Id));
            return 'none';
        }
        case 'copystreamurl':
            await navigator.clipboard.writeText(location.origin + downloadUrl(item.Id));
            return 'none';
        case 'delete':
            return (await deleteItem(item)) ? 'removed' : 'none';
        case 'moremediainfo':
            return await showMediaInfo(item), 'none';
        case 'refresh':
            return changed(await refreshItem(item));
        case 'removefromplaylist':
            await Playlists_remove({ path: { id: ctx.playlistId ?? '' }, query: { entry_ids: String(item.PlaylistItemId) } });
            return 'removed';
        case 'movetop':
        case 'movebottom': {
            const total = await api<ItemsResult>(`/Playlists/${ctx.playlistId}/Items`, { query: { userId: userId(), limit: 1 } });
            const index = id === 'movetop' ? 0 : total.TotalRecordCount - 1;
            await Playlists_moveItem({ path: { id: ctx.playlistId ?? '', entry_id: String(item.PlaylistItemId), new_index: index } });
            return 'changed';
        }
        case 'removefromcollection':
            await Collections_remove({ path: { id: ctx.collectionId ?? '' }, query: { ids: item.Id } });
            return 'removed';
        case 'albumlink':
            return visit(`/web/items/${item.AlbumId}`), 'none';
        case 'artistlink':
            return visit(`/web/items/${(item.ArtistItems as { Id: string }[])[0].Id}`), 'none';
        case 'lyricslink':
            return visit(`/web/items/${item.Id}`), 'none';
        default:
            return 'none';
    }
}
