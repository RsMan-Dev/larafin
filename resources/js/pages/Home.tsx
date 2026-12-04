import { Link } from 'inertia-adapter-solid';
import { For, Show, onCleanup, onMount } from 'solid-js';
import Row from '../components/Row';
import { forget } from '../native';
import { installNav } from '../nav';
import type { HomeProps } from '../types';

const LINK = 'rounded px-3 py-2 outline-hidden focus:outline-solid focus:outline-4 focus:outline-white';

export default function Home(props: HomeProps) {
    onMount(() => onCleanup(installNav()));

    return (
        <main class="min-h-screen bg-neutral-950 px-4 py-4 sm:px-12 sm:py-8 text-white">
            <header class="mb-10 flex flex-wrap items-center gap-4">
                <For each={props.libraries}>
                    {(lib) => (
                        <Link href={`/web/libraries/${lib.id}`} class={LINK} data-nav>
                            {lib.name}
                        </Link>
                    )}
                </For>
                <Link href="/web/search" class={LINK} data-nav>
                    Recherche
                </Link>
                <Show when={props.is_admin}>
                    <Link href="/web/admin" class={LINK} data-nav>
                        Administration
                    </Link>
                </Show>
                <Link href="/web/logout" method="post" as="button" onClick={forget} class={`${LINK} ml-auto`} data-nav>
                    Déconnexion
                </Link>
            </header>
            <Row title="Reprendre" cards={props.resume} />
            <Row title="À suivre" cards={props.next_up} />
            <For each={props.latest}>
                {(entry) => <Row title={`Derniers ajouts : ${entry.library.name}`} cards={entry.items} />}
            </For>
        </main>
    );
}
