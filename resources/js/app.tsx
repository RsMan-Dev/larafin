// reset, then the house components, then utilities: source order replaces @layer, unknown to old WebViews
import '../css/reset.css';
import 'uno:preflights.css';
import '../css/app.css';
import 'uno:shortcuts.css';
import 'uno:default.css';
import { createInertiaApp, usePage } from 'inertia-adapter-solid';
import type { Component } from 'solid-js';
import { render } from 'solid-js/web';
import { setApi } from './api';
import { announce, installNavigation } from './native';
import type { SharedProps } from './types';

const pages = import.meta.glob<{ default: Component }>('./pages/**/*.tsx');

installNavigation();
void announce().catch(() => undefined);

void createInertiaApp({
    resolve: async (name) => {
        const Page = (await pages[`./pages/${name}.tsx`]()).default;
        // Pages fetch while their body runs, before any layout: hand them the token first.
        return (props: object) => {
            const shared = usePage<SharedProps>().props;
            setApi(shared.api);
            document.documentElement.dataset.theme = shared.theme;
            return <Page {...props} />;
        };
    },
    setup: ({ el, App, props }) => render(() => <App {...props} />, el),
    progress: false,
});
