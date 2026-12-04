import { Link } from 'inertia-adapter-solid';
import { For, Show, onCleanup, onMount } from 'solid-js';
import Card from '../components/Card';
import { installNav } from '../nav';
import type { ItemProps } from '../types';

const duration = (s: number) => {
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    return h > 0 ? `${h} h ${m} min` : `${m} min`;
};

const childTitle = (kind: string) => (kind === 'Series' ? 'Saisons' : kind === 'Season' ? 'Épisodes' : 'Éléments');

export default function Item(props: ItemProps) {
    let play: HTMLAnchorElement | undefined;

    const meta = () => {
        const i = props.item;
        return [
            i.year,
            i.runtime_seconds != null ? duration(i.runtime_seconds) : null,
            i.official_rating,
            i.community_rating != null ? `★ ${i.community_rating.toFixed(1)}` : null,
        ]
            .filter(Boolean)
            .join(' · ');
    };

    onMount(() => play?.focus());
    onMount(() => onCleanup(installNav()));

    return (
        <div class="min-h-screen bg-neutral-950 text-white">
            <Show when={props.backdrop}>
                {(src) => (
                    <img
                        src={src()}
                        alt=""
                        decoding="async"
                        class="fixed inset-0 h-full w-full object-cover opacity-30"
                    />
                )}
            </Show>
            <div class="relative px-4 py-4 sm:px-12 sm:py-8">
                <div class="flex flex-col gap-6 sm:flex-row sm:gap-10">
                    <Show when={props.poster}>{(poster) => <Card card={poster()} />}</Show>
                    <div class="flex max-w-3xl flex-col gap-4">
                        <h1 class="text-3xl sm:text-4xl">{props.item.name}</h1>
                        <div class="text-neutral-300">{meta()}</div>
                        <Show when={props.item.tagline}>
                            <p class="italic text-neutral-300">{props.item.tagline}</p>
                        </Show>
                        <Show when={props.item.overview}>
                            <p class="text-neutral-200">{props.item.overview}</p>
                        </Show>
                        <Show when={props.genres.length > 0}>
                            <p class="text-sm text-neutral-400">{props.genres.join(', ')}</p>
                        </Show>
                        <Show when={props.play}>
                            <Link
                                ref={(el) => (play = el)}
                                href={`/web/items/${props.play}/play`}
                                data-nav
                                class="w-fit rounded bg-sky-600 px-6 py-2 outline-hidden focus:outline-solid focus:outline-4 focus:outline-white"
                            >
                                Lire
                            </Link>
                        </Show>
                    </div>
                </div>
                <Show when={props.children.length > 0}>
                    <h2 class="mt-10 mb-4 text-2xl">{childTitle(props.item.kind)}</h2>
                    <div class="flex gap-4 overflow-x-auto">
                        <For each={props.children}>{(child) => <Card card={child} />}</For>
                    </div>
                </Show>
                <Show when={props.people.length > 0}>
                    <div class="mt-10 flex gap-4 overflow-x-auto">
                        <For each={props.people}>
                            {(person) => (
                                <div class="w-24 shrink-0 text-center">
                                    <Show when={person.image}>
                                        {(src) => (
                                            <img
                                                src={src()}
                                                alt=""
                                                decoding="async"
                                                class="mx-auto h-24 w-24 rounded-full object-cover"
                                            />
                                        )}
                                    </Show>
                                    <div class="truncate text-sm">{person.name}</div>
                                    <div class="truncate text-xs text-neutral-400">{person.role}</div>
                                </div>
                            )}
                        </For>
                    </div>
                </Show>
            </div>
        </div>
    );
}
