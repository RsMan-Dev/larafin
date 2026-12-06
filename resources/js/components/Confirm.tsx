import Dialog from './Dialog';

/** Confirmation on Dialog: Annuler or Escape cancels, the action button confirms. */
export default function Confirm(props: { title: string; text: string; action: string; onConfirm: () => void; onClose: () => void }) {
    return (
        <Dialog
            title={props.title}
            onClose={props.onClose}
            footer={
                <>
                    <button type="button" class="btn" data-nav onClick={props.onClose}>
                        Annuler
                    </button>
                    <button type="button" class="btn danger" data-nav onClick={props.onConfirm}>
                        {props.action}
                    </button>
                </>
            }
        >
            <p>{props.text}</p>
        </Dialog>
    );
}
