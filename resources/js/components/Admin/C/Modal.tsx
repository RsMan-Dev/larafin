import type { JSX } from 'solid-js';
import Icon from '../../Icon';

/** A dialog over the page: closes on the close button, a click outside or Escape. */
export default function Modal(props: { title: string; onClose: () => void; children: JSX.Element }) {
    return (
        <div class="fixed inset-0 z-50 grid place-items-center bg-black/60 p-4" onClick={props.onClose} onKeyDown={(e) => e.key === 'Escape' && props.onClose()}>
            <div role="dialog" aria-modal="true" aria-label={props.title} class="grid w-full max-w-md gap-4 rounded-lg bg-panel p-5" onClick={(e) => e.stopPropagation()}>
                <div class="flex items-center justify-between space-x-2">
                    <h2 class="text-lg font-semibold">{props.title}</h2>
                    <button type="button" class="focusable grid h-9 w-9 place-items-center rounded-full text-soft hover:bg-white/10" data-nav aria-label="Fermer" onClick={props.onClose}>
                        <Icon name="close" />
                    </button>
                </div>
                {props.children}
            </div>
        </div>
    );
}
