import { onMount, Show, type JSX } from 'solid-js';
import { makeEventListener } from '@solid-primitives/event-listener';

/** Native modal (showModal): focus stays inside, Escape fires `cancel`, a click on the backdrop closes it. No title: no heading (menus). */
export default function Dialog(props: {
    title?: string;
    label?: string;
    onClose: () => void;
    children: JSX.Element;
    footer?: JSX.Element;
    wide?: boolean;
    sheet?: boolean;
}) {
    let ref!: HTMLDialogElement;
    onMount(() => {
        ref.showModal();
        makeEventListener(ref, 'cancel', (e) => {
            e.preventDefault();
            props.onClose();
        });
    });
    return (
        <dialog
            ref={ref}
            aria-label={props.label ?? props.title}
            data-wide={props.wide || undefined}
            data-sheet={props.sheet || undefined}
            onClick={(e) => e.target === ref && props.onClose()}
        >
            <Show when={props.title}>
                <h2>{props.title}</h2>
            </Show>
            {props.children}
            <Show when={props.footer}>
                <footer>{props.footer}</footer>
            </Show>
        </dialog>
    );
}
