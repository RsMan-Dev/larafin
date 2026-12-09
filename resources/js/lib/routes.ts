import type { Component } from 'solid-js';
import { isTv } from '../hooks/appearance';

/** A page may declare the GETs it starts first, from its URL's parameters, so a link can start them early. */
// Inertia passes each page its own props at runtime.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type Page = Component<any> & { preload?: (...params: string[]) => void };
type Module = { default: Page };

// The root view preloads the current page's chunk; the others load on link intent.
const lazy: Record<string, () => Promise<Module>> = {
    Home: () => import('../pages/Home'),
    Error: () => import('../pages/Error'),
    Item: () => import('../pages/Item'),
    Library: () => import('../pages/Library'),
    Login: () => import('../pages/Login'),
    Search: () => import('../pages/Search'),
    Extension: () => import('../pages/Extension'),
    ForgotPassword: () => import('../pages/ForgotPassword'),
    LiveTv: () => import('../pages/LiveTv'),
    Lyrics: () => import('../pages/Lyrics'),
    Player: () => import('../pages/Player'),
    Preferences: () => import('../pages/Preferences'),
    Queue: () => import('../pages/Queue'),
    Reader: () => import('../pages/Reader'),
    Slideshow: () => import('../pages/Slideshow'),
    'Admin/Activity': () => import('../pages/Admin/Activity'),
    'Admin/Backups': () => import('../pages/Admin/Backups'),
    'Admin/Dashboard': () => import('../pages/Admin/Dashboard'),
    'Admin/Devices': () => import('../pages/Admin/Devices'),
    'Admin/General': () => import('../pages/Admin/General'),
    'Admin/Keys': () => import('../pages/Admin/Keys'),
    'Admin/Libraries': () => import('../pages/Admin/Libraries'),
    'Admin/LiveTv': () => import('../pages/Admin/LiveTv'),
    'Admin/LiveTvRecordings': () => import('../pages/Admin/LiveTvRecordings'),
    'Admin/Logs': () => import('../pages/Admin/Logs'),
    'Admin/MetadataManager': () => import('../pages/Admin/MetadataManager'),
    'Admin/Networking': () => import('../pages/Admin/Networking'),
    'Admin/Playback': () => import('../pages/Admin/Playback'),
    'Admin/Tasks': () => import('../pages/Admin/Tasks'),
    'Admin/Extensions': () => import('../pages/Admin/Extensions'),
    'Admin/User': () => import('../pages/Admin/User'),
    'Admin/Extension': () => import('../pages/Admin/Extension'),
    'Admin/Users': () => import('../pages/Admin/Users'),
    'Wizard/Finish': () => import('../pages/Wizard/Finish'),
    'Wizard/Library': () => import('../pages/Wizard/Library'),
    'Wizard/RemoteAccess': () => import('../pages/Wizard/RemoteAccess'),
    'Wizard/Settings': () => import('../pages/Wizard/Settings'),
    'Wizard/Start': () => import('../pages/Wizard/Start'),
    'Wizard/User': () => import('../pages/Wizard/User'),
};

export async function loadPage(name: string): Promise<Page> {
    return (await lazy[name]()).default;
}

// The links worth warming, as the server routes them; captures are the page's preload parameters.
// shortcut: admin sections other than users load on click, add them here if they feel slow.
const links: [RegExp, string][] = [
    [/^\/web$/, 'Home'],
    [/^\/web\/items\/([0-9a-f-]+)$/, 'Item'],
    [/^\/web\/items\/[0-9a-f-]+\/play$/, 'Player'],
    [/^\/web\/items\/[0-9a-f-]+\/slideshow$/, 'Slideshow'],
    [/^\/web\/items\/[0-9a-f-]+\/read$/, 'Reader'],
    [/^\/web\/libraries\/[0-9a-f-]+$/, 'Library'],
    [/^\/web\/search$/, 'Search'],
    [/^\/web\/extensions\//, 'Extension'],
    [/^\/web\/queue$/, 'Queue'],
    [/^\/web\/lyrics$/, 'Lyrics'],
    [/^\/web\/livetv/, 'LiveTv'],
    [/^\/web\/preferences/, 'Preferences'],
    [/^\/web\/admin$/, 'Admin/Dashboard'],
    [/^\/web\/admin\/users$/, 'Admin/Users'],
    [/^\/web\/admin\/users\/[^/]+$/, 'Admin/User'],
    [/^\/web\/admin\/extensions\/[^/]+$/, 'Admin/Extension'],
];

const warmed = new Map<string, number>();

function warm(href: string): void {
    const path = href.split('?')[0];
    const now = Date.now();
    if (now - (warmed.get(path) ?? 0) < 5000) return;
    warmed.set(path, now);
    const hit = links.find(([re]) => re.test(path));
    if (!hit) return;
    const params = hit[0].exec(path)!.slice(1);
    void loadPage(hit[1]).then((page) => page.preload?.(...params), () => undefined);
}

// Hover (mouse), focus (TV remote) or press (touch) on a link loads its page and starts its GETs
// while the visit still fetches the page; the short delay skips links merely crossed on the way.
let timer = 0;
const intent = (delay: () => number) => (e: Event) => {
    clearTimeout(timer);
    const href = (e.target as Element).closest?.('a[href]')?.getAttribute('href');
    if (href) timer = window.setTimeout(() => warm(href), delay());
};
addEventListener('pointerover', intent(() => 75), true);
// A held arrow rests on each card for a repeat (150 ms): on TV only a focus that stays warms its page, not every card crossed.
addEventListener('focusin', intent(() => (isTv() ? 400 : 75)), true);
addEventListener('pointerdown', intent(() => 0), true);
