import { Show } from 'solid-js';

export const message = (e: unknown) =>
    e instanceof Error && e.message.startsWith('403')
        ? 'Action refusée (403) : dernier administrateur ou droits insuffisants.'
        : e instanceof Error
          ? e.message
          : String(e);

export function flash(set: (text: string | null) => void, text: string) {
    set(text);
    setTimeout(() => set(null), 2500);
}

export function Banner(props: { error: string | null }) {
    return (
        <Show when={props.error}>
            <p role="alert" class="rounded-md bg-red-500/15 px-4 py-2 text-sm text-red-300">
                {props.error}
            </p>
        </Show>
    );
}

export function Toast(props: { text: string | null }) {
    return (
        <Show when={props.text}>
            <p role="status" class="fixed bottom-6 left-1/2 z-50 -translate-x-1/2 rounded-full bg-accent px-5 py-2 font-medium text-accent-on">
                {props.text}
            </p>
        </Show>
    );
}
