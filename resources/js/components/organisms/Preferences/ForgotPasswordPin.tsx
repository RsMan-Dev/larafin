import { Show, createSignal } from 'solid-js';
import { PasswordReset_redeem, PasswordReset_start } from '../../../api/apis/PasswordReset';
import type { ResetDone, ResetStart } from '../../../api/types.gen';
import { t } from '../../../lib/i18n';
import Alert from '../../atoms/Alert';

const REFUSALS: Record<string, string> = {
    InNetworkRequired: 'prefs.forgot.refusals.inNetwork',
    ContactAdmin: 'prefs.forgot.refusals.contactAdmin',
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
            <h1 class="text-xl font-semibold">{t('prefs.forgot.title')}</h1>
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
                                else setError(REFUSALS[result.Action] ? t(REFUSALS[result.Action]) : result.Action);
                            })}
                        >
                            <input data-nav placeholder={t('prefs.forgot.username')} value={name()} onInput={(e) => setName(e.currentTarget.value)} required />
                            <div class="form-actions">
                                <button type="submit" class="primary" data-nav>{t('prefs.forgot.sendPin')}</button>
                            </div>
                        </form>
                    }
                >
                    {(s) => (
                        <form
                            class="flex flex-col space-y-4"
                            onSubmit={run(async () => {
                                const result = await PasswordReset_redeem({ body: { Pin: pin() } });
                                if (result.Success) setDone(result);
                                else setError(t('prefs.forgot.invalidPin'));
                            })}
                        >
                            <p class="text-sm text-soft">
                                {t('prefs.forgot.pinSent', { file: s().PinFile ?? '', date: s().PinExpirationDate ?? '' })}
                            </p>
                            <input data-nav placeholder={t('prefs.forgot.pin')} value={pin()} onInput={(e) => setPin(e.currentTarget.value)} required />
                            <div class="form-actions">
                                <button type="submit" class="primary" data-nav>{t('prefs.forgot.validate')}</button>
                            </div>
                        </form>
                    )}
                </Show>
            ) : (
                <>
                    <p class="text-soft">{t('prefs.forgot.done')}</p>
                    <a href="/web/login" class="btn primary" data-nav>{t('prefs.forgot.backToLogin')}</a>
                </>
            )}
        </main>
    );
}
