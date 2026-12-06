import type { BaseItem } from '../../../types';
import type { Access } from './access';

export type Command = { id: string; name: string; icon: string; danger?: boolean };

/** Where the menu opens: drives the entries that only make sense in a list, playlist or collection. */
export type MenuContext = {
    inList?: boolean;
    /** The list the item sits in, for "play from here". */
    siblings?: BaseItem[];
    playlistId?: string;
    collectionId?: string;
    playerActive?: boolean;
    canQueue?: boolean;
    /** Entries that need a host page: present only when it supplies the handler. */
    onSelect?: () => void;
    onRecord?: () => void;
};

const NOT_COLLECTABLE = ['Genre', 'MusicGenre', 'Studio', 'UserView', 'CollectionFolder', 'Audio', 'Program', 'TvChannel', 'Timer', 'SeriesTimer', 'Photo', 'Book', 'BoxSet', 'Playlist', 'Person'];
const NOT_LISTABLE = ['Genre', 'MusicGenre', 'Studio', 'UserView', 'CollectionFolder', 'Program', 'TvChannel', 'Timer', 'SeriesTimer', 'Photo', 'Book', 'Playlist', 'Person'];
const IDENTIFY = ['Movie', 'Trailer', 'Series', 'BoxSet', 'Person', 'Book', 'MusicAlbum', 'MusicArtist', 'MusicVideo'];
const FOLDER_DOWNLOAD = ['Season', 'Series', 'MusicAlbum', 'BoxSet'];

const isLiveTv = (item: BaseItem) => item.CollectionType === 'livetv' || item.Type === 'Program' || item.Type === 'TvChannel';
const isTimer = (item: BaseItem) => item.Type === 'Timer' || item.Type === 'SeriesTimer';
const view = (item: BaseItem) => item.Type === 'UserView' || item.Type === 'CollectionFolder';

/** The 34 commands of Jellyfin's `getCommands`, in its order, with its role and rights conditions. */
export function getCommands(item: BaseItem, a: Access, ctx: MenuContext = {}): Command[] {
    const out: Command[] = [];
    const add = (when: unknown, id: string, name: string, icon: string, danger?: boolean) => {
        if (when) out.push({ id, name, icon, danger });
    };
    const type = item.Type;
    const playable = item.MediaType === 'Video' || item.MediaType === 'Audio' || item.MediaType === 'Book' || (!!item.IsFolder && !view(item) && !isLiveTv(item));
    const downloadable = !!item.CanDownload && a.download;
    const inPlaylist = !!ctx.playlistId && !!item.PlaylistItemId;

    add(playable && item.MediaType !== 'Photo', 'resume', 'Lire', 'play_arrow');
    add(type === 'PhotoAlbum', 'slideshow', 'Diaporama', 'slideshow');
    add(ctx.inList && playable && type !== 'Program' && type !== 'TvChannel', 'playallfromhere', 'Lire à partir d’ici', 'playlist_play');
    add(ctx.playerActive, 'stop', 'Arrêter la lecture', 'stop');
    add(ctx.playerActive, 'clearqueue', 'Vider la file d’attente', 'clear_all');
    add(ctx.canQueue && playable, 'queue', 'Ajouter à la file d’attente', 'queue_music');
    add(ctx.canQueue && playable, 'queuenext', 'Lire ensuite', 'queue_play_next');
    add((item.IsFolder || type === 'MusicArtist' || type === 'MusicGenre') && !view(item) && !isLiveTv(item), 'shuffle', 'Mélanger', 'shuffle');
    add(['Audio', 'MusicAlbum', 'MusicArtist', 'MusicGenre'].includes(type), 'instantmix', 'Mix instantané', 'explore');
    add(ctx.onSelect && !isLiveTv(item), 'multiselect', 'Sélectionner', 'check_circle');
    add(a.collections && !NOT_COLLECTABLE.includes(type), 'addtocollection', 'Ajouter à une collection', 'add_box');
    add(!NOT_LISTABLE.includes(type) && (item.IsFolder || item.MediaType), 'addtoplaylist', 'Ajouter à une playlist', 'playlist_add');
    add(a.liveTv && isTimer(item), 'canceltimer', 'Annuler l’enregistrement', 'cancel');
    add(a.liveTv && type === 'SeriesTimer', 'cancelseriestimer', 'Annuler la série', 'cancel');
    add(downloadable && FOLDER_DOWNLOAD.includes(type), 'downloadall', 'Tout télécharger', 'file_download');
    add(downloadable && !item.IsFolder && ['Video', 'Audio', 'Photo'].includes(item.MediaType ?? ''), 'download', 'Télécharger', 'file_download');
    add(downloadable && !item.IsFolder && ['Video', 'Audio', 'Photo'].includes(item.MediaType ?? ''), 'copystreamurl', 'Copier l’URL du flux', 'link');
    add(item.CanDelete && !view(item), 'delete', deleteLabel(type), 'delete', true);
    add(type === 'Playlist' && item.CanDelete, 'editplaylist', 'Modifier la playlist', 'edit');
    add(a.admin && !['Program', 'Timer', 'SeriesTimer'].includes(type) && !view(item), 'edit', 'Modifier les métadonnées', 'edit');
    add(a.admin && !isTimer(item) && type !== 'Program', 'editimages', 'Modifier les images', 'image');
    add((a.admin || a.subtitles) && item.MediaType === 'Video' && type !== 'Program', 'editsubtitles', 'Modifier les sous-titres', 'closed_caption');
    add(a.admin && item.MediaType === 'Audio', 'editlyrics', 'Modifier les paroles', 'lyrics');
    add(a.admin && IDENTIFY.includes(type), 'identify', 'Identifier', 'search');
    add(item.MediaSources?.length, 'moremediainfo', 'Plus d’infos média', 'info');
    add(ctx.onRecord && type === 'Program', 'record', 'Enregistrer / gérer l’enregistrement', 'fiber_manual_record');
    add(a.admin && !['Program', 'Timer', 'SeriesTimer'].includes(type), 'refresh', 'Actualiser les métadonnées', 'refresh');
    add(inPlaylist, 'removefromplaylist', 'Retirer de la playlist', 'remove');
    add(inPlaylist, 'movetop', 'Monter en tête', 'vertical_align_top');
    add(inPlaylist, 'movebottom', 'Descendre en queue', 'vertical_align_bottom');
    add(ctx.collectionId, 'removefromcollection', 'Retirer de la collection', 'remove');
    add(type === 'Audio' && item.AlbumId, 'albumlink', 'Voir l’album', 'album');
    add(type === 'Audio' && (item.ArtistItems as unknown[] | undefined)?.length, 'artistlink', 'Voir l’artiste', 'person');
    add(type === 'Audio' && item.HasLyrics, 'lyricslink', 'Voir les paroles', 'lyrics');
    return out;
}

function deleteLabel(type: string): string {
    return type === 'Playlist' ? 'Supprimer la playlist' : type === 'Timer' ? 'Annuler l’enregistrement' : 'Supprimer';
}
