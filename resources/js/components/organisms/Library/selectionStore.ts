import { createSignal } from 'solid-js';
import { router } from '../../../lib/inertia';
import { isTv } from '../../../hooks/appearance';
import type { UserDataResource } from '../../../api/types.gen';
import type { Entry } from '../../../lib/items';

// Module-level store: any page or card reads the same selection without a provider in AppShell.
const [picked, setPicked] = createSignal<Entry[]>([]);
const [removed, setRemoved] = createSignal<string[]>([]);
const [patches, setPatches] = createSignal<Record<string, Partial<UserDataResource>>>({});
const cards = new Map<HTMLElement, Entry>();
const refreshers = new Set<() => void>();

export const selected = (): Entry[] => picked();
export const active = (): boolean => picked().length > 0;
export const has = (id: string): boolean => picked().some((i) => i.Id === id);

export function toggle(item: Entry) {
    if (has(item.Id)) setPicked(picked().filter((i) => i.Id !== item.Id));
    else setPicked([...picked(), item]);
}

/** Long press starts the mode on the card; TV has no multi-select. */
export function start(item: Entry) {
    if (!isTv() && !has(item.Id)) setPicked([...picked(), item]);
}

export const clear = () => setPicked([]);

export function register(el: HTMLElement, item: Entry) {
    cards.set(el, item);
    return () => {
        cards.delete(el);
    };
}

export function selectAll() {
    const next = new Map(picked().map((i) => [i.Id, i]));
    for (const [el, item] of cards) if (el.offsetWidth > 0) next.set(item.Id, item);
    setPicked([...next.values()]);
}

export const gone = (id: string): boolean => removed().includes(id);

export function markGone(ids: string[]) {
    setRemoved([...removed(), ...ids]);
    setPicked(picked().filter((i) => !ids.includes(i.Id)));
}

export const patched = (id: string): Partial<UserDataResource> | undefined => patches()[id];

export function patch(ids: string[], data: Partial<UserDataResource>) {
    const next = { ...patches() };
    for (const id of ids) next[id] = { ...next[id], ...data };
    setPatches(next);
}

export function onRefresh(fn: () => void) {
    refreshers.add(fn);
    return () => {
        refreshers.delete(fn);
    };
}

export function refresh() {
    if (refreshers.size) refreshers.forEach((fn) => fn());
    else router.visit(location.href, { preserveState: true, preserveScroll: true });
}

// Every Inertia visit (links, back button, go() for sort and page) ends the selection: its cards change.
router.on('start', () => clear());

/** The selection bar is a chunk of its own, loaded on the first selection. */
export const mountSelectionBar = () => void import('./Selection').then((m) => m.mountSelectionBar());
