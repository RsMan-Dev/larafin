import type { JSX } from 'solid-js';
import { render } from 'solid-js/web';

/** Mounts a view outside the Inertia tree (menus and dialogs); resolves with what `done` receives. */
export function openLayer<T = void>(view: (done: (value: T) => void) => JSX.Element): Promise<T> {
    return new Promise((resolve) => {
        const el = document.createElement('div');
        document.body.append(el);
        const dispose = render(
            () =>
                view((value) => {
                    dispose();
                    el.remove();
                    resolve(value);
                }),
            el,
        );
    });
}
