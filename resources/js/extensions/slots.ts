import { createSignal } from 'solid-js';

/** Draws into `el`; may return what undoes it. Any framework, or none, may draw. */
export type Render = (el: HTMLElement, ctx: any) => void | (() => void);
export type Filter = (value: any, ctx: any) => any;
type Entry<T> = { id: string; use: T; order: number };

// A leaf module the pages import; the loader (host.ts) comes only once an extension exists.
const [version, bump] = createSignal(undefined, { equals: false });
const slots = new Map<string, Entry<Render>[]>();
const filters = new Map<string, Entry<Filter>[]>();

// Equal orders fall back to the extension id: the scripts load in any order, the page must not.
function add<T>(map: Map<string, Entry<T>[]>, name: string, entry: Entry<T>) {
    map.set(name, [...(map.get(name) ?? []), entry].sort((a, b) => a.order - b.order || a.id.localeCompare(b.id)));
    bump();
}

// The emplacements drawn so far: an extension declaring one loads when it is drawn, even before the loader came.
const wanted = new Map<string, Promise<unknown>>();
let onWanted: (name: string) => Promise<unknown> = () => Promise.resolve();
export const isWanted = (name: string) => wanted.has(name);
export const onWant = (fn: (name: string) => Promise<unknown>) => (onWanted = fn);
/** Asked by a slot's first mount: the loader starts the extensions that draw into it; resolves once they have run. */
export function want(name: string) {
    let started = wanted.get(name);
    if (!started) wanted.set(name, (started = onWanted(name)));
    return started;
}

export const addSlot = (id: string, name: string, use: Render, order = 0) => add(slots, name, { id, use, order });
export const addFilter = (id: string, name: string, use: Filter, order = 0) => add(filters, name, { id, use, order });

/** What fills an emplacement; tracked, so a reload redraws it. */
export const registered = (name: string) => (version(), slots.get(name) ?? []);

/** Passes `value` through every filter of `name`, in order; a failing filter is skipped. */
export function applyFilter<T>(name: string, value: T, ctx?: unknown): T {
    want(name);
    version();
    return (filters.get(name) ?? []).reduce((v, f) => {
        try {
            return f.use(v, ctx) ?? v;
        } catch (error) {
            console.error(`extension ${f.id}: filter ${name}`, error);
            return v;
        }
    }, value);
}

export function removeAll(id: string) {
    for (const map of [slots, filters] as Map<string, Entry<unknown>[]>[]) {
        for (const [name, list] of map) map.set(name, list.filter((e) => e.id !== id));
    }
    bump();
}
