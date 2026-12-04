import { Link, router, useForm } from 'inertia-adapter-solid';
import { For, Show, onCleanup, onMount } from 'solid-js';
import TopBar from '../components/TopBar';
import { installNav } from '../nav';
import type { AdminProps } from '../types';

export default function Admin(props: AdminProps) {
    const user = useForm({ name: '', password: '', is_admin: false });
    const library = useForm({ name: '', kind: 'movies', path: '' });

    onMount(() => onCleanup(installNav()));

    return (
        <main class="page px-4 py-4 sm:px-12 sm:py-8">
            <TopBar>
                <Link href="/web" class="nav-link" data-nav>
                    Accueil
                </Link>
                <Link href="/web/admin" class="nav-link" aria-current="page" data-nav>
                    Administration
                </Link>
            </TopBar>
            <Show when={props.status}>
                <p role="status" class="surface mb-6 border-emerald-500/30 px-5 py-3 text-emerald-300">
                    {props.status}
                </p>
            </Show>
            <For each={Object.values(props.errors ?? {})}>
                {(error) => (
                    <p role="alert" class="surface mb-6 border-red-500/30 px-5 py-3 text-red-300">
                        {error}
                    </p>
                )}
            </For>

            <section class="surface mb-8 p-5 sm:p-8">
                <h2 class="section-title">Utilisateurs</h2>
                <form
                    class="mb-6 flex flex-wrap items-end gap-4 border-b border-line pb-6"
                    onSubmit={(e) => {
                        e.preventDefault();
                        user.post('/web/admin/users', { onSuccess: () => user.reset() });
                    }}
                >
                    <label class="flex flex-col gap-1">
                        <span class="label">Nom</span>
                        <input
                            type="text"
                            value={user.data.name}
                            onInput={(e) => user.setData('name', e.currentTarget.value)}
                            class="field"
                            data-nav
                        />
                        <span class="text-sm text-red-400">{user.errors.name}</span>
                    </label>
                    <label class="flex flex-col gap-1">
                        <span class="label">Mot de passe</span>
                        <input
                            type="password"
                            value={user.data.password}
                            onInput={(e) => user.setData('password', e.currentTarget.value)}
                            class="field"
                            data-nav
                        />
                        <span class="text-sm text-red-400">{user.errors.password}</span>
                    </label>
                    <label class="flex items-center gap-2 pb-2">
                        <input
                            type="checkbox"
                            class="focusable h-5 w-5 accent-accent"
                            checked={user.data.is_admin}
                            onChange={(e) => user.setData('is_admin', e.currentTarget.checked)}
                            data-nav
                        />
                        <span class="label">Administrateur</span>
                    </label>
                    <button type="submit" disabled={user.processing} class="btn primary" data-nav>
                        Ajouter l'utilisateur
                    </button>
                </form>
                <ul class="flex flex-col gap-2">
                    <For each={props.users}>
                        {(u) => (
                            <li class="flex flex-wrap items-center gap-4 rounded-xl bg-white/[0.03] px-4 py-3">
                                <span class="w-64 truncate">{u.name}</span>
                                <span class="w-32 text-sm text-muted">
                                    {u.is_admin ? 'Administrateur' : 'Utilisateur'}
                                </span>
                                <span class="w-32 text-sm text-muted">{u.is_disabled ? 'Désactivé' : 'Actif'}</span>
                                <button
                                    type="button"
                                    class="btn"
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
                                    class="btn"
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
                                    class="btn danger"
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

            <section class="surface mb-8 p-5 sm:p-8">
                <h2 class="section-title">Bibliothèques</h2>
                <form
                    class="mb-6 flex flex-wrap items-end gap-4 border-b border-line pb-6"
                    onSubmit={(e) => {
                        e.preventDefault();
                        library.post('/web/admin/libraries', { onSuccess: () => library.reset() });
                    }}
                >
                    <label class="flex flex-col gap-1">
                        <span class="label">Nom</span>
                        <input
                            type="text"
                            value={library.data.name}
                            onInput={(e) => library.setData('name', e.currentTarget.value)}
                            class="field"
                            data-nav
                        />
                        <span class="text-sm text-red-400">{library.errors.name}</span>
                    </label>
                    <label class="flex flex-col gap-1">
                        <span class="label">Type</span>
                        <select
                            value={library.data.kind}
                            onChange={(e) => library.setData('kind', e.currentTarget.value)}
                            class="field"
                            data-nav
                        >
                            <option value="movies">Films</option>
                            <option value="tvshows">Séries</option>
                            <option value="music">Musique</option>
                            <option value="boxsets">Collections</option>
                        </select>
                        <span class="text-sm text-red-400">{library.errors.kind}</span>
                    </label>
                    <label class="flex flex-col gap-1">
                        <span class="label">Chemin</span>
                        <input
                            type="text"
                            value={library.data.path}
                            onInput={(e) => library.setData('path', e.currentTarget.value)}
                            class="field"
                            data-nav
                        />
                        <span class="text-sm text-red-400">{library.errors.path}</span>
                    </label>
                    <button type="submit" disabled={library.processing} class="btn primary" data-nav>
                        Ajouter la bibliothèque
                    </button>
                </form>
                <ul class="flex flex-col gap-2">
                    <For each={props.libraries}>
                        {(lib) => (
                            <li class="flex flex-wrap items-center gap-4 rounded-xl bg-white/[0.03] px-4 py-3">
                                <span class="w-64 truncate">{lib.name}</span>
                                <span class="w-32 text-sm text-muted">{lib.kind}</span>
                                <button
                                    type="button"
                                    class="btn"
                                    data-nav
                                    onClick={() => router.post(`/web/admin/libraries/${lib.id}/scan`)}
                                >
                                    Scanner
                                </button>
                                <button
                                    type="button"
                                    class="btn danger"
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
