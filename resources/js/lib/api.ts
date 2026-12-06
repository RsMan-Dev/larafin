import type { BaseItem, ItemsResult, SharedProps } from '../types';

type Query = Record<string, string | number | boolean | undefined | null>;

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
    options: { method?: string; query?: Query; body?: unknown; raw?: { data: BodyInit; type: string } } = {},
): Promise<T> {
    const params = Object.entries(options.query ?? {}).filter(([, v]) => v != null);
    const qs = new URLSearchParams(params.map(([k, v]) => [k, String(v)])).toString();
    const url = qs ? `${path}?${qs}` : path;
    const get = !options.method && options.body === undefined && !options.raw;
    const hit = get && !stash ? early.get(url) : undefined;
    if (hit) {
        early.delete(url);
        return hit as Promise<T>;
    }
    const sent = send<T>(url, options);
    if (get && stash) {
        sent.catch(() => undefined);
        stash.set(url, sent);
    }
    return sent;
}

async function send<T>(url: string, options: { method?: string; body?: unknown; raw?: { data: BodyInit; type: string } }): Promise<T> {
    const headers: Record<string, string> = {
        Authorization: `MediaBrowser Client="larafin web", Device="Navigateur", DeviceId="larafin-web", Version="1"${auth ? `, Token="${auth.token}"` : ''}`,
    };
    if (options.body !== undefined) headers['Content-Type'] = 'application/json';
    if (options.raw) headers['Content-Type'] = options.raw.type;
    const res = await fetch(url, {
        method: options.method ?? 'GET',
        headers,
        body: options.raw ? options.raw.data : options.body === undefined ? undefined : JSON.stringify(options.body),
    });
    if (!res.ok) throw new Error(`${res.status} ${url.split('?')[0]}`);
    if (res.status === 204) return undefined as T;
    const text = await res.text();
    return (text ? JSON.parse(text) : undefined) as T;
}

// GETs started before their page asks for them, taken once by the first identical call.
const early = new Map<string, Promise<unknown>>();
let stash: Map<string, Promise<unknown>> | null = null;

/** The calls an item's page starts first, shared with the prefetch so both build the same URLs. */
export const itemCalls = (id: string) => ({
    item: api<BaseItem>(`/Users/${userId()}/Items/${id}`),
    similar: api<ItemsResult>(`/Items/${id}/Similar`, { query: { userId: userId(), Limit: 12 } }),
});

/** Runs `start` with its GETs kept for the first identical call within 5 s: a page's preload. */
export function prefetching(start: () => void): void {
    if (!auth) return;
    stash = early;
    try {
        start();
    } finally {
        stash = null;
    }
    setTimeout(() => early.clear(), 5000);
}

export const localKey = (key: string) => `larafin-${userId()}-${key}`;

/** A browser-local setting (the part of the reference that never leaves the device), as a string. */
export const localPref = (key: string, def = ''): string => localStorage.getItem(localKey(key)) ?? def;
