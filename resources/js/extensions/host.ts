import * as core from 'solid-js';
import * as web from 'solid-js/web';
import * as store from 'solid-js/store';
import { authorization } from '../lib/api';
import { router } from '../lib/inertia';
import { addFilter, addSlot, removeAll, type Filter, type Render } from './slots';

export type Client = { id: string; module: string | null; style: string | null };

/** Solid as the app runs it: an extension built with `solid-js` external maps it here, sharing one runtime. */
const solid = { core, web, store };
(globalThis as { larafin?: unknown }).larafin = { solid };

const loaded = new Map<string, Client>();

/** What an extension's `client.js` default export receives. */
function hostFor(id: string) {
    const headers = (init?: RequestInit) => ({ Authorization: authorization(), ...(init?.headers as Record<string, string>) });
    return {
        id,
        solid,
        slot: (name: string, render: Render, order?: number) => addSlot(id, name, render, order),
        filter: (name: string, filter: Filter, order?: number) => addFilter(id, name, filter, order),
        /** Its own server routes, `/extensions/<id>/api<path>`. */
        fetch: (path: string, init?: RequestInit) => fetch(`/extensions/${id}/api${path}`, { ...init, headers: headers(init) }),
        /** Jellyfin's API as the signed-in user. */
        api: (path: string, init?: RequestInit) => fetch(path, { ...init, headers: headers(init) }),
        /** Its settings, those of kind `secret` left out. */
        settings: () => fetch(`/extensions/${id}/settings`, { headers: headers() }).then((r) => (r.ok ? r.json() : {})),
        visit: (href: string) => router.visit(href),
    };
}

export type Host = ReturnType<typeof hostFor>;

function unload(id: string) {
    removeAll(id);
    document.querySelector(`link[data-extension="${CSS.escape(id)}"]`)?.remove();
    loaded.delete(id);
}

/** Brings the page to `clients`: drops what left or changed, then loads what is new; one failing does not stop the others. */
export function load(clients: Client[]) {
    const next = new Map(clients.map((c) => [c.id, c]));
    for (const [id, was] of loaded) {
        const now = next.get(id);
        if (!now || now.module !== was.module || now.style !== was.style) unload(id);
    }
    for (const client of clients) {
        if (loaded.has(client.id)) continue;
        loaded.set(client.id, client);
        if (client.style) {
            const link = Object.assign(document.createElement('link'), { rel: 'stylesheet', href: client.style });
            link.dataset.extension = client.id;
            document.head.append(link);
        }
        if (client.module)
            import(/* @vite-ignore */ client.module).then(
                (m: { default?: (host: Host) => void }) => m.default?.(hostFor(client.id)),
                (error) => console.error(`extension ${client.id}`, error),
            );
    }
}
