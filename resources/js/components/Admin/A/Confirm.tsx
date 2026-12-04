import { onCleanup, onMount } from 'solid-js';

/** In-app confirmation dialog; Escape or a click outside cancels. */
export default function Confirm(props: { title: string; text: string; action: string; onConfirm: () => void; onClose: () => void }) {
    onMount(() => {
        const key = (e: KeyboardEvent) => {
            if (e.key === 'Escape') props.onClose();
        };
        window.addEventListener('keydown', key);
        onCleanup(() => window.removeEventListener('keydown', key));
    });

    return (
        <div class="fixed inset-0 z-[60] grid place-items-center bg-black/60 p-4" onClick={props.onClose}>
            <div
                role="dialog"
                aria-modal="true"
                aria-label={props.title}
                class="w-full max-w-md rounded-lg bg-panel p-6"
                onClick={(e) => e.stopPropagation()}
            >
                <h2 class="text-lg font-semibold">{props.title}</h2>
                <p class="mt-2 text-soft">{props.text}</p>
                <div class="mt-6 flex justify-end space-x-2">
                    <button type="button" class="focusable rounded-full bg-raised px-4 py-2 text-sm" data-nav onClick={props.onClose}>
                        Annuler
                    </button>
                    <button
                        type="button"
                        class="focusable rounded-full bg-red-600 px-4 py-2 text-sm font-medium text-white"
                        data-nav
                        onClick={props.onConfirm}
                    >
                        {props.action}
                    </button>
                </div>
            </div>
        </div>
    );
}
