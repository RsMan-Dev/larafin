// Item helpers the pages share: image URLs, links, runtimes, the favourite and played toggles.
import { api, authToken, userId } from './api';
import type { BaseItem, ItemsResult, UserData } from '../types';

/** An item list's items; an empty list when the call fails, so a shelf just hides. */
export const listItems = (path: string, query: Record<string, string | number | boolean | undefined>) =>
    api<ItemsResult>(path, { query }).then((r) => r.Items, () => [] as BaseItem[]);

export type ImageKind = 'Primary' | 'Backdrop' | 'Thumb' | 'Logo' | 'Banner' | 'Disc';

export const downloadUrl = (id: string) => `/Items/${id}/Download?ApiKey=${encodeURIComponent(authToken())}`;

/** Image URL with jellyfin-web fallbacks to the parent item, or null when no tag exists. */
/** jellyfin-web's details backdrop: the item's own backdrop, else its thumb, never a parent's. */
export function detailBackdrop(item: BaseItem): string | null {
    if (item.BackdropImageTags?.length) return imageUrl(item, 'Backdrop', 1920);
    return item.ImageTags?.Thumb ? imageUrl(item, 'Thumb', 1920) : null;
}

export function imageUrl(item: BaseItem, kind: ImageKind, maxWidth: number): string | null {
    const url = (id: string | undefined, tag: string | undefined) =>
        id && tag
            ? `/Items/${id}/Images/${kind === 'Backdrop' ? 'Backdrop/0' : kind}?fillWidth=${maxWidth}&quality=96&tag=${tag}`
            : null;
    const tags = item.ImageTags ?? {};
    switch (kind) {
        case 'Primary':
            return url(item.Id, tags.Primary) ?? url(item.SeriesId, item.SeriesPrimaryImageTag);
        case 'Backdrop':
            return (
                url(item.Id, item.BackdropImageTags?.[0]) ??
                url(item.ParentBackdropItemId, item.ParentBackdropImageTags?.[0])
            );
        case 'Thumb':
            return (
                url(item.Id, tags.Thumb) ??
                url(item.ParentThumbItemId, item.ParentThumbImageTag) ??
                imageUrl(item, 'Backdrop', maxWidth)
            );
        case 'Logo':
            return url(item.Id, tags.Logo) ?? url(item.ParentLogoItemId, item.ParentLogoImageTag);
        default:
            return url(item.Id, tags.Banner);
    }
}

export function itemHref(item: BaseItem): string {
    if (item.CollectionType === 'livetv') return '/web/livetv/programs';
    // plain folders and photo albums open as a list of their children, as Jellyfin's list view
    return ['CollectionFolder', 'UserView', 'Folder', 'PhotoAlbum'].includes(item.Type)
        ? `/web/libraries/${item.Id}`
        : `/web/items/${item.Id}`;
}

const TICKS_PER_MINUTE = 600_000_000;

export function ticksToMinutes(ticks?: number): number {
    return Math.round((ticks ?? 0) / TICKS_PER_MINUTE);
}

/** « 1 h 52 min » or « 41 min ». */
export function formatRuntime(ticks?: number): string {
    const minutes = ticksToMinutes(ticks);
    const hours = Math.floor(minutes / 60);
    return hours > 0 ? `${hours}h ${minutes % 60}m` : `${minutes}m`;
}

/** « Se terminera à 12:53 » for the time left after the playback position, or null without a runtime. */
export function endsAt(ticks?: number, positionTicks?: number): string | null {
    if (ticks == null) return null;
    const end = new Date(Date.now() + (ticks - (positionTicks ?? 0)) / 10_000);
    const time = end.toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' });
    return `Se terminera à ${time}`;
}

export function yearLine(item: BaseItem): string | null {
    if (item.Type === 'Series') {
        const end = item.Status === 'Continuing' ? 'En production' : item.EndDate?.slice(0, 4);
        return [item.ProductionYear, end].filter(Boolean).join(' - ') || null;
    }
    if (item.Type === 'Episode' && item.ParentIndexNumber != null && item.IndexNumber != null) {
        return `S${item.ParentIndexNumber}:E${item.IndexNumber} - ${item.Name}`;
    }
    return item.ProductionYear != null ? String(item.ProductionYear) : null;
}

async function toggle(item: BaseItem, collection: string, flag: 'IsFavorite' | 'Played'): Promise<UserData> {
    const current = item.UserData?.[flag] ?? false;
    const data = await api<UserData | undefined>(`/Users/${userId()}/${collection}/${item.Id}`, {
        method: current ? 'DELETE' : 'POST',
    });
    return data ?? ({ ...item.UserData, [flag]: !current } as UserData);
}

export function toggleFavorite(item: BaseItem): Promise<UserData> {
    return toggle(item, 'FavoriteItems', 'IsFavorite');
}

export function togglePlayed(item: BaseItem): Promise<UserData> {
    return toggle(item, 'PlayedItems', 'Played');
}
