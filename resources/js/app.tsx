// reset, then app.css (tokens, base, atoms, molecules), then utilities: source order replaces @layer, unknown to old WebViews
import '../css/base/reset.css';
import 'uno:preflights.css';
import '../css/app.css';
import 'uno:shortcuts.css';
import 'uno:default.css';
import { createInertiaApp, usePage } from 'inertia-adapter-solid';
import type { Component } from 'solid-js';
import { render } from 'solid-js/web';
import { applyAppearance, watchMouseIdle } from './appearance';
import { setApi } from './api';
import { initNotifications } from './components/organisms/Notifications/notifications';
import { announce, installNavigation } from './native';
import type { SharedProps } from './types';
import ErrorPage from './pages/Error';
import Home from './pages/Home';
import Item from './pages/Item';
import Library from './pages/Library';
import Login from './pages/Login';
import Search from './pages/Search';

// Browsing pages ship in the entry; the rest load on first visit.
// Inertia passes each page its own props at runtime.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Page = Component<any>;
const eager: Record<string, Page> = { Error: ErrorPage, Home, Item, Library, Login, Search };
const lazy: Record<string, () => Promise<{ default: Page }>> = {
    ForgotPassword: () => import('./pages/ForgotPassword'),
    LiveTv: () => import('./pages/LiveTv'),
    Lyrics: () => import('./pages/Lyrics'),
    Player: () => import('./pages/Player'),
    Preferences: () => import('./pages/Preferences'),
    Queue: () => import('./pages/Queue'),
    Reader: () => import('./pages/Reader'),
    Slideshow: () => import('./pages/Slideshow'),
    'Admin/Activity': () => import('./pages/Admin/Activity'),
    'Admin/Backups': () => import('./pages/Admin/Backups'),
    'Admin/Dashboard': () => import('./pages/Admin/Dashboard'),
    'Admin/Devices': () => import('./pages/Admin/Devices'),
    'Admin/General': () => import('./pages/Admin/General'),
    'Admin/Keys': () => import('./pages/Admin/Keys'),
    'Admin/Libraries': () => import('./pages/Admin/Libraries'),
    'Admin/LiveTv': () => import('./pages/Admin/LiveTv'),
    'Admin/LiveTvRecordings': () => import('./pages/Admin/LiveTvRecordings'),
    'Admin/Logs': () => import('./pages/Admin/Logs'),
    'Admin/MetadataManager': () => import('./pages/Admin/MetadataManager'),
    'Admin/Networking': () => import('./pages/Admin/Networking'),
    'Admin/Playback': () => import('./pages/Admin/Playback'),
    'Admin/Tasks': () => import('./pages/Admin/Tasks'),
    'Admin/User': () => import('./pages/Admin/User'),
    'Admin/Users': () => import('./pages/Admin/Users'),
    'Wizard/Finish': () => import('./pages/Wizard/Finish'),
    'Wizard/Library': () => import('./pages/Wizard/Library'),
    'Wizard/RemoteAccess': () => import('./pages/Wizard/RemoteAccess'),
    'Wizard/Settings': () => import('./pages/Wizard/Settings'),
    'Wizard/Start': () => import('./pages/Wizard/Start'),
    'Wizard/User': () => import('./pages/Wizard/User'),
};
const wrapped: Record<string, Component> = {};

installNavigation();
watchMouseIdle();
initNotifications();
void announce().catch(() => undefined);

void createInertiaApp({
    resolve: async (name) => {
        const Page = eager[name] ?? (await lazy[name]()).default;
        // The router resolves the first page again on init: a new wrapper would remount it and fetch everything twice.
        // Pages fetch while their body runs, before any layout: hand them the token first.
        return (wrapped[name] ??= (props: object) => {
            const shared = usePage<SharedProps>().props;
            setApi(shared.api);
            document.documentElement.dataset.theme = shared.theme;
            applyAppearance(name);
            return <Page {...props} />;
        });
    },
    setup: ({ el, App, props }) => render(() => <App {...props} />, el),
    progress: false,
});
