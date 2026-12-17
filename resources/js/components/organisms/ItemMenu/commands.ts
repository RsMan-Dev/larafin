import { isItem } from '../../../lib/items';
import type { Entry } from '../../../lib/items';
import { t } from '../../../lib/i18n';
import type { Access } from './access';

/** `run` is an extension's own command, added by the `item.menu` filter. */
export type Command = { id: string; name: string; icon: string; danger?: boolean; group?: 'top' | 'main' | 'more' | 'remove'; run?: () => Promise<'none' | 'changed' | 'removed' | void> | void };

/** Where the menu opens: drives the entries that only make sense in a list, playlist or collection. */
export type MenuContext = {
    inList?: boolean;
    /** The list the item sits in, for "play from here". */
    siblings?: Entry[];
    playlistId?: string;
    collectionId?: string;
    playerActive?: boolean;
    canQueue?: boolean;
    /** Entries that need a host page: present only when it supplies the handler. */
    onSelect?: () => void;
    onRecord?: () => void;
    /** The user's playlists holding the item, from `Playlists_ofItem`, one entry per playlist. */
    memberOf?: { Id: string; Name: string; entryIds: string[] }[];
    /** The "watch later" playlist id, from the display preferences. */
    watchLaterId?: string;
};

const NOT_COLLECTABLE = ['Genre', 'MusicGenre', 'Studio', 'UserView', 'CollectionFolder', 'Audio', 'Program', 'TvChannel', 'Photo', 'Book', 'BoxSet', 'Playlist', 'Person'];
const NOT_LISTABLE = ['Genre', 'MusicGenre', 'Studio', 'UserView', 'CollectionFolder', 'Program', 'TvChannel', 'Photo', 'Book', 'Playlist', 'Person'];
const IDENTIFY = ['Movie', 'Trailer', 'Series', 'BoxSet', 'Person', 'Book', 'MusicAlbum', 'MusicArtist', 'MusicVideo'];
const WATCHABLE = ['Movie', 'Series', 'Season', 'Episode', 'MusicVideo', 'Video'];
const FOLDER_DOWNLOAD = ['Season', 'Series', 'MusicAlbum', 'BoxSet'];
const TOP = ['played', 'favorite', 'watchlater', 'removefromwatchlater', 'addtoplaylist'];
const MORE = ['addtocollection', 'downloadall', 'download', 'copystreamurl', 'moremediainfo'];
export const ADMIN = ['edit', 'editimages', 'editsubtitles', 'editlyrics', 'identify', 'refresh', 'editplaylist', 'delete'];
const groupOf = (id: string): Command['group'] => (TOP.includes(id) ? 'top' : id.startsWith('removefrom:') ? 'remove' : MORE.includes(id) || ADMIN.includes(id) ? 'more' : 'main');

const isLiveTv = (item: Entry) => ('CollectionType' in item && item.CollectionType === 'livetv') || item.Type === 'Program' || item.Type === 'TvChannel';
const view = (item: Entry) => item.Type === 'UserView' || item.Type === 'CollectionFolder';
/** Whether the item can go in a playlist (the "add to playlist" entry, and the lookup of the playlists holding it). */
export const canPlaylist = (item: Entry) => !NOT_LISTABLE.includes(item.Type) && !!(('IsFolder' in item && item.IsFolder) || item.MediaType);

