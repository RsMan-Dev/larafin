import { Browse_similar } from '../api/apis/Browse';
import { Items_showForUser } from '../api/apis/Items';
import type { SharedProps } from '../types';

export const FIELDS =
    'PrimaryImageAspectRatio,Overview,Genres,DateCreated,ChildCount,RecursiveItemCount,MediaSourceCount,BasicSyncInfo';
export const IMAGE_QUERY = { imageTypeLimit: 1, enableImageTypes: 'Primary,Backdrop,Thumb,Logo' };

/** Token of the signed-in user, set once by AppShell before rendering. */
let auth: SharedProps['api'] = null;

export function setApi(next: SharedProps['api']) {
    auth = next;
}

export function authToken(): string {
    return auth?.token ?? '';
}

/** The `Authorization` header Jellyfin's API expects, with the user's token once signed in. */
export const authorization = (): string =>
    `MediaBrowser Client="larafin web", Device="Navigateur", DeviceId="larafin-web", Version="1"${auth ? `, Token="${auth.token}"` : ''}`;

export function userId(): string {
    return auth?.user_id ?? '';
}

/** The calls an item's page starts first, shared with the prefetch so both build the same URLs. */
export const itemCalls = (itemId: string) => ({
    item: Items_showForUser({ path: { userId: userId(), itemId } }),
    similar: Browse_similar({ path: { itemId }, query: { limit: 12 } }),
});

export const localKey = (key: string) => `larafin-${userId()}-${key}`;

/** A browser-local setting (the part of the reference that never leaves the device), as a string. */
export const localPref = (key: string, def = ''): string => localStorage.getItem(localKey(key)) ?? def;
