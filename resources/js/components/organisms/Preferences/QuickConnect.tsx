import { createSignal, Show } from 'solid-js';
import { userId } from '../../../lib/api';
import { QuickConnect_authorize } from '../../../api/apis/QuickConnect';
import Alert from '../../atoms/Alert';

/** Approves a quick-connect code shown on another device. */
export default function QuickConnect() {
    const [code, setCode] = createSignal('');
    const [done, setDone] = createSignal(false);
    const [error, setError] = createSignal('');
    const submit = async (e: SubmitEvent) => {
        e.preventDefault();
        setDone(false);
        setError('');
        try {
            await QuickConnect_authorize({ query: { code: code(), user_id: userId() } });
            setDone(true);
            setCode('');
        } catch (err) {
            setError(err instanceof Error ? err.message : String(err));
        }
    };
    return (
        <form class="flex flex-col space-y-6" onSubmit={submit}>
            <h2 class="text-xl font-semibold">Connexion rapide</h2>
            <p class="text-soft">
                Pour utiliser la connexion rapide, appuyez sur le bouton 'Connexion rapide' de l'appareil à connecter et entrez le
                code affiché ci-dessous.
            </p>
            <label class="stack text-sm text-soft">
                Code de connexion rapide
                <input
                    data-nav
                    value={code()}
                    onInput={(e) => setCode(e.currentTarget.value)}
                    required
                />
            </label>
            <button type="submit" class="primary" data-nav>
                Autoriser
            </button>
            <Show when={error()}>
                <Alert text={error()} />
            </Show>
            <Show when={done()}>
                <p role="status" class="text-soft">Appareil autorisé.</p>
            </Show>
        </form>
    );
}
