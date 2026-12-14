import * as core from 'solid-js';
import * as web from 'solid-js/web';
import * as store from 'solid-js/store';
import { authorization, authToken } from '../lib/api';
import { Link, router } from '../lib/inertia';
import Card from '../components/molecules/Card';
import Row from '../components/molecules/Row';
import Icon from '../components/atoms/Icon';
import Grid from '../components/atoms/Grid';
import { Shelf } from '../components/organisms/Home/Shelf';
import Dialog from '../components/molecules/Dialog';
import { date, extensionTexts, type Params } from '../lib/i18n';
import { addFilter, addSlot, removeAll, type Filter, type Render } from './slots';

export type Client = { id: string; module: string | null; style: string | null; texts: string[] };

/** A failing extension cleanup is logged: thrown, it would stop the page change that runs it. */
const onCleanup = (fn: () => void) =>
    core.onCleanup(() => {
        try {
            fn();
        } catch (error) {
            console.error('extension cleanup', error);
        }
    });
/** Solid as the app runs it: an extension built with `solid-js` external maps it here, sharing one runtime. */
const solid = { core: { ...core, onCleanup }, web, store };
/** The app's own components, so an extension's cards and rows look and behave as the native ones. */
const ui = { Card, Row, Grid, Icon, Link, Shelf, Dialog };
(globalThis as { larafin?: unknown }).larafin = { solid };

const loaded = new Map<string, Client>();

/** What an extension's `client.js` default export receives. */
function hostFor(id: string, texts: { t: (key: string, params?: Params) => string }) {
    const headers = (init?: RequestInit) => ({ Authorization: authorization(), ...(init?.headers as Record<string, string>) });
    return {
        id,
        solid,
        ui,
        slot: (name: string, render: Render, order?: number) => addSlot(id, name, render, order),
        /** Draws its page, `/web/extensions/<id>/<path>`; `render` gets the path as its context. */
        page: (render: Render) => addSlot(id, `page:${id}`, render),
        /** Renders `component` with `props` into `el`, in the app's runtime; returns the undo. */
        mount: <P extends Record<string, unknown>>(el: Element, component: core.Component<P>, props: P) => web.render(() => web.createComponent(component, props), el),
        filter: (name: string, filter: Filter, order?: number) => addFilter(id, name, filter, order),
        /** Its own server routes, `/extensions/<id>/api<path>`. */ // i18n-ignore
        fetch: (path: string, init?: RequestInit) => fetch(`/extensions/${id}/api${path}`, { ...init, headers: headers(init) }),
        /** Jellyfin's API as the signed-in user. */
        api: (path: string, init?: RequestInit) => fetch(path, { ...init, headers: headers(init) }),
        /** A URL the browser loads itself (video, image), with the signed-in user's token as `ApiKey`. */
        url: (path: string) => `${path}${path.includes('?') ? '&' : '?'}ApiKey=${encodeURIComponent(authToken())}`,
        /** Its settings, those of kind `secret` left out. */
        settings: () => fetch(`/extensions/${id}/settings`, { headers: headers() }).then((r) => (r.ok ? r.json() : {})),
        /** This screen's device profile, as the player sends it with `PlaybackInfo`: Jellyfin then answers how each item would play here. */
        deviceProfile: async () => {
            const [{ deviceProfile }, { playbackSettings }] = await Promise.all([import('../player/profile'), import('../player/prefs')]);
            return deviceProfile(await playbackSettings());
        },
        visit: (href: string, options?: { replace?: boolean }) => router.visit(href, options),
        /** Its own texts, from its `lang.<language>.yml`, in the user's language. */
        t: texts.t,
        /** A date in the user's language: `date(value, Intl options)`. */
        date,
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
        if (client.module) {
            const texts = extensionTexts(client.texts);
            Promise.all([import(/* @vite-ignore */ client.module), texts.ready]).then(
                ([m]: [{ default?: (host: Host) => void }, unknown]) => {
                    // One extension throwing at start must not stop the others.
                    try {
                        m.default?.(hostFor(client.id, texts));
                    } catch (error) {
                        console.error(`extension ${client.id}`, error);
                    }
                },
                (error) => console.error(`extension ${client.id}`, error),
            );
        }
    }
}
