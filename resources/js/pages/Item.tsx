import { Link } from 'inertia-adapter-solid';
import { For, Show, onCleanup, onMount } from 'solid-js';
import Card, { hue } from '../components/Card';
import TopBar from '../components/TopBar';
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
        ].filter((m) => m != null && m !== '');
    };

    onMount(() => play?.focus());
    onMount(() => onCleanup(installNav()));

    return (
        <div class="page relative overflow-hidden">
            <Show when={props.backdrop}>
                {(src) => (
                    <div class="pointer-events-none absolute inset-x-0 top-0 h-[85vh]">
                        <img src={src()} alt="" decoding="async" onError={(e) => e.currentTarget.remove()} class="h-full w-full object-cover opacity-60" />
                        <div class="absolute inset-0 bg-gradient-to-t from-ink via-ink/70 to-ink/10" />
                        <div class="absolute inset-0 bg-gradient-to-r from-ink/90 via-ink/30 to-transparent" />
                    </div>
                )}
            </Show>
            <div class="relative px-4 py-4 sm:px-12 sm:py-8">
                <TopBar>
                    <Link href="/web" class="nav-link" data-nav>
                        Accueil
                    </Link>
                    <Link href="/web/search" class="nav-link" data-nav>
                        Recherche
                    </Link>
                </TopBar>
                <div class="flex flex-col gap-8 sm:flex-row sm:items-end sm:gap-12 sm:pt-[12vh]">
                    <Show when={props.poster}>{(poster) => <Card card={poster()} caption={false} />}</Show>
                    <div class="flex max-w-3xl flex-col gap-5">
                        <h1 class="text-4xl leading-tight font-bold tracking-tight text-white drop-shadow sm:text-6xl">
                            {props.item.name}
                        </h1>
                        <Show when={props.item.original_title && props.item.original_title !== props.item.name}>
                            <p class="-mt-3 text-soft">{props.item.original_title}</p>
                        </Show>
                        <div class="flex flex-wrap gap-2">
                            <For each={meta()}>{(m) => <span class="chip">{m}</span>}</For>
                            <For each={props.genres}>
                                {(g) => <span class="chip border-transparent bg-transparent text-muted">{g}</span>}
                            </For>
                        </div>
                        <Show when={props.item.tagline}>
                            <p class="text-lg text-soft italic">{props.item.tagline}</p>
                        </Show>
                        <Show when={props.item.overview}>
                            <p class="max-w-2xl leading-relaxed text-soft">{props.item.overview}</p>
                        </Show>
                        <Show when={props.play}>
                            <Link
                                ref={(el) => (play = el)}
                                href={`/web/items/${props.play}/play`}
                                data-nav
                                class="btn primary w-fit px-8 py-3 text-base"
                            >
                                <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
                                    <path d="M7 4.5v15l12-7.5z" fill="currentColor" />
                                </svg>
                                Lire
                            </Link>
                        </Show>
                    </div>
                </div>
                <Show when={props.children.length > 0}>
                    <h2 class="section-title mt-14">{childTitle(props.item.kind)}</h2>
                    <div class="scroller -mx-4 flex gap-5 overflow-x-auto px-4 pt-2 pb-6 sm:-mx-12 sm:px-12">
                        <For each={props.children}>{(child) => <Card card={child} />}</For>
                    </div>
                </Show>
                <Show when={props.people.length > 0}>
                    <h2 class="section-title mt-10">Distribution</h2>
                    <div class="scroller -mx-4 flex gap-5 overflow-x-auto px-4 pb-4 sm:-mx-12 sm:px-12">
                        <For each={props.people}>
                            {(person) => (
                                <div class="w-28 shrink-0 text-center">
                                    <div
                                        class="mx-auto grid h-24 w-24 place-items-center overflow-hidden rounded-full text-2xl font-semibold text-white/80"
                                        style={{ background: `hsl(${hue(person.name)} 30% 22%)` }}
                                    >
                                        {person.name.charAt(0)}
                                        <Show when={person.image}>
                                            {(src) => (
                                                <img
                                                    src={src()}
                                                    alt=""
                                                    decoding="async"
                                                    loading="lazy"
                                                    onError={(e) => e.currentTarget.remove()}
                                                    class="col-start-1 row-start-1 h-24 w-24 object-cover"
                                                />
                                            )}
                                        </Show>
                                    </div>
                                    <div class="mt-2 truncate text-sm font-medium">{person.name}</div>
                                    <div class="truncate text-xs text-muted">{person.role}</div>
                                </div>
                            )}
                        </For>
                    </div>
                </Show>
            </div>
        </div>
    );
}
