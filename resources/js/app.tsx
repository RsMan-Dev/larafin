import '../css/app.css';
import { createInertiaApp } from 'inertia-adapter-solid';
import { render } from 'solid-js/web';

const pages = import.meta.glob('./pages/**/*.tsx');

void createInertiaApp({
    resolve: (name) => pages[`./pages/${name}.tsx`](),
    setup: ({ el, App, props }) => render(() => <App {...props} />, el),
    progress: false,
});
