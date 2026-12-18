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
import Slot from './Slot';
import { date, extensionTexts, type Params } from '../lib/i18n';
import { addFilter, addSlot, isWanted, onWant, removeAll, want, type Filter, type Render } from './slots';
import { onSocket } from '../player/bus';

export type Client = { id: string; module: string | null; style: string | null; texts: string[]; strings: Record<string, unknown>; slots: string[]; settings: Record<string, unknown> };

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
// Slot: an extension opens an emplacement of its own that others draw into (the spotlight's media for the trailers).
const ui = { Card, Row, Grid, Icon, Link, Shelf, Dialog, Slot };
(globalThis as { larafin?: unknown }).larafin = { solid };

const loaded = new Map<string, Client>(); // the page's clients, as last given
const started = new Set<string>();

const toastBox = Object.assign(document.createElement('p'), { className: 'toast', hidden: true });
toastBox.setAttribute('role', 'status');
toastBox.setAttribute('aria-live', 'polite');
let toastTimer = 0;
/** A short message over the page, one at a time: a newer one replaces it and restarts the 4 s. */
export function toast(text: string, kind: 'info' | 'error' = 'info') {
    if (!toastBox.isConnected) document.body.append(toastBox);
    clearTimeout(toastTimer);
    Object.assign(toastBox, { textContent: text, hidden: false });
    toastBox.dataset.kind = kind;
    toastTimer = window.setTimeout(() => Object.assign(toastBox, { textContent: '', hidden: true }), 4000);
}

/** What an extension's `client.js` default export receives. */
function hostFor(id: string, settings: Record<string, unknown>, texts: { t: (key: string, params?: Params) => string }) {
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
        /** A short message over the page, gone after 4 s: `kind` `error` for a failure. */
        toast,
        /** Its own server routes, `/extensions/<id>/api<path>`. */ // i18n-ignore
        fetch: (path: string, init?: RequestInit) => fetch(`/extensions/${id}/api${path}`, { ...init, headers: headers(init) }),
        /** Jellyfin's API as the signed-in user. */
        api: (path: string, init?: RequestInit) => fetch(path, { ...init, headers: headers(init) }),
        /** A URL the browser loads itself (video, image), with the signed-in user's token as `ApiKey`. */
        url: (path: string) => `${path}${path.includes('?') ? '&' : '?'}ApiKey=${encodeURIComponent(authToken())}`,
        /** Its settings, those of kind `secret` left out: they come with the extension's list, no request. */
        settings: () => Promise.resolve({ ...settings }),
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
        /** Receives what its server sends with `host::notify`, while the extension runs; returns the unsubscribe. */
        onMessage: (fn: (data: string) => void) => {
            const off = onSocket('ExtensionMessage', (m: { Extension: string; Data: string }) => m.Extension === id && fn(m.Data));
            listeners.set(id, [...(listeners.get(id) ?? []), off]);
            return off;
        },
    };
}

const listeners = new Map<string, (() => void)[]>();

export type Host = ReturnType<typeof hostFor>;

function unload(id: string) {
    removeAll(id);
    listeners.get(id)?.forEach((off) => off());
    listeners.delete(id);
    document.querySelector(`link[data-extension="${CSS.escape(id)}"]`)?.remove();
    loaded.delete(id);
    started.delete(id);
}

/** Starts an extension once: its css, then its module with its texts. */
function start(client: Client): Promise<unknown> {
    if (started.has(client.id) || loaded.get(client.id) !== client) return Promise.resolve();
    started.add(client.id);
    if (client.style) {
        const link = Object.assign(document.createElement('link'), { rel: 'stylesheet', href: client.style });
        link.dataset.extension = client.id;
        document.head.append(link);
    }
    if (!client.module) return Promise.resolve();
    const texts = extensionTexts(client.texts, client.strings);
    return Promise.all([import(/* @vite-ignore */ client.module), texts.ready]).then(
        ([m]: [{ default?: (host: Host) => void }, unknown]) => {
            // One extension throwing at start must not stop the others.
            try {
                m.default?.(hostFor(client.id, client.settings, texts));
            } catch (error) {
                console.error(`extension ${client.id}`, error);
            }
        },
        (error) => console.error(`extension ${client.id}`, error),
    );
}

onWant((name) => Promise.all([...loaded.values()].filter((client) => client.slots.includes(name)).map(start)));

/** Once the page has drawn: `requestIdleCallback` where it exists, a timer in Chrome 61's WebView. */
const later = (fn: () => void) => ('requestIdleCallback' in window ? requestIdleCallback(fn) : setTimeout(fn, 1));

/** Brings the page to `clients`: drops what left or changed, starts those whose emplacement is drawn; the others start after the first render. */
export function load(clients: Client[]) {
    const next = new Map(clients.map((c) => [c.id, c]));
    for (const [id, was] of loaded) {
        const now = next.get(id);
        if (!now || now.module !== was.module || now.style !== was.style || now.slots.join() !== was.slots.join()) unload(id);
    }
    const bare: Client[] = [];
    for (const client of clients) {
        if (loaded.has(client.id)) continue;
        loaded.set(client.id, client);
        if (!client.slots.length) bare.push(client);
        else if (client.slots.some(isWanted)) start(client);
    }
    later(() => {
        want('app'); // extensions declaring `app` start with the page, not with an emplacement
        bare.forEach(start);
    });
}
