import { router } from '../lib/inertia';
import { useForm } from '../hooks/useForm';
import { createResource, createSignal, For, onCleanup, Show } from 'solid-js';
import Alert from '../components/atoms/Alert';
import Logo from '../components/atoms/Logo';
import CheckField from '../components/molecules/CheckField';
import { Users_public } from '../api/apis/Users';
import { QuickConnect_authenticate, QuickConnect_connect, QuickConnect_enabled, QuickConnect_initiate } from '../api/apis/QuickConnect';
import { Users_authenticateByName } from '../api/apis/Users';
import { keepToken, lastPage, tokenMode } from '../lib/framed';
import type { Status } from '../api/types.gen';
import { t } from '../lib/i18n';


const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

export default function Login(props: { providers?: { id: string; name: string }[] }) {
    const form = useForm({ name: '', password: '', remember: false });
    const [error, setError] = createSignal('');
    const [quick, setQuick] = createSignal<Status | null>(null);
    const [approved, setApproved] = createSignal(false);
    let password!: HTMLInputElement;
    let timer: number | undefined;

    const [users] = createResource(() =>
        Users_public()
            .catch((e) => {
                setError(message(e));
                return [];
            }),
    );
    const [enabled] = createResource(() =>
        QuickConnect_enabled().catch((e) => {
            setError(message(e));
            return false;
        }),
    );

    // A cross-site HTTP frame keeps no session cookie: it signs in through the API and keeps the token.
    const signedIn = (r: { AccessToken?: string | null }) => (keepToken(r.AccessToken ?? null), router.visit(lastPage(), { replace: true }));
    let socket: WebSocket | undefined;
    const stop = () => {
        clearInterval(timer);
        socket?.close();
        socket = undefined;
    };
    onCleanup(stop);

    const approve = (secret: string) => {
        stop();
        setApproved(true);
        if (tokenMode) void QuickConnect_authenticate({ body: { Secret: secret } }).then(signedIn, (e) => setError(message(e)));
        else router.post('/web/login/quick', { secret });
    };

    // Fallback when the socket cannot open: ask every 5 s, as jellyfin-web does.
    const poll = (secret: string) => {
        timer = window.setInterval(async () => {
            try {
                if ((await QuickConnect_connect({ query: { secret } })).Authenticated) approve(secret);
            } catch (e) {
                stop();
                setError(message(e));
            }
        }, 5000);
    };

    async function startQuick() {
        stop();
        setError('');
        setApproved(false);
        try {
            const status = await QuickConnect_initiate();
            setQuick(status);
            const secret = status.Secret;
            // The server pushes the approval the moment it happens.
            const ws = (socket = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/QuickConnect/Socket?secret=${encodeURIComponent(secret)}`));
            ws.onmessage = (e) => (JSON.parse(e.data) as Status).Authenticated && approve(secret);
            ws.onclose = () => socket === ws && !approved() && poll(secret);
        } catch (e) {
            setError(message(e));
        }
    }

    return (
        <main class="page flex flex-col items-center justify-center space-y-8 px-4 py-10">
            <Logo />
            <Alert text={error()} />
            {!!users()?.length && (
                <ul aria-label={t('app.login.users')} class="flex flex-wrap justify-center -ml-6 -mb-6 *:ml-6 *:mb-6">
                    <For each={users()}>
                        {(u) => (
                            <li>
                                <button
                                    type="button"
                                    data-nav
                                    class="bare focusable flex w-24 flex-col items-center space-y-2 rounded-xl p-2 text-sm text-soft"
                                    onClick={() => {
                                        form.setData('name', u.Name);
                                        password.focus();
                                    }}
                                >
                                    <span class="flex size-20 items-center justify-center rounded-full bg-raised text-2xl font-semibold text-white">
                                        {u.Name.charAt(0).toUpperCase()}
                                    </span>
                                    <span class="w-full truncate text-center">{u.Name}</span>
                                </button>
                            </li>
                        )}
                    </For>
                </ul>
            )}
            <form
                class="surface flex w-full max-w-sm flex-col space-y-5 p-8 shadow-2xl shadow-black/50"
                onSubmit={async (e) => {
                    e.preventDefault();
                    if (tokenMode) {
                        await Users_authenticateByName({ body: { Username: form.data.name, Pw: form.data.password } }).then(signedIn, (e) =>
                            setError(/^40[01]\b/.test(String((e as Error)?.message)) ? t('app.login.failed') : message(e)),
                        );
                        return;
                    }
                    if (window.NativeShell) await import('../platform/native').then((m) => m.signIn(form.data.name, form.data.password)).catch(() => undefined);
                    form.post('/web/login');
                }}
            >
                <h1 class="text-xl font-semibold">{t('app.login.title')}</h1>
                <label class="stack">
                    <span class="label">{t('app.login.user')}</span>
                    <input
                        type="text"
                        value={form.data.name}
                        onInput={(e) => form.setData('name', e.currentTarget.value)}
                    />
                    <Show when={form.errors.name}>
                        <span class="text-sm text-red-400">{form.errors.name}</span>
                    </Show>
                </label>
                <label class="stack">
                    <span class="label">{t('app.login.password')}</span>
                    <input
                        type="password"
                        ref={password}
                        value={form.data.password}
                        onInput={(e) => form.setData('password', e.currentTarget.value)}
                    />
                    <Show when={form.errors.password}>
                        <span class="text-sm text-red-400">{form.errors.password}</span>
                    </Show>
                </label>
                <CheckField label={t('app.login.remember')} checked={form.data.remember} onChange={(v) => form.setData('remember', v)} />
                <button type="submit" disabled={form.processing} class="primary w-full">
                    {t('app.login.submit')}
                </button>
                <Show when={enabled()}>
                    <button type="button" data-nav class="w-full" onClick={startQuick}>
                        {t('app.login.quick')}
                    </button>
                </Show>
                <a href="/web/forgotpasswordpin" data-nav class="btn w-full">
                    {t('app.login.forgot')}
                </a>
                <Show when={!tokenMode}>
                    <For each={props.providers ?? []}>
                        {(p) => (
                            <a href={`/web/login/${p.id}/start`} data-nav class="btn w-full">
                                {t('app.login.with', { name: p.name })}
                            </a>
                        )}
                    </For>
                </Show>
            </form>
            <Show when={quick()}>
                {(s) => (
                    <section class="surface flex w-full max-w-sm flex-col items-center space-y-3 p-6 text-center">
                        <p class="label">{t('app.login.quickCode')}</p>
                        <p class="text-5xl font-bold tracking-widest text-accent">{s().Code}</p>
                        {!approved() ? (
                            <p class="text-sm text-soft">
                                {t('app.login.quickHelp')}
                            </p>
                        ) : (
                            <p class="text-soft">{t('app.login.quickApproved')}</p>
                        )}
                    </section>
                )}
            </Show>
        </main>
    );
}
