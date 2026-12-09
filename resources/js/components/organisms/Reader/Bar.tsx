import { createSignal, onMount } from 'solid-js';
import { debounce } from '@solid-primitives/scheduled';
import { makeEventListener } from '@solid-primitives/event-listener';
import type { JSX } from 'solid-js';
import Icon from '../../atoms/Icon';
import { t } from '../../../lib/i18n';

export default function Bar(props: { title: string; onClose: () => void; children?: JSX.Element }) {
    const [visible, setVisible] = createSignal(true);
    const hide = debounce(() => setVisible(false), 3000);

    // Any pointer movement, key or focus change shows the bar; it hides again after 3 s without one.
    const show = () => {
        setVisible(true);
        hide();
    };

    onMount(() => {
        show();
        makeEventListener(window, 'pointermove', show);
        makeEventListener(window, 'keydown', show);
        makeEventListener(window, 'focusin', show);
    });

    return (
        <header
            class={`fixed inset-x-0 top-0 z-10 flex items-center space-x-3 bg-gradient-to-b from-black/80 to-transparent px-3 pt-3 pb-10 transition-opacity ${visible() ? '' : 'invisible opacity-0'}`}
        >
            <button
                type="button"
                data-nav
                aria-label={t('common.close')}
                class="icon big"
                onClick={props.onClose}
            >
                <Icon name="close" />
            </button>
            <p class="min-w-0 flex-1 truncate text-lg font-medium">{props.title}</p>
            {props.children}
        </header>
    );
}
