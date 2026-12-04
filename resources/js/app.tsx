import 'virtual:uno.css';
import '../css/app.css';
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
            setApi(usePage<SharedProps>().props.api);
            return <Page {...props} />;
        };
    },
    setup: ({ el, App, props }) => render(() => <App {...props} />, el),
    progress: false,
});
