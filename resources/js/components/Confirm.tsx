import Dialog from './Dialog';

/** Confirmation on Dialog: Annuler or Escape cancels, the action button confirms. */
export default function Confirm(props: { title: string; text: string; action: string; onConfirm: () => void; onClose: () => void }) {
    return (
        <Dialog
            title={props.title}
            onClose={props.onClose}
            footer={
                <>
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
                </>
            }
        >
            <p>{props.text}</p>
        </Dialog>
    );
}
