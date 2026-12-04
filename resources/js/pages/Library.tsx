import { Link } from 'inertia-adapter-solid';
import { onCleanup, onMount } from 'solid-js';
import Grid from '../components/Grid';
import { installNav } from '../nav';
import type { LibraryProps } from '../types';

export default function Library(props: LibraryProps) {
    onMount(() => onCleanup(installNav()));

    return (
        <main class="min-h-screen bg-neutral-950 px-4 py-4 sm:px-12 sm:py-8 text-white">
            <header class="mb-8 flex items-center gap-4">
                <h1 class="mr-4 text-2xl font-semibold">{props.library.name}</h1>
                <Link
                    href="/web"
                    class="rounded px-3 py-2 outline-hidden focus:outline-solid focus:outline-4 focus:outline-white"
                    data-nav
                >
                    Accueil
                </Link>
            </header>
            <Grid cards={props.items} />
        </main>
    );
}
