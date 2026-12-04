import { Link, router, useForm } from 'inertia-adapter-solid';
import { For, Show, onCleanup, onMount } from 'solid-js';
import { installNav } from '../nav';
import type { AdminProps } from '../types';

const BUTTON = 'rounded px-3 py-2 outline-hidden focus:outline-solid focus:outline-4 focus:outline-white';
const INPUT = 'rounded bg-neutral-800 px-3 py-2 outline-hidden focus:outline-solid focus:outline-2 focus:outline-white';

export default function Admin(props: AdminProps) {
    const user = useForm({ name: '', password: '', is_admin: false });
    const library = useForm({ name: '', kind: 'movies', path: '' });

    onMount(() => onCleanup(installNav()));

    return (
        <main class="min-h-screen bg-neutral-950 px-4 py-4 sm:px-12 sm:py-8 text-white">
            <header class="mb-10 flex items-center gap-4">
                <Link href="/web" class={BUTTON} data-nav>
                    Accueil
                </Link>
                <h1 class="text-2xl font-semibold">Administration</h1>
                <Show when={props.status}>
                    <p role="status" class="text-green-400">
                        {props.status}
                    </p>
                </Show>
                <For each={Object.values(props.errors ?? {})}>
                    {(error) => (
                        <p role="alert" class="text-red-400">
                            {error}
                        </p>
                    )}
                </For>
            </header>

            <section class="mb-12">
                <h2 class="mb-4 text-xl font-semibold">Utilisateurs</h2>
                <form
                    class="mb-6 flex flex-wrap items-end gap-4"
                    onSubmit={(e) => {
                        e.preventDefault();
                        user.post('/web/admin/users', { onSuccess: () => user.reset() });
                    }}
                >
                    <label class="flex flex-col gap-1">
                        <span class="text-sm text-neutral-300">Nom</span>
                        <input
                            type="text"
                            value={user.data.name}
                            onInput={(e) => user.setData('name', e.currentTarget.value)}
                            class={INPUT}
                            data-nav
                        />
                        <span class="text-sm text-red-500">{user.errors.name}</span>
                    </label>
                    <label class="flex flex-col gap-1">
                        <span class="text-sm text-neutral-300">Mot de passe</span>
                        <input
                            type="password"
                            value={user.data.password}
                            onInput={(e) => user.setData('password', e.currentTarget.value)}
                            class={INPUT}
                            data-nav
                        />
                        <span class="text-sm text-red-500">{user.errors.password}</span>
                    </label>
                    <label class="flex items-center gap-2 pb-2">
                        <input
                            type="checkbox"
                            checked={user.data.is_admin}
                            onChange={(e) => user.setData('is_admin', e.currentTarget.checked)}
                            data-nav
                        />
                        <span class="text-sm text-neutral-300">Administrateur</span>
                    </label>
                    <button type="submit" disabled={user.processing} class={`${BUTTON} bg-sky-600`} data-nav>
                        Ajouter l'utilisateur
                    </button>
                </form>
                <ul class="flex flex-col gap-2">
                    <For each={props.users}>
                        {(u) => (
                            <li class="flex items-center gap-4 rounded bg-neutral-900 px-4 py-2">
                                <span class="w-64 truncate">{u.name}</span>
                                <span class="w-32 text-sm text-neutral-400">
                                    {u.is_admin ? 'Administrateur' : 'Utilisateur'}
                                </span>
                                <span class="w-32 text-sm text-neutral-400">
                                    {u.is_disabled ? 'Désactivé' : 'Actif'}
                                </span>
                                <button
                                    type="button"
                                    class={`${BUTTON} bg-neutral-700`}
                                    data-nav
                                    onClick={() =>
                                        router.post(`/web/admin/users/${u.id}`, {
                                            is_admin: !u.is_admin,
                                            is_disabled: u.is_disabled,
                                        })
                                    }
                                >
                                    {u.is_admin ? 'Retirer admin' : 'Rendre admin'}
                                </button>
                                <button
                                    type="button"
                                    class={`${BUTTON} bg-neutral-700`}
                                    data-nav
                                    onClick={() =>
                                        router.post(`/web/admin/users/${u.id}`, {
                                            is_admin: u.is_admin,
                                            is_disabled: !u.is_disabled,
                                        })
                                    }
                                >
                                    {u.is_disabled ? 'Activer' : 'Désactiver'}
                                </button>
                                <button
                                    type="button"
                                    class={`${BUTTON} bg-red-700`}
                                    data-nav
                                    onClick={() =>
                                        confirm(`Supprimer ${u.name} ?`) &&
                                        router.post(`/web/admin/users/${u.id}/delete`)
                                    }
                                >
                                    Supprimer
                                </button>
                            </li>
                        )}
                    </For>
                </ul>
            </section>

            <section>
                <h2 class="mb-4 text-xl font-semibold">Bibliothèques</h2>
                <form
                    class="mb-6 flex flex-wrap items-end gap-4"
                    onSubmit={(e) => {
                        e.preventDefault();
                        library.post('/web/admin/libraries', { onSuccess: () => library.reset() });
                    }}
                >
                    <label class="flex flex-col gap-1">
                        <span class="text-sm text-neutral-300">Nom</span>
                        <input
                            type="text"
                            value={library.data.name}
                            onInput={(e) => library.setData('name', e.currentTarget.value)}
                            class={INPUT}
                            data-nav
                        />
                        <span class="text-sm text-red-500">{library.errors.name}</span>
                    </label>
                    <label class="flex flex-col gap-1">
                        <span class="text-sm text-neutral-300">Type</span>
                        <select
                            value={library.data.kind}
                            onChange={(e) => library.setData('kind', e.currentTarget.value)}
                            class={INPUT}
                            data-nav
                        >
                            <option value="movies">Films</option>
                            <option value="tvshows">Séries</option>
                            <option value="music">Musique</option>
                            <option value="boxsets">Collections</option>
                        </select>
                        <span class="text-sm text-red-500">{library.errors.kind}</span>
                    </label>
                    <label class="flex flex-col gap-1">
                        <span class="text-sm text-neutral-300">Chemin</span>
                        <input
                            type="text"
                            value={library.data.path}
                            onInput={(e) => library.setData('path', e.currentTarget.value)}
                            class={INPUT}
                            data-nav
                        />
                        <span class="text-sm text-red-500">{library.errors.path}</span>
                    </label>
                    <button type="submit" disabled={library.processing} class={`${BUTTON} bg-sky-600`} data-nav>
                        Ajouter la bibliothèque
                    </button>
                </form>
                <ul class="flex flex-col gap-2">
                    <For each={props.libraries}>
                        {(lib) => (
                            <li class="flex items-center gap-4 rounded bg-neutral-900 px-4 py-2">
                                <span class="w-64 truncate">{lib.name}</span>
                                <span class="w-32 text-sm text-neutral-400">{lib.kind}</span>
                                <button
                                    type="button"
                                    class={`${BUTTON} bg-neutral-700`}
                                    data-nav
                                    onClick={() => router.post(`/web/admin/libraries/${lib.id}/scan`)}
                                >
                                    Scanner
                                </button>
                                <button
                                    type="button"
                                    class={`${BUTTON} bg-red-700`}
                                    data-nav
                                    onClick={() =>
                                        confirm(`Supprimer la bibliothèque ${lib.name} et tous ses éléments ?`) &&
                                        router.post(`/web/admin/libraries/${lib.id}/delete`)
                                    }
                                >
                                    Supprimer
                                </button>
                            </li>
                        )}
                    </For>
                </ul>
            </section>
        </main>
    );
}