/** The 34 commands of Jellyfin's `getCommands`, in its order, with its role and rights conditions. */
export function getCommands(item: Entry, a: Access, ctx: MenuContext = {}): Command[] {
    const out: Command[] = [];
    const add = (when: unknown, id: string, name: string, icon: string, danger?: boolean) => {
        if (when) out.push({ id, name, icon, danger, group: groupOf(id) });
    };
    const type = item.Type;
    const folder = 'IsFolder' in item && item.IsFolder;
    const playable = item.MediaType === 'Video' || item.MediaType === 'Audio' || item.MediaType === 'Book' || (folder && !view(item) && !isLiveTv(item));
    const downloadable = 'CanDownload' in item && !!item.CanDownload && a.download;
    const inPlaylist = !!ctx.playlistId && 'PlaylistItemId' in item;
    const hasUserData = !!item.UserData && !view(item) && !isLiveTv(item);
    const played = !!item.UserData?.Played;
    const favorite = !!item.UserData?.IsFavorite;
    const memberOf = ctx.memberOf ?? [];
    const later = memberOf.find((m) => m.Id === ctx.watchLaterId);

    add(hasUserData, 'played', t(played ? 'item.menu.markUnplayed' : 'item.menu.markPlayed'), played ? 'remove_done' : 'check');
    add(hasUserData, 'favorite', t(favorite ? 'item.menu.removeFavorite' : 'item.menu.addFavorite'), favorite ? 'favorite' : 'favorite_border');
    add(hasUserData && WATCHABLE.includes(type) && !later, 'watchlater', t('item.menu.watchLater'), 'watch_later');
    add(!!later && ctx.playlistId !== ctx.watchLaterId, 'removefromwatchlater', t('item.menu.removeFromList', { name: later?.Name ?? '' }), 'watch_later');
    add(canPlaylist(item), 'addtoplaylist', t('item.menu.addToPlaylist'), 'playlist_add');
    add(playable && item.MediaType !== 'Photo', 'resume', t('common.play'), 'play_arrow');
    add(type === 'PhotoAlbum', 'slideshow', t('item.menu.slideshow'), 'slideshow');
    add(ctx.inList && playable && type !== 'Program' && type !== 'TvChannel', 'playallfromhere', t('item.menu.playFromHere'), 'playlist_play');
    add(ctx.playerActive, 'stop', t('item.menu.stop'), 'stop');
    add(ctx.playerActive, 'clearqueue', t('item.menu.clearQueue'), 'clear_all');
    add(ctx.canQueue && playable, 'queue', t('item.menu.enqueue'), 'queue_music');
    add(ctx.canQueue && playable, 'queuenext', t('item.menu.playNext'), 'queue_play_next');
    add((folder || type === 'MusicArtist' || type === 'MusicGenre') && !view(item) && !isLiveTv(item), 'shuffle', t('item.menu.shuffle'), 'shuffle');
    add(['Audio', 'MusicAlbum', 'MusicArtist', 'MusicGenre'].includes(type), 'instantmix', t('item.menu.instantMix'), 'explore');
    add(ctx.onSelect && !isLiveTv(item), 'multiselect', t('item.menu.select'), 'check_circle');
    add(a.collections && !NOT_COLLECTABLE.includes(type), 'addtocollection', t('item.menu.addToCollection'), 'add_box');
    add(downloadable && FOLDER_DOWNLOAD.includes(type), 'downloadall', t('item.menu.downloadAll'), 'file_download');
    add(downloadable && !folder && ['Video', 'Audio', 'Photo'].includes(item.MediaType ?? ''), 'download', t('item.menu.download'), 'file_download');
    add(downloadable && !folder && ['Video', 'Audio', 'Photo'].includes(item.MediaType ?? ''), 'copystreamurl', t('item.menu.copyStreamUrl'), 'link');
    add('CanDelete' in item && item.CanDelete && !view(item), 'delete', type === 'Playlist' ? t('item.menu.deletePlaylist') : t('common.delete'), 'delete', true);
    add(type === 'Playlist' && item.CanDelete, 'editplaylist', t('item.menu.editPlaylist'), 'edit');
    add(a.admin && type !== 'Program' && !view(item), 'edit', t('item.menu.editMetadata'), 'edit');
    add(a.admin && type !== 'Program', 'editimages', t('item.menu.editImages'), 'image');
    add((a.admin || a.subtitles) && item.MediaType === 'Video' && type !== 'Program', 'editsubtitles', t('item.menu.editSubtitles'), 'closed_caption');
    add(a.admin && item.MediaType === 'Audio', 'editlyrics', t('item.menu.editLyrics'), 'lyrics');
    add(a.admin && IDENTIFY.includes(type), 'identify', t('item.menu.identify'), 'search');
    add(isItem(item) && item.MediaSources?.length, 'moremediainfo', t('item.menu.mediaInfo'), 'info');
    add(ctx.onRecord && type === 'Program', 'record', t('item.menu.record'), 'fiber_manual_record');
    add(a.admin && type !== 'Program', 'refresh', t('item.menu.refreshMetadata'), 'refresh');
    add(inPlaylist, 'removefromplaylist', t('item.menu.removeFromPlaylist'), 'remove');
    for (const m of memberOf) if (m !== later && m.Id !== ctx.playlistId) add(true, `removefrom:${m.Id}`, t('item.menu.removeFromList', { name: m.Name }), 'playlist_remove');
    add(inPlaylist, 'movetop', t('item.menu.moveTop'), 'vertical_align_top');
    add(inPlaylist, 'movebottom', t('item.menu.moveBottom'), 'vertical_align_bottom');
    add(ctx.collectionId, 'removefromcollection', t('item.menu.removeFromCollection'), 'remove');
    add(item.Type === 'Audio' && item.AlbumId, 'albumlink', t('item.menu.viewAlbum'), 'album');
    add(item.Type === 'Audio' && (item.ArtistItems as unknown[] | undefined)?.length, 'artistlink', t('item.menu.viewArtist'), 'person');
    add(item.Type === 'Audio' && item.HasLyrics, 'lyricslink', t('item.menu.viewLyrics'), 'lyrics');
    return [...out.filter((c) => !ADMIN.includes(c.id)), ...out.filter((c) => ADMIN.includes(c.id))];
}
