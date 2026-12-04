import { Link, router } from 'inertia-adapter-solid';
import { For, Show, createSignal, onCleanup, onMount } from 'solid-js';
import Card from '../components/Card';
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
        <div class="min-h-screen bg-neutral-950 px-4 py-4 sm:px-12 sm:py-8 text-white">
            <div class="flex items-center gap-6">
                <Link
                    href="/web"
                    data-nav
                    class="rounded px-4 py-2 outline-hidden focus:outline-solid focus:outline-4 focus:outline-white"
                >
                    Accueil
                </Link>
                <input
                    ref={(el) => (input = el)}
                    type="text"
                    data-nav
                    aria-label="Recherche"
                    value={q()}
                    onInput={(e) => onInput(e.currentTarget.value)}
                    class="w-full rounded bg-neutral-800 px-4 py-2 outline-hidden focus:outline-solid focus:outline-4 focus:outline-white"
                />
            </div>
            <div class="mt-8 flex flex-wrap gap-4">
                <For each={props.results}>{(card) => <Card card={card} />}</For>
            </div>
            <Show when={props.q !== '' && props.results.length === 0}>
                <p class="mt-8 text-neutral-400">Aucun résultat</p>
            </Show>
        </div>
    );
}
