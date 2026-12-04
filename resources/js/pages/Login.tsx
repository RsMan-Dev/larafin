import { useForm } from 'inertia-adapter-solid';
import { createResource, createSignal, For, onCleanup, Show } from 'solid-js';
import banner from '../../images/banner.png';
import { api } from '../api';
import { signIn } from '../native';

type Candidate = { Name: string };
type QuickStatus = { Code: string; Secret: string; Authenticated: boolean };

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

export default function Login() {
    const form = useForm({ name: '', password: '', remember: false });
    const [error, setError] = createSignal('');
    const [quick, setQuick] = createSignal<QuickStatus | null>(null);
    const [approved, setApproved] = createSignal(false);
    const [forgot, setForgot] = createSignal(false);
    let password!: HTMLInputElement;
    let timer: number | undefined;

    const [users] = createResource(() =>
        fetch('/Users/Public')
            .then((r) => (r.ok ? (r.json() as Promise<Candidate[]>) : Promise.reject(new Error(`${r.status} /Users/Public`))))
            .catch((e) => {
                setError(message(e));
                return [];
            }),
    );
    const [enabled] = createResource(() =>
        api<boolean>('/QuickConnect/Enabled').catch((e) => {
            setError(message(e));
            return false;
        }),
    );

    const stop = () => clearInterval(timer);
    onCleanup(stop);

    async function startQuick() {
        stop();
        setError('');
        setApproved(false);
        try {
            const status = await api<QuickStatus>('/QuickConnect/Initiate', { method: 'POST' });
            setQuick(status);
            timer = window.setInterval(async () => {
                try {
                    const s = await api<QuickStatus>('/QuickConnect/Connect', { query: { secret: status.Secret } });
                    if (s.Authenticated) {
                        stop();
                        setApproved(true);
                    }
                } catch (e) {
                    stop();
                    setError(message(e));
                }
            }, 5000);
        } catch (e) {
            setError(message(e));
        }
    }

    const pick = (name: string) => {
        form.setData('name', name);
        password.focus();
    };

    return (
        <main class="page flex flex-col items-center justify-center space-y-8 px-4 py-10">
            <img src={banner} alt="larafin" class="h-7 w-auto" />
            <Show when={error()}>
                <p role="alert" class="w-full max-w-sm rounded-xl bg-red-500/15 px-4 py-3 text-sm text-red-300">
                    {error()}
                </p>
            </Show>
            <Show when={users()?.length}>
                <section aria-label="Utilisateurs" class="flex flex-wrap justify-center -ml-6 -mb-6 *:ml-6 *:mb-6">
                    <For each={users()}>
                        {(u) => (
                            <button
                                type="button"
                                data-nav
                                class="focusable mb-6 flex w-24 flex-col items-center space-y-2 rounded-xl p-2 text-sm text-soft"
                                onClick={() => pick(u.Name)}
                            >
                                <span class="flex size-20 items-center justify-center rounded-full bg-raised text-2xl font-semibold text-white">
                                    {u.Name.charAt(0).toUpperCase()}
                                </span>
                                <span class="w-full truncate text-center">{u.Name}</span>
                            </button>
                        )}
                    </For>
                </section>
            </Show>
            <form
                class="surface flex w-full max-w-sm flex-col space-y-5 p-8 shadow-2xl shadow-black/50"
                onSubmit={async (e) => {
                    e.preventDefault();
                    await signIn(form.data.name, form.data.password).catch(() => undefined);
                    form.post('/web/login');
                }}
            >
                <h1 class="text-xl font-semibold">Connexion</h1>
                <label class="flex flex-col space-y-2">
                    <span class="label">Utilisateur</span>
                    <input
                        type="text"
                        value={form.data.name}
                        onInput={(e) => form.setData('name', e.currentTarget.value)}
                        class="field"
                    />
                    <Show when={form.errors.name}>
                        <span class="text-sm text-red-400">{form.errors.name}</span>
                    </Show>
                </label>
                <label class="flex flex-col space-y-2">
                    <span class="label">Mot de passe</span>
                    <input
                        type="password"
                        ref={password}
                        value={form.data.password}
                        onInput={(e) => form.setData('password', e.currentTarget.value)}
                        class="field"
                    />
                    <Show when={form.errors.password}>
                        <span class="text-sm text-red-400">{form.errors.password}</span>
                    </Show>
                </label>
                <label class="flex items-center space-x-2 text-sm text-soft">
                    <input
                        type="checkbox"
                        checked={form.data.remember}
                        onChange={(e) => form.setData('remember', e.currentTarget.checked)}
                        class="size-4 accent-accent"
                    />
                    Se souvenir de moi
                </label>
                <button type="submit" disabled={form.processing} class="btn primary w-full py-3">
                    Se connecter
                </button>
                <Show when={enabled()}>
                    <button type="button" data-nav class="btn focusable w-full py-3" onClick={startQuick}>
                        Connexion rapide
                    </button>
                </Show>
                <button
                    type="button"
                    data-nav
                    class="btn focusable w-full py-3"
                    aria-expanded={forgot()}
                    onClick={() => setForgot(!forgot())}
                >
                    Mot de passe oublié ?
                </button>
            </form>
            <Show when={forgot()}>
                <p class="max-w-sm text-center text-sm text-soft">
                    Contactez l'administrateur du serveur pour réinitialiser votre mot de passe.
                </p>
            </Show>
            <Show when={quick()}>
                {(s) => (
                    <section class="surface flex w-full max-w-sm flex-col items-center space-y-3 p-6 text-center">
                        <p class="label">Code de connexion rapide</p>
                        <p class="text-5xl font-bold tracking-widest text-accent">{s().Code}</p>
                        <Show when={!approved()} fallback={<p class="text-soft">Code approuvé, connexion…</p>}>
                            <p class="text-sm text-soft">
                                Saisissez ce code dans un appareil déjà connecté (Paramètres &gt; Connexion rapide).
                            </p>
                        </Show>
                    </section>
                )}
            </Show>
        </main>
    );
}
