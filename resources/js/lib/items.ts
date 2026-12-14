// Item helpers the pages share: image URLs, links, runtimes, the favourite and played toggles.
import { authToken, userId } from './api';
import { Userdata_favoriteForUser, Userdata_playedForUser, Userdata_unfavoriteForUser, Userdata_unplayedForUser } from '../api/apis/Userdata';
import type { Channel, EntryResource, Item, Named, Person, Program, UserDataResource, View } from '../api/types.gen';
import { t, time } from './i18n';

/** Anything the API writes as an item: each extends `BaseItem` and is told apart by its `Type`. */
export type Entry = Item | EntryResource | View | Named | Person | Channel | Program;

// Checked both ways against Item['Type']: tsc fails when the spec adds or drops a kind.
const ITEM_KINDS = [
    'Movie', 'Series', 'Season', 'Episode', 'Audio', 'AudioBook', 'MusicAlbum', 'MusicArtist', 'MusicVideo',
    'Video', 'Book', 'Photo', 'PhotoAlbum', 'BoxSet', 'Playlist', 'Trailer', 'Recording',
] as const satisfies readonly Item['Type'][];
export type ItemKindsComplete<Missing extends never = Exclude<Item['Type'], (typeof ITEM_KINDS)[number]>> = Missing;

/** A library item, as opposed to a folder, a name, a person, a channel or a programme. */
export const isItem = (entry: Entry): entry is Item => (ITEM_KINDS as readonly string[]).includes(entry.Type);

/** An item list's items; an empty list when the call fails, so a shelf just hides. */
export const listItems = <T>(call: Promise<{ Items: T[] }>) => call.then((r) => r.Items, (): T[] => []);

export type ImageKind = 'Primary' | 'Backdrop' | 'Thumb' | 'Logo' | 'Banner' | 'Disc';

export const downloadUrl = (id: string) => `/Items/${id}/Download?ApiKey=${encodeURIComponent(authToken())}`;

/** Image URL with jellyfin-web fallbacks to the parent item, or null when no tag exists. */
/** jellyfin-web's details backdrop: the item's own backdrop, else its thumb, never a parent's. */
export function detailBackdrop(item: Entry): string | null {
    // As Jellyfin: an episode or a season without its own backdrop takes its series'.
    const backdrop = imageUrl(item, 'Backdrop', 1920);
    if (backdrop) return backdrop;
    return item.ImageTags?.Thumb ? imageUrl(item, 'Thumb', 1920) : null;
}

export function imageUrl(item: Entry, kind: ImageKind, maxWidth: number): string | null {
    const url = (id: string | null | undefined, tag: string | null | undefined) =>
        id && tag
            ? `/Items/${id}/Images/${kind === 'Backdrop' ? 'Backdrop/0' : kind}?fillWidth=${maxWidth}&quality=96&tag=${tag}`
            : null;
    const tags = item.ImageTags ?? {};
    switch (kind) {
        case 'Primary':
            return url(item.Id, tags.Primary) ?? ('SeriesId' in item ? url(item.SeriesId, item.SeriesPrimaryImageTag) : null);
        case 'Backdrop':
            return (
                url(item.Id, item.BackdropImageTags?.[0]) ??
                ('ParentBackdropItemId' in item ? url(item.ParentBackdropItemId, item.ParentBackdropImageTags?.[0]) : null)
            );
        case 'Thumb':
            return (
                url(item.Id, tags.Thumb) ??
                ('ParentThumbItemId' in item ? url(item.ParentThumbItemId, item.ParentThumbImageTag) : null) ??
                imageUrl(item, 'Backdrop', maxWidth)
            );
        case 'Logo':
            return url(item.Id, tags.Logo) ?? ('ParentLogoItemId' in item ? url(item.ParentLogoItemId, item.ParentLogoImageTag) : null);
        default:
            return url(item.Id, tags.Banner);
    }
}

export function itemHref(item: Entry): string {
    if ('CollectionType' in item && item.CollectionType === 'livetv') return '/web/livetv/programs';
    // plain folders and photo albums open as a list of their children, as Jellyfin's list view
    return ['CollectionFolder', 'UserView', 'Folder', 'PhotoAlbum'].includes(item.Type)
        ? `/web/libraries/${item.Id}`
        : `/web/items/${item.Id}`;
}

const TICKS_PER_MINUTE = 600_000_000;

export function ticksToMinutes(ticks?: number | null): number {
    return Math.round((ticks ?? 0) / TICKS_PER_MINUTE);
}

/** « 1 h 52 min » or « 41 min ». */
export function formatRuntime(ticks?: number | null): string {
    const minutes = ticksToMinutes(ticks);
    const hours = Math.floor(minutes / 60);
    return hours > 0 ? t('app.items.hoursMinutes', { hours, minutes: minutes % 60 }) : t('app.items.minutes', { minutes });
}

/** « Se terminera à 12:53 » for the time left after the playback position, or null without a runtime. */
export function endsAt(ticks?: number | null, positionTicks?: number | null): string | null {
    if (ticks == null) return null;
    const end = new Date(Date.now() + (ticks - (positionTicks ?? 0)) / 10_000);
    return t('app.items.endsAt', { time: time(end) });
}

export function yearLine(item: Entry): string | null {
    if (item.Type === 'Series') {
        const end = item.Status === 'Continuing' ? t('app.items.inProduction') : item.EndDate?.slice(0, 4);
        return [item.ProductionYear, end].filter(Boolean).join(' - ') || null;
    }
    if (item.Type === 'Episode' && item.ParentIndexNumber != null && item.IndexNumber != null) {
        return `S${item.ParentIndexNumber}:E${item.IndexNumber} - ${item.Name}`;
    }
    return 'ProductionYear' in item && item.ProductionYear != null ? String(item.ProductionYear) : null;
}

export function toggleFavorite(item: Entry): Promise<UserDataResource> {
    const path = { userId: userId(), itemId: item.Id };
    return item.UserData?.IsFavorite ? Userdata_unfavoriteForUser({ path }) : Userdata_favoriteForUser({ path });
}

export function togglePlayed(item: Entry): Promise<UserDataResource> {
    const path = { userId: userId(), itemId: item.Id };
    return item.UserData?.Played ? Userdata_unplayedForUser({ path }) : Userdata_playedForUser({ path });
}
