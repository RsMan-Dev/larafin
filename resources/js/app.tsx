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
import { announce, installNavigation } from './native';
import type { SharedProps } from './types';
import { loadPage } from './routes';

const wrapped: Record<string, Component> = {};

installNavigation();
watchMouseIdle();
// The socket (notifications, remote control) starts beside the first page, not before it.
void import('./components/organisms/Notifications/notifications').then((m) => m.initNotifications());
void announce().catch(() => undefined);

void createInertiaApp({
    resolve: async (name) => {
        const Page = await loadPage(name);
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
