import { Link } from 'inertia-adapter-solid';
import { For, Show, onCleanup, onMount } from 'solid-js';
import Row from '../components/Row';
import TopBar from '../components/TopBar';
import { forget } from '../native';
import { installNav } from '../nav';
import type { HomeProps } from '../types';

export default function Home(props: HomeProps) {
    onMount(() => onCleanup(installNav()));
    const empty = () =>
        props.resume.length + props.next_up.length + props.latest.reduce((n, e) => n + e.items.length, 0) === 0;

    return (
        <main class="page px-4 py-4 sm:px-12 sm:py-8">
            <TopBar
                end={
                    <>
                        <Show when={props.is_admin}>
                            <Link href="/web/admin" class="nav-link" data-nav>
                                Administration
                            </Link>
                        </Show>
                        <Link href="/web/logout" method="post" as="button" onClick={forget} class="nav-link" data-nav>
                            Déconnexion
                        </Link>
                    </>
                }
            >
                <Link href="/web" class="nav-link" aria-current="page" data-nav>
                    Accueil
                </Link>
                <For each={props.libraries}>
                    {(lib) => (
                        <Link href={`/web/libraries/${lib.id}`} class="nav-link" data-nav>
                            {lib.name}
                        </Link>
                    )}
                </For>
                <Link href="/web/search" class="nav-link" data-nav>
                    Recherche
                </Link>
            </TopBar>
            <Row title="Reprendre" cards={props.resume} />
            <Row title="À suivre" cards={props.next_up} />
            <For each={props.latest}>
                {(entry) => <Row title={`Derniers ajouts · ${entry.library.name}`} cards={entry.items} />}
            </For>
            <Show when={empty()}>
                <div class="surface mx-auto mt-24 max-w-md p-8 text-center">
                    <p class="text-lg font-semibold">Rien à afficher pour l'instant</p>
                    <p class="mt-2 text-sm text-muted">Les bibliothèques apparaîtront ici dès leur premier scan.</p>
                </div>
            </Show>
        </main>
    );
}
