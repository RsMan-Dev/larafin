import { useForm } from 'inertia-adapter-solid';
import { Show } from 'solid-js';
import { signIn } from '../native';

export default function Login() {
    const form = useForm({ name: '', password: '' });

    return (
        <div class="flex min-h-screen items-center justify-center bg-neutral-950 text-white">
            <form
                class="flex w-80 flex-col gap-5"
                onSubmit={async (e) => {
                    e.preventDefault();
                    await signIn(form.data.name, form.data.password).catch(() => undefined);
                    form.post('/web/login');
                }}
            >
                <label class="flex flex-col gap-1">
                    <span class="text-sm text-neutral-300">Nom</span>
                    <input
                        type="text"
                        value={form.data.name}
                        onInput={(e) => form.setData('name', e.currentTarget.value)}
                        class="rounded bg-neutral-800 px-3 py-2 outline-hidden focus:outline-solid focus:outline-2 focus:outline-white"
                    />
                    <Show when={form.errors.name}>
                        <span class="text-sm text-red-500">{form.errors.name}</span>
                    </Show>
                </label>
                <label class="flex flex-col gap-1">
                    <span class="text-sm text-neutral-300">Mot de passe</span>
                    <input
                        type="password"
                        value={form.data.password}
                        onInput={(e) => form.setData('password', e.currentTarget.value)}
                        class="rounded bg-neutral-800 px-3 py-2 outline-hidden focus:outline-solid focus:outline-2 focus:outline-white"
                    />
                    <Show when={form.errors.password}>
                        <span class="text-sm text-red-500">{form.errors.password}</span>
                    </Show>
                </label>
                <button
                    type="submit"
                    disabled={form.processing}
                    class="rounded bg-sky-600 px-4 py-2 outline-hidden focus:outline-solid focus:outline-2 focus:outline-white disabled:opacity-50"
                >
                    Se connecter
                </button>
            </form>
        </div>
    );
}
