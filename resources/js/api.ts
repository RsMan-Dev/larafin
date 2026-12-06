import type { BaseItem, SharedProps, UserData } from './types';

type Query = Record<string, string | number | boolean | undefined | null>;
export type ImageKind = 'Primary' | 'Backdrop' | 'Thumb' | 'Logo' | 'Banner';

export const FIELDS =
    'PrimaryImageAspectRatio,Overview,Genres,DateCreated,ChildCount,RecursiveItemCount,MediaSourceCount,BasicSyncInfo';
export const IMAGE_QUERY = { ImageTypeLimit: 1, EnableImageTypes: 'Primary,Backdrop,Thumb,Logo' };

/** Token of the signed-in user, set once by AppShell before rendering. */
let auth: SharedProps['api'] = null;

export function setApi(next: SharedProps['api']) {
    auth = next;
}

export function authToken(): string {
    return auth?.token ?? '';
}

export const apiToken = (): string => auth?.token ?? '';

export function userId(): string {
    return auth?.user_id ?? '';
}

export async function api<T>(
    path: string,
    options: { method?: string; query?: Query; body?: unknown; raw?: { data: string; type: string } } = {},
): Promise<T> {
    const params = Object.entries(options.query ?? {}).filter(([, v]) => v != null);
    const qs = new URLSearchParams(params.map(([k, v]) => [k, String(v)])).toString();
    const headers: Record<string, string> = {
        Authorization: `MediaBrowser Client="larafin web", Device="Navigateur", DeviceId="larafin-web", Version="1"${auth ? `, Token="${auth.token}"` : ''}`,
    };
    if (options.body !== undefined) headers['Content-Type'] = 'application/json';
    if (options.raw) headers['Content-Type'] = options.raw.type;
    const res = await fetch(qs ? `${path}?${qs}` : path, {
        method: options.method ?? 'GET',
        headers,
        body: options.raw ? options.raw.data : options.body === undefined ? undefined : JSON.stringify(options.body),
    });
    if (!res.ok) throw new Error(`${res.status} ${path}`);
    if (res.status === 204) return undefined as T;
    const text = await res.text();
    return (text ? JSON.parse(text) : undefined) as T;
}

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
    return item.Type === 'CollectionFolder' || item.Type === 'UserView'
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
