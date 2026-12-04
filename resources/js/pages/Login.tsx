import { useForm } from 'inertia-adapter-solid';
import { Show } from 'solid-js';
import banner from '../../images/banner.png';
import { signIn } from '../native';

export default function Login() {
    const form = useForm({ name: '', password: '' });

    return (
        <div class="page flex flex-col items-center justify-center gap-8 px-4">
            <img src={banner} alt="larafin" class="h-7 w-auto" />
            <form
                class="surface flex w-full max-w-sm flex-col gap-5 p-8 shadow-2xl shadow-black/50"
                onSubmit={async (e) => {
                    e.preventDefault();
                    await signIn(form.data.name, form.data.password).catch(() => undefined);
                    form.post('/web/login');
                }}
            >
                <h1 class="text-xl font-semibold">Connexion</h1>
                <label class="flex flex-col gap-2">
                    <span class="label">Nom</span>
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
                <label class="flex flex-col gap-2">
                    <span class="label">Mot de passe</span>
                    <input
                        type="password"
                        value={form.data.password}
                        onInput={(e) => form.setData('password', e.currentTarget.value)}
                        class="field"
                    />
                    <Show when={form.errors.password}>
                        <span class="text-sm text-red-400">{form.errors.password}</span>
                    </Show>
                </label>
                <button type="submit" disabled={form.processing} class="btn primary mt-2 w-full py-3">
                    Se connecter
                </button>
            </form>
        </div>
    );
}
