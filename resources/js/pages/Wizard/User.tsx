import { createResource, createSignal } from 'solid-js';
import { api } from '../../api';
import Step, { goNext, message, rememberApi } from '../../components/templates/WizardStep';

type Signed = { AccessToken: string; User: { Id: string } };

/** The first administrator; once created, the wizard signs in as it for the next steps. */
export default function User() {
    const [first] = createResource(() => api<{ Name?: string }>('/Startup/User').catch(() => ({ Name: '' })));
    const [name, setName] = createSignal<string>();
    const [password, setPassword] = createSignal('');
    const [again, setAgain] = createSignal('');
    const [error, setError] = createSignal('');
    const shown = () => name() ?? first()?.Name ?? '';
    const next = async () => {
        if (password() !== again()) return setError('Les mots de passe ne correspondent pas.');
        try {
            await api('/Startup/User', { method: 'POST', body: { Name: shown(), Password: password() } });
            const signed = await api<Signed>('/Users/AuthenticateByName', { method: 'POST', body: { Username: shown(), Pw: password() } });
            rememberApi({ token: signed.AccessToken, user_id: signed.User.Id });
            goNext('user');
        } catch (e) {
            setError(message(e));
        }
    };
    return (
        <Step step="user" title="Votre profil" error={error()} next={next}>
            <label class="grid gap-1 text-sm text-muted">
                Nom d'utilisateur
                <input class="field" required value={shown()} onInput={(e) => setName(e.currentTarget.value)} />
            </label>
            <label class="grid gap-1 text-sm text-muted">
                Mot de passe
                <input class="field" type="password" value={password()} onInput={(e) => setPassword(e.currentTarget.value)} />
            </label>
            <label class="grid gap-1 text-sm text-muted">
                Confirmation du mot de passe
                <input class="field" type="password" value={again()} onInput={(e) => setAgain(e.currentTarget.value)} />
            </label>
        </Step>
    );
}
