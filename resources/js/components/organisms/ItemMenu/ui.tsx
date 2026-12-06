import type { JSX } from 'solid-js';
import BaseDialog from '../../molecules/Dialog';


/** A dialog with a message and a footer of buttons. */
export function Dialog(props: { title: string; onClose: () => void; footer?: JSX.Element; children: JSX.Element }) {
    return (
        <BaseDialog title={props.title} onClose={props.onClose} footer={props.footer}>
            {props.children}
        </BaseDialog>
    );
}
