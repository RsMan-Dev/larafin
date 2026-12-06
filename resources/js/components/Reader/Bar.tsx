import { createSignal, onCleanup, onMount } from 'solid-js';
import { makeEventListener } from '@solid-primitives/event-listener';
import type { JSX } from 'solid-js';
import Icon from '../Icon';

export default function Bar(props: { title: string; onClose: () => void; children?: JSX.Element }) {
    const [visible, setVisible] = createSignal(true);
    let timer: number | undefined;

    // Any pointer movement shows the bar; it hides again after 3 s without movement.
    const show = () => {
        setVisible(true);
        window.clearTimeout(timer);
        timer = window.setTimeout(() => setVisible(false), 3000);
    };

    onMount(() => {
        show();
        makeEventListener(window, 'pointermove', show);
    });
    onCleanup(() => {
        window.clearTimeout(timer);
    });

    return (
        <div
            class={`fixed inset-x-0 top-0 z-10 flex items-center space-x-3 bg-gradient-to-b from-black/80 to-transparent px-3 pt-3 pb-10 transition-opacity ${visible() ? '' : 'invisible opacity-0'}`}
        >
            <button
                type="button"
                data-nav
                aria-label="Fermer"
                class="focusable flex h-12 w-12 max-sm:h-10 max-sm:w-10 shrink-0 items-center justify-center rounded-full hover:bg-white/10"
                onClick={props.onClose}
            >
                <Icon name="close" />
            </button>
            <p class="min-w-0 flex-1 truncate text-lg font-medium">{props.title}</p>
            {props.children}
        </div>
    );
}
