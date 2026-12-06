// reset, then the house components, then utilities: source order replaces @layer, unknown to old WebViews
import '../css/reset.css';
import 'uno:preflights.css';
import '../css/app.css';
import '../css/layout.css';
import '../css/themes.css';
import 'uno:shortcuts.css';
import 'uno:default.css';
import { createInertiaApp, usePage } from 'inertia-adapter-solid';
import type { Component } from 'solid-js';
import { render } from 'solid-js/web';
import { applyAppearance, watchMouseIdle } from './appearance';
import { setApi } from './api';
import { initNotifications } from './components/Notifications/notifications';
import { announce, installNavigation } from './native';
import type { SharedProps } from './types';

const pages = import.meta.glob<{ default: Component }>('./pages/**/*.tsx');
const wrapped: Record<string, Component> = {};

installNavigation();
watchMouseIdle();
initNotifications();
void announce().catch(() => undefined);

void createInertiaApp({
    resolve: async (name) => {
        const Page = (await pages[`./pages/${name}.tsx`]()).default;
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
