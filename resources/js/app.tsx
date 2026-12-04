import '../css/app.css';
import { createInertiaApp } from 'inertia-adapter-solid';
import type { Component } from 'solid-js';
import { render } from 'solid-js/web';
import { announce, installNavigation } from './native';

const pages = import.meta.glob<{ default: Component }>('./pages/**/*.tsx');

installNavigation();
void announce().catch(() => undefined);

void createInertiaApp({
    resolve: async (name) => (await pages[`./pages/${name}.tsx`]()).default,
    setup: ({ el, App, props }) => render(() => <App {...props} />, el),
    progress: false,
});
