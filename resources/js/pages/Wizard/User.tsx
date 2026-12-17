import { createResource, createSignal } from 'solid-js';
import { Startup_storeUser, Startup_user } from '../../api/apis/Startup';
import { Users_authenticateByName } from '../../api/apis/Users';
import Step, { goNext, message, rememberApi } from '../../components/templates/WizardStep';
import { t } from '../../lib/i18n';

/** The first administrator; once created, the wizard signs in as it for the next steps. */
export default function User() {
    const [first] = createResource(() => Startup_user().catch(() => ({ Name: '' })));
    const [name, setName] = createSignal<string>();
    const [password, setPassword] = createSignal('');
    const [again, setAgain] = createSignal('');
    const [error, setError] = createSignal('');
    const shown = () => name() ?? first()?.Name ?? '';
    const next = async () => {
        if (password() !== again()) return setError(t('app.wizard.passwordMismatch'));
        try {
            await Startup_storeUser({ body: { Name: shown(), Password: password() } });
            const signed = await Users_authenticateByName({ body: { Username: shown(), Pw: password() } });
            rememberApi({ token: signed.AccessToken, user_id: signed.User.Id });
            goNext('user');
        } catch (e) {
            setError(message(e));
        }
    };
    return (
        <Step step="user" title={t('app.wizard.profile')} error={error()} next={next}>
            <label class="grid gap-1 text-sm text-muted">
                {t('app.wizard.username')}
                <input required autocomplete="username" value={shown()} onInput={(e) => setName(e.currentTarget.value)} />
            </label>
            <label class="grid gap-1 text-sm text-muted">
                {t('app.wizard.password')}
                <input type="password" autocomplete="new-password" value={password()} onInput={(e) => setPassword(e.currentTarget.value)} />
            </label>
            <label class="grid gap-1 text-sm text-muted">
                {t('app.wizard.passwordAgain')}
                <input type="password" autocomplete="new-password" value={again()} onInput={(e) => setAgain(e.currentTarget.value)} />
            </label>
        </Step>
    );
}
