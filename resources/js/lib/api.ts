import type { SharedProps } from '../types';
import { usePage } from './inertia';

export const FIELDS =
    'PrimaryImageAspectRatio,Overview,Genres,DateCreated,ChildCount,RecursiveItemCount,MediaSourceCount,BasicSyncInfo';
export const IMAGE_QUERY = { imageTypeLimit: 1, enableImageTypes: 'Primary,Backdrop,Thumb,Logo' };

/** A token for pages whose props carry none yet (the setup wizard, before its account exists). */
let fallback: SharedProps['api'] = null;

export function setApi(next: SharedProps['api']) {
    fallback = next;
}

// Read on every request from the shown page's shared props: after a logout, calls go out without a token.
const auth = () => usePage<SharedProps>().props?.api ?? fallback; // i18n-ignore

export function authToken(): string {
    return auth()?.token ?? '';
}

/** The `Authorization` header Jellyfin's API expects, with the user's token once signed in. */
export const authorization = (): string =>
    `MediaBrowser Client="larafin web", Device="Navigateur", DeviceId="larafin-web", Version="1"${auth() ? `, Token="${auth()!.token}"` : ''}`;

export function userId(): string {
    return auth()?.user_id ?? '';
}
