import { Link, router, usePage } from 'inertia-adapter-solid';
import { For, Show, createEffect, createSignal, lazy, on, onMount } from 'solid-js';
import { makeEventListener } from '@solid-primitives/event-listener';
import type { JSX } from 'solid-js';
import Logo from '../atoms/Logo';
import { api, itemHref, userId } from '../../api';
import { forget } from '../../native';
import type { BaseItem, ItemsResult, SharedProps } from '../../types';
// Out of the entry: they render after the first paint.
const Screensaver = lazy(() => import('../organisms/Library/Screensaver'));
import Icon from '../atoms/Icon';
const SyncPlayButton = lazy(() => import('../organisms/SyncPlay/Menu'));
import AudioBar from '../organisms/Player/AudioBar';
import { player } from '../organisms/Player/controller';
const CastMenu = lazy(() => import('../organisms/Player/CastMenu'));

export type Tab = { label: string; href: string; icon?: string; current?: boolean };

const VIEW_ICONS: Record<string, string> = {
    movies: 'movie',
    tvshows: 'tv',
    boxsets: 'video_library',
    music: 'library_music',
    homevideos: 'video_library',
    photos: 'photo_library',
    livetv: 'live_tv',
};

const ADMIN: [string, string, string][] = [
    ['/web/admin', 'Tableau de bord', 'dashboard'],
    ['/web/admin/users', 'Utilisateurs', 'group'],
    ['/web/admin/libraries', 'Bibliothèques', 'video_library'],
    ['/web/admin/playback', 'Lecture', 'play_circle'],
    ['/web/admin/tasks', 'Tâches planifiées', 'schedule'],
    ['/web/admin/activity', 'Activité', 'history'],
];

/** The media views, fetched once per session. */
let views: Promise<BaseItem[]> | undefined;
const loadViews = () =>
    (views ??= api<ItemsResult>('/UserViews', { query: { userId: userId() } }).then(
        (r) => r.Items,
        () => {
            views = undefined;
            return [];
        },
    ));

function Entry(props: { href: string; icon: string; label: string }) {
    const here = () => location.pathname === props.href;
    return (
        <Link
            href={props.href}
            class="nav-link relative flex items-center"
            data-nav
            aria-current={here() ? 'page' : undefined}
        >
            <Show when={here()}>
                <span class="absolute inset-y-1 left-0 w-1 rounded bg-accent" />
            </Show>
            <Icon name={props.icon} class="mr-4 text-muted" />
            {props.label}
        </Link>
    );
}

function Tabs(props: { tabs: Tab[]; class: string }) {
    return (
        <nav class={props.class}>
            <ul class="flex w-full items-center">
                <For each={props.tabs}>
                    {(tab) => (
                        // auto margins centre the row when it fits; justify-center would push overflow out of reach on the left
                        <li class="flex shrink-0 first:ml-auto last:mr-auto">
                            <Link
                                href={tab.href}
                                ref={(el) => tab.current && queueMicrotask(() => el.scrollIntoView({ block: 'nearest', inline: 'center' }))}
                                class="nav-link mx-2 my-1 flex h-[2.5rem] shrink-0 items-center"
                                data-nav
                                aria-current={tab.current ? 'page' : undefined}
                            >
                                <Show when={tab.icon}>{(icon) => <Icon name={icon()} size={20} class="mr-2.5" />}</Show>
                                {tab.label}
                            </Link>
                        </li>
                    )}
                </For>
            </ul>
        </nav>
    );
}

