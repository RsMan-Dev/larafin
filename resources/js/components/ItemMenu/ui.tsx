import type { JSX } from 'solid-js';
import BaseDialog from '../Dialog';

export const BTN = 'focusable rounded-full bg-raised px-4 py-2 text-sm';
export const PRIMARY = 'focusable rounded-full bg-accent px-4 py-2 text-sm font-medium text-accent-on';
export const FIELD = 'focusable w-full rounded bg-raised px-3 py-2 text-sm';

/** A dialog with a message and a footer of buttons. */
export function Dialog(props: { title: string; onClose: () => void; footer?: JSX.Element; children: JSX.Element }) {
    return (
        <BaseDialog title={props.title} onClose={props.onClose} footer={props.footer}>
            {props.children}
        </BaseDialog>
    );
}
