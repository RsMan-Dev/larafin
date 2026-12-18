import { copyText } from '../../../lib/files';
import { router } from '../../../lib/inertia';
import { downloadUrl, isItem, toggleFavorite, togglePlayed } from '../../../lib/items';
import type { Entry } from '../../../lib/items';
import { openEditor, type EditorKind } from '../Editors';
import { player } from '../../../player/controller';
import { addToCollection, addToPlaylist } from './AddTo';
import type { MenuContext } from './commands';
import { deleteItem } from './Delete';
import { showMediaInfo } from './MediaInfo';
import { editPlaylist } from './PlaylistEdit';
import { nativePlay } from '../../../platform/playLink';
import { toast } from '../../../extensions/host';
import { t } from '../../../lib/i18n';
import { descendantIds, instantMix, playItem, shuffle } from '../Item/playback';
import { refreshItem } from './Refresh';
import { Collections_remove } from '../../../api/apis/Collections';
import { Items_index } from '../../../api/apis/Items';
import { Playlists_entries, Playlists_expand, Playlists_moveItem, Playlists_remove } from '../../../api/apis/Playlists';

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

/** Takes the item out of one of its playlists, all its entries there at once. */
async function removeFrom(playlistId: string, ctx: MenuContext): Promise<Outcome> {
    const list = ctx.memberOf?.find((m) => m.Id === playlistId);
    if (!list) return 'none';
    await Playlists_remove({ path: { playlistId }, query: { entryIds: list.entryIds.join(',') } });
    toast(t('item.menu.removedFrom', { name: list.Name }));
    return playlistId === ctx.playlistId ? 'removed' : 'changed';
}

function download(id: string) {
    const a = document.createElement('a');
    a.href = downloadUrl(id);
    a.download = '';
    a.click();
}

/** Runs one menu command on an item. */
export async function runCommand(id: string, item: Entry, ctx: MenuContext): Promise<Outcome> {
    const ids = () => ('IsFolder' in item && item.IsFolder ? descendantIds(item, 'SortName') : Promise.resolve([item.Id]));
    if (id.startsWith('removefrom:')) return removeFrom(id.slice('removefrom:'.length), ctx);
    if (EDITORS[id]) return changed(await openEditor(EDITORS[id], item));
    switch (id) {
        case 'played':
            await togglePlayed(item);
            return 'changed';
        case 'favorite':
            await toggleFavorite(item);
            return 'changed';
        case 'slideshow':
            return await playItem(item), 'none';
        case 'resume':
            if (isItem(item) && item.MediaType === 'Video' && nativePlay([item.Id], item.UserData?.PlaybackPositionTicks)) return 'none';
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
            return await shuffle(item), 'none';
        case 'instantmix':
            return await instantMix(item), 'none';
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
        case 'download':
            return download(item.Id), 'none';
        case 'downloadall': {
            const r = await Items_index({ query: { parentId: item.Id, recursive: true, mediaTypes: 'Audio,Video' } });
            r.Items.forEach((i) => download(i.Id));
            return 'none';
        }
        case 'copystreamurl':
            await copyText(location.origin + downloadUrl(item.Id));
            return 'none';
        case 'delete':
            return (await deleteItem(item)) ? 'removed' : 'none';
        case 'moremediainfo':
            return await showMediaInfo(item), 'none';
        case 'refresh':
            return changed(await refreshItem(item));
        case 'removefromplaylist':
            if (!('PlaylistItemId' in item)) return 'none';
            await Playlists_remove({ path: { playlistId: ctx.playlistId ?? '' }, query: { entryIds: item.PlaylistItemId } });
            return 'removed';
        case 'expand':
            if (!('PlaylistItemId' in item)) return 'none';
            try {
                await Playlists_expand({ path: { playlistId: ctx.playlistId ?? '', entryId: item.PlaylistItemId } });
                return 'changed';
            } catch {
                toast(t('item.menu.addFailed'), 'error');
                return 'none';
            }
        case 'movetop':
        case 'movebottom': {
            if (!('PlaylistItemId' in item)) return 'none';
            const total = await Playlists_entries({ path: { playlistId: ctx.playlistId ?? '' }, query: { limit: 1 } });
            const index = id === 'movetop' ? 0 : total.TotalRecordCount - 1;
            await Playlists_moveItem({ path: { playlistId: ctx.playlistId ?? '', itemId: item.PlaylistItemId, newIndex: index } });
            return 'changed';
        }
        case 'removefromcollection':
            await Collections_remove({ path: { collectionId: ctx.collectionId ?? '' }, query: { ids: item.Id } });
            return 'removed';
        case 'albumlink':
            return visit(`/web/items/${isItem(item) ? item.AlbumId : ''}`), 'none';
        case 'artistlink':
            return visit(`/web/items/${isItem(item) ? (item.ArtistItems?.[0]?.Id ?? '') : ''}`), 'none';
        case 'lyricslink':
            return visit(`/web/items/${item.Id}`), 'none';
        default:
            return 'none';
    }
}
