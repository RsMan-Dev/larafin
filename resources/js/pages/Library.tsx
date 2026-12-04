import { Link } from 'inertia-adapter-solid';
import { onCleanup, onMount } from 'solid-js';
import Grid from '../components/Grid';
import TopBar from '../components/TopBar';
import { installNav } from '../nav';
import type { LibraryProps } from '../types';

export default function Library(props: LibraryProps) {
    onMount(() => onCleanup(installNav()));

    return (
        <main class="page px-4 py-4 sm:px-12 sm:py-8">
            <TopBar>
                <Link href="/web" class="nav-link" data-nav>
                    Accueil
                </Link>
                <Link href="/web/search" class="nav-link" data-nav>
                    Recherche
                </Link>
            </TopBar>
            <div class="mb-8 flex items-baseline gap-3">
                <h1 class="text-3xl font-bold tracking-tight sm:text-4xl">{props.library.name}</h1>
                <span class="chip">{props.items.length}</span>
            </div>
            <Grid cards={props.items} />
        </main>
    );
}
