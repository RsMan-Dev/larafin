import { Show, createSignal } from 'solid-js';
import { PasswordReset_redeem, PasswordReset_start } from '../../../api/apis/PasswordReset';
import type { ResetDone, ResetStart } from '../../../api/types.gen';
import Alert from '../../atoms/Alert';

const REFUSALS: Record<string, string> = {
    InNetworkRequired: "La réinitialisation n'est possible que depuis le réseau local.",
    ContactAdmin: "Compte introuvable : contactez l'administrateur du serveur.",
};

/** Forgotten password: ask for a PIN by user name, then redeem it (the PIN becomes the password). */
export default function ForgotPasswordPin() {
    const [name, setName] = createSignal('');
    const [pin, setPin] = createSignal('');
    const [started, setStarted] = createSignal<ResetStart>();
    const [done, setDone] = createSignal<ResetDone>();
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
    return (
        <main class="mx-auto flex min-h-screen max-w-sm flex-col justify-center space-y-4 p-6">
            <h1 class="text-xl font-semibold">Mot de passe oublié</h1>
            <Show when={error()}>
                <Alert text={error()} />
            </Show>
            {!done() ? (
                <Show
                    when={started()}
                    fallback={
                        <form
                            class="flex flex-col space-y-4"
                            onSubmit={run(async () => {
                                const result = await PasswordReset_start({ body: { EnteredUsername: name() } });
                                if (result.Action === 'PinCode') setStarted(result);
                                else setError(REFUSALS[result.Action] ?? result.Action);
                            })}
                        >
                            <input data-nav placeholder="Nom d'utilisateur" value={name()} onInput={(e) => setName(e.currentTarget.value)} required />
                            <button type="submit" class="primary" data-nav>Envoyer le code PIN</button>
                        </form>
                    }
                >
                    {(s) => (
                        <form
                            class="flex flex-col space-y-4"
                            onSubmit={run(async () => {
                                const result = await PasswordReset_redeem({ body: { Pin: pin() } });
                                if (result.Success) setDone(result);
                                else setError('Code PIN invalide ou expiré.');
                            })}
                        >
                            <p class="text-sm text-soft">
                                Un code PIN a été écrit dans le fichier {s().PinFile} sur le serveur (valable jusqu'au {s().PinExpirationDate}). Saisissez-le ici.
                            </p>
                            <input data-nav placeholder="Code PIN" value={pin()} onInput={(e) => setPin(e.currentTarget.value)} required />
                            <button type="submit" class="primary" data-nav>Valider</button>
                        </form>
                    )}
                </Show>
            ) : (
                <>
                    <p class="text-soft">Votre mot de passe est maintenant le code PIN saisi. Changez-le dans votre profil après connexion.</p>
                    <a href="/web/login" class="btn primary" data-nav>Retour à la connexion</a>
                </>
            )}
        </main>
    );
}
