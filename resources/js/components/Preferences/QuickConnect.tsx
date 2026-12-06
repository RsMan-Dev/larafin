import { createSignal, Show } from 'solid-js';
import { api, userId } from '../../api';
import { Alert, Heading } from './common';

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
            await api('/QuickConnect/Authorize', { method: 'POST', query: { code: code(), userId: userId() } });
            setDone(true);
            setCode('');
        } catch (err) {
            setError(err instanceof Error ? err.message : String(err));
        }
    };
    return (
        <form class="flex flex-col space-y-6" onSubmit={submit}>
            <Heading>Connexion rapide</Heading>
            <p class="text-soft">
                Pour utiliser la connexion rapide, appuyez sur le bouton 'Connexion rapide' de l'appareil à connecter et entrez le
                code affiché ci-dessous.
            </p>
            <label class="flex flex-col space-y-2 text-sm text-soft">
                Code de connexion rapide
                <input
                    class="focusable rounded-lg bg-raised px-3 py-2.5 text-base text-[#e6e9ef]"
                    data-nav
                    value={code()}
                    onInput={(e) => setCode(e.currentTarget.value)}
                    required
                />
            </label>
            <button type="submit" class="focusable rounded-lg bg-accent py-3 font-semibold text-accent-on" data-nav>
                Autoriser
            </button>
            <Show when={error()}>
                <Alert message={error()} />
            </Show>
            <Show when={done()}>
                <p role="status" class="text-soft">Appareil autorisé.</p>
            </Show>
        </form>
    );
}