/** The page frame: fixed top bar, side drawer, and padded content. */
export default function AppShell(props: {
    title?: string;
    tabs?: Tab[];
    back?: boolean;
    transparent?: boolean;
    children?: JSX.Element;
}) {
    const page = usePage<SharedProps>();
    const [open, setOpen] = createSignal(false);
    const [mediaViews, setViews] = createSignal<BaseItem[]>([]);
    createEffect(on(open, (o) => {
        if (o) void loadViews().then(setViews);
    }));

    onMount(() => {
        const key = (e: KeyboardEvent) => {
            if (e.key === 'Escape') setOpen(false);
        };
        makeEventListener(window, 'keydown', key);
    });

    return (
        <div class="min-h-screen text-soft">
            <header
                class="fixed inset-x-0 top-0 z-40"
                style={{ background: props.transparent ? 'linear-gradient(180deg, rgba(0,0,0,.6), transparent)' : 'linear-gradient(180deg, rgba(var(--c-header),.95) 30%, rgba(var(--c-header),.5) 55%, transparent 90%)' }}
            >
                <div class="flex h-[5rem] items-center px-4">
                    <div class="flex items-center space-x-1">
                        <Show when={props.back}>
                            <button type="button" class="icon mx-1" data-nav aria-label="Retour" onClick={() => history.back()}>
                                <Icon name="arrow_back" />
                            </button>
                            <Link href="/web" class="btn icon mx-1" data-nav aria-label="Accueil">
                                <Icon name="home" />
                            </Link>
                        </Show>
                        <button type="button" class="icon mx-1" data-nav aria-label="Menu" onClick={() => setOpen(true)}>
                            <Icon name="menu" />
                        </button>
                        <Show
                            when={props.title}
                            fallback={
                                <Link href="/web" class="focusable ml-2 rounded" data-nav aria-label="Accueil">
                                    <Logo />
                                </Link>
                            }
                        >
                            <h1 class="ml-2 truncate text-[1.17rem] font-normal">{props.title}</h1>
                        </Show>
                    </div>
                    <Tabs tabs={props.tabs ?? []} class="hidden flex-1 justify-center space-x-2 md:flex" />
                    <div class="ml-auto flex items-center space-x-1">
                        <SyncPlayButton class="btn icon mx-1" />
                        <CastMenu />
                        <Link href="/web/search" class="btn icon mx-1" data-nav aria-label="Recherche">
                            <Icon name="search" />
                        </Link>
                        <Link
                            href="/web/preferences"
                            class="focusable mr-4 ml-1 grid h-[2rem] w-[2rem] place-items-center rounded-full border border-line"
                            data-nav
                            aria-label="Préférences"
                        >
                            <Icon name="person" size={20} />
                        </Link>
                    </div>
                </div>
                <Show when={props.tabs}>
                    <Tabs
                        tabs={props.tabs ?? []}
                        class="scroller flex h-12 items-center overflow-x-auto md:hidden"
                    />
                </Show>
            </header>

            <main class={`anim-fade px-[3.3vw] pt-[5.5rem] pb-12 ${props.tabs ? 'max-md:pt-[8.75rem]' : ''}`}>{props.children}</main>
            <Show when={player.current()}>
                <div class="h-24" />
            </Show>
            <AudioBar />

            <div
                class={`fixed inset-0 z-50 bg-black/40 transition-opacity duration-[240ms] ease-out ${open() ? 'opacity-100' : 'pointer-events-none opacity-0'}`}
                onClick={() => setOpen(false)}
            />
            {/* Kept mounted so the slide-out plays; visibility (not inert: Chrome 61) keeps its links out of focus once closed. */}
            <aside
                class={`fixed inset-y-0 left-0 z-50 flex w-80 max-w-[85vw] flex-col overflow-y-auto bg-header/90 py-2 transition-[transform,visibility] duration-[240ms] ease-out ${open() ? 'translate-x-0' : 'invisible -translate-x-full'}`}
                aria-hidden={open() ? undefined : 'true'}
                onClick={(e) => {
                    if ((e.target as Element).closest('a,button')) setOpen(false);
                }}
            >
                <Entry href="/web" icon="home" label="Accueil" />
                <Entry href="/web?tab=favorites" icon="favorite" label="Favoris" />
                <section>
                    <h2 class="label px-4 pt-4 pb-1">Médias</h2>
                    <For each={mediaViews()}>
                        {(view) => (
                            <Entry
                                href={view.CollectionType === 'livetv' ? '/web/livetv' : itemHref(view)}
                                icon={VIEW_ICONS[view.CollectionType ?? ''] ?? 'folder'}
                                label={view.Name}
                            />
                        )}
                    </For>
                </section>
                <Show when={page.props.is_admin}>
                    <section>
                        <h2 class="label px-4 pt-4 pb-1">Administration</h2>
                        <For each={ADMIN}>{([href, label, icon]) => <Entry href={href} icon={icon} label={label} />}</For>
                    </section>
                </Show>
                <section>
                    <h2 class="label px-4 pt-4 pb-1">Utilisateur</h2>
                    <Entry href="/web/preferences" icon="settings" label="Paramètres" />
                    <button
                        type="button"
                        class="menu-item"
                        data-nav
                        onClick={() => {
                            forget();
                            router.post('/web/logout');
                        }}
                    >
                        <Icon name="logout" class="mr-4 text-muted" />
                        Se déconnecter
                    </button>
                </section>
            </aside>
            <Screensaver />
        </div>
    );
}
