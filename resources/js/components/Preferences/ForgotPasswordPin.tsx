import { Show, createSignal } from 'solid-js';
import { api } from '../../api';
import { Alert } from './common';

type Start = { Action: string; PinFile?: string; PinExpirationDate?: string };
type Done = { Success: boolean; UsersReset: string[] };

const input = 'focusable rounded-lg bg-raised px-3 py-2.5 text-base text-[#e6e9ef]';
const button = 'focusable rounded-lg bg-accent py-3 font-semibold text-accent-on';
const REFUSALS: Record<string, string> = {
    InNetworkRequired: "La réinitialisation n'est possible que depuis le réseau local.",
    ContactAdmin: "Compte introuvable : contactez l'administrateur du serveur.",
};

/** Forgotten password: ask for a PIN by user name, then redeem it (the PIN becomes the password). */
export default function ForgotPasswordPin() {
    const [name, setName] = createSignal('');
    const [pin, setPin] = createSignal('');
    const [started, setStarted] = createSignal<Start>();
    const [done, setDone] = createSignal<Done>();
    const [error, setError] = createSignal('');
    const run = (action: () => Promise<void>) => async (e: SubmitEvent) => {
        e.preventDefault();
        setError('');
        try {
            await action();
        } catch (err) {
            setError(err instanceof Error ? err.message : String(err));
        }
    };
    const start = run(async () => {
        const result = await api<Start>('/users/forgot_password', { method: 'POST', body: { EnteredUsername: name() } });
        if (result.Action === 'PinCode') setStarted(result);
        else setError(REFUSALS[result.Action] ?? result.Action);
    });
    const redeem = run(async () => {
        const result = await api<Done>('/users/forgot_password/pin', { method: 'POST', body: { Pin: pin() } });
        if (result.Success) setDone(result);
        else setError('Code PIN invalide ou expiré.');
    });
    return (
        <main class="mx-auto flex min-h-screen max-w-sm flex-col justify-center space-y-4 p-6">
            <h1 class="text-xl font-semibold">Mot de passe oublié</h1>
            <Show when={error()}>
                <Alert message={error()} />
            </Show>
            <Show
                when={!done()}
                fallback={
                    <>
                        <p class="text-soft">Votre mot de passe est maintenant le code PIN saisi. Changez-le dans votre profil après connexion.</p>
                        <a href="/web/login" class={`${button} text-center`} data-nav>Retour à la connexion</a>
                    </>
                }
            >
                <Show
                    when={started()}
                    fallback={
                        <form class="flex flex-col space-y-4" onSubmit={start}>
                            <input class={input} data-nav placeholder="Nom d'utilisateur" value={name()} onInput={(e) => setName(e.currentTarget.value)} required />
                            <button type="submit" class={button} data-nav>Envoyer le code PIN</button>
                        </form>
                    }
                >
                    {(s) => (
                        <form class="flex flex-col space-y-4" onSubmit={redeem}>
                            <p class="text-sm text-soft">
                                Un code PIN a été écrit dans le fichier {s().PinFile} sur le serveur (valable jusqu'au {s().PinExpirationDate}). Saisissez-le ici.
                            </p>
                            <input class={input} data-nav placeholder="Code PIN" value={pin()} onInput={(e) => setPin(e.currentTarget.value)} required />
                            <button type="submit" class={button} data-nav>Valider</button>
                        </form>
                    )}
                </Show>
            </Show>
        </main>
    );
}
