import { Link, router } from 'inertia-adapter-solid';
import { For, Show, createSignal, onCleanup, onMount } from 'solid-js';
import Card from '../components/Card';
import TopBar from '../components/TopBar';
import { installNav } from '../nav';
import type { SearchProps } from '../types';

export default function Search(props: SearchProps) {
    const [q, setQ] = createSignal(props.q);
    let input: HTMLInputElement | undefined;
    let timer: number | undefined;

    const onInput = (value: string) => {
        setQ(value);
        clearTimeout(timer);
        timer = window.setTimeout(
            () => router.get('/web/search', { q: value }, { preserveState: true, replace: true }),
            300,
        );
    };

    onMount(() => input?.focus());
    onMount(() => onCleanup(installNav()));
    onCleanup(() => clearTimeout(timer));

    return (
        <main class="page px-4 py-4 sm:px-12 sm:py-8">
            <TopBar>
                <Link href="/web" class="nav-link" data-nav>
                    Accueil
                </Link>
                <Link href="/web/search" class="nav-link" aria-current="page" data-nav>
                    Recherche
                </Link>
            </TopBar>
            <label class="relative block max-w-3xl">
                <svg
                    viewBox="0 0 24 24"
                    width="22"
                    height="22"
                    aria-hidden="true"
                    class="pointer-events-none absolute top-1/2 left-5 -translate-y-1/2 text-muted"
                >
                    <circle cx="11" cy="11" r="7" fill="none" stroke="currentColor" stroke-width="2" />
                    <path d="m20 20-3.5-3.5" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
                </svg>
                <input
                    ref={(el) => (input = el)}
                    type="search"
                    data-nav
                    aria-label="Recherche"
                    placeholder="Films, séries, personnes…"
                    value={q()}
                    onInput={(e) => onInput(e.currentTarget.value)}
                    class="field w-full rounded-full py-4 pr-6 pl-14 text-lg"
                />
            </label>
            <div class="mt-10 flex flex-wrap justify-center gap-5 sm:justify-start">
                <For each={props.results}>{(card) => <Card card={card} />}</For>
            </div>
            <Show when={props.q !== '' && props.results.length === 0}>
                <p class="mt-16 text-center text-muted">Aucun résultat pour « {props.q} »</p>
            </Show>
        </main>
    );
}
