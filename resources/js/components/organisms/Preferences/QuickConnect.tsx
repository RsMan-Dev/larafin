import { createSignal, Show } from 'solid-js';
import { userId } from '../../../lib/api';
import { t } from '../../../lib/i18n';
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
            await QuickConnect_authorize({ query: { code: code(), userId: userId() } });
            setDone(true);
            setCode('');
        } catch (err) {
            setError(err instanceof Error ? err.message : String(err));
        }
    };
    return (
        <form class="flex flex-col space-y-6" onSubmit={submit}>
            <h2 class="form-section">{t('prefs.quickConnect.heading')}</h2>
            <p class="text-soft">{t('prefs.quickConnect.help')}</p>
            <label class="form-field">
                {t('prefs.quickConnect.code')}
                <input
                    data-nav
                    value={code()}
                    onInput={(e) => setCode(e.currentTarget.value)}
                    required
                />
            </label>
            <div class="form-actions">
                <button type="submit" class="primary" data-nav>
                    {t('prefs.quickConnect.authorize')}
                </button>
            </div>
            <Show when={error()}>
                <Alert text={error()} />
            </Show>
            {done() && <p role="status" class="text-soft">{t('prefs.quickConnect.authorized')}</p>}
        </form>
    );
}
