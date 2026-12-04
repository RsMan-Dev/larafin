export default function Confirm(props: { text: string; yes: string; onYes: () => void; onNo: () => void }) {
    return (
        <div class="fixed inset-0 z-50 grid place-items-center bg-black/60 p-4" role="dialog" aria-modal="true">
            <div class="flex w-full max-w-sm flex-col space-y-6 rounded-lg bg-panel p-6">
                <p>{props.text}</p>
                <div class="flex justify-end space-x-2">
                    <button type="button" data-nav class="focusable rounded-full bg-white/5 px-4 py-2" onClick={props.onNo}>
                        Annuler
                    </button>
                    <button type="button" data-nav class="focusable rounded-full bg-red-600 px-4 py-2 text-white" onClick={props.onYes}>
                        {props.yes}
                    </button>
                </div>
            </div>
        </div>
    );
}
