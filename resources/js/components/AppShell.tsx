import { Link, router, usePage } from 'inertia-adapter-solid';
import { For, Show, createEffect, createSignal, on, onCleanup, onMount } from 'solid-js';
import type { JSX } from 'solid-js';
import banner from '../../images/banner.png';
import { api, itemHref, setApi, userId } from '../api';
import { forget } from '../native';
import type { BaseItem, ItemsResult, SharedProps } from '../types';
import Icon from './Icon';

export type Tab = { label: string; href: string; icon?: string; current?: boolean };

const VIEW_ICONS: Record<string, string> = {
    movies: 'movie',
    tvshows: 'tv',
    boxsets: 'video_library',
    music: 'library_music',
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

const entry = 'focusable relative flex items-center gap-4 rounded-lg px-4 py-2.5 text-sm text-soft';

function Entry(props: { href: string; icon: string; label: string }) {
    const here = () => location.pathname === props.href;
    return (
        <Link
            href={props.href}
            class={`${entry} ${here() ? 'bg-white/10 text-white' : ''}`}
            data-nav
            aria-current={here() ? 'page' : undefined}
        >
            <Show when={here()}>
                <span class="absolute inset-y-1 left-0 w-1 rounded bg-accent" />
            </Show>
            <Icon name={props.icon} class="text-muted" />
            {props.label}
        </Link>
    );
}

function Tabs(props: { tabs: Tab[]; class: string }) {
    return (
        <nav class={props.class}>
            <For each={props.tabs}>
                {(tab) => (
                    <Link
                        href={tab.href}
                        class={`focusable flex shrink-0 items-center gap-2 rounded-full px-4 py-1.5 text-sm font-medium ${
                            tab.current ? 'bg-[#e6e9ef] text-ink' : 'bg-white/5 text-soft'
                        }`}
                        data-nav
                        aria-current={tab.current ? 'page' : undefined}
                    >
                        <Show when={tab.icon}>{(icon) => <Icon name={icon()} size={20} />}</Show>
                        {tab.label}
                    </Link>
                )}
            </For>
        </nav>
    );
}

const iconButton = 'focusable grid h-10 w-10 shrink-0 place-items-center rounded-full text-soft hover:bg-white/10';

/** The page frame: fixed top bar, side drawer, and padded content. */
export default function AppShell(props: {
    title?: string;
    tabs?: Tab[];
    back?: boolean;
    transparent?: boolean;
    children?: JSX.Element;
}) {
    const page = usePage<SharedProps>();
    setApi(page.props.api);
    const [open, setOpen] = createSignal(false);
    const [mediaViews, setViews] = createSignal<BaseItem[]>([]);
    createEffect(on(open, (o) => {
        if (o) void loadViews().then(setViews);
    }));

    onMount(() => {
        const key = (e: KeyboardEvent) => {
            if (e.key === 'Escape') setOpen(false);
        };
        window.addEventListener('keydown', key);
        onCleanup(() => window.removeEventListener('keydown', key));
    });

    return (
        <div class="min-h-screen text-[#e6e9ef]" style={{ background: 'linear-gradient(#1d2433, #0f141d)' }}>
            <header
                class="fixed inset-x-0 top-0 z-40"
                style={{ background: props.transparent ? 'transparent' : 'rgba(16,21,30,.85)' }}
            >
                <div class="flex h-14 items-center gap-2 px-3">
                    <div class="flex items-center gap-1">
                        <Show when={props.back}>
                            <button type="button" class={iconButton} data-nav aria-label="Retour" onClick={() => history.back()}>
                                <Icon name="arrow_back" />
                            </button>
                            <Link href="/web" class={iconButton} data-nav aria-label="Accueil">
                                <Icon name="home" />
                            </Link>
                        </Show>
                        <button type="button" class={iconButton} data-nav aria-label="Menu" onClick={() => setOpen(true)}>
                            <Icon name="menu" />
                        </button>
                        <Show
                            when={props.title}
                            fallback={
                                <Link href="/web" class="focusable ml-2 rounded" data-nav aria-label="Accueil">
                                    <img src={banner} alt="larafin" class="h-7 w-auto" />
                                </Link>
                            }
                        >
                            <h1 class="ml-2 truncate text-lg font-semibold">{props.title}</h1>
                        </Show>
                    </div>
                    <Tabs tabs={props.tabs ?? []} class="hidden flex-1 justify-center gap-2 md:flex" />
                    <div class="ml-auto flex items-center gap-1">
                        <Link href="/web/search" class={iconButton} data-nav aria-label="Recherche">
                            <Icon name="search" />
                        </Link>
                        <Link
                            href="/web/preferences"
                            class="focusable grid h-9 w-9 place-items-center rounded-full bg-raised"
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
                        class="scroller flex h-11 items-center justify-center gap-2 overflow-x-auto md:hidden"
                    />
                </Show>
            </header>

            <main class={`px-[max(12px,3.3vw)] pt-[72px] pb-12 ${props.tabs ? 'max-md:pt-[116px]' : ''}`}>{props.children}</main>

            <Show when={open()}>
                <div class="fixed inset-0 z-50 bg-black/50" onClick={() => setOpen(false)} />
                <aside
                    class="fixed inset-y-0 left-0 z-50 flex w-80 max-w-[85vw] flex-col overflow-y-auto bg-panel py-2"
                    onClick={(e) => {
                        if ((e.target as Element).closest('a,button')) setOpen(false);
                    }}
                >
                    <Entry href="/web" icon="home" label="Accueil" />
                    <p class="px-4 pt-4 pb-1 text-sm text-muted">Médias</p>
                    <For each={mediaViews()}>
                        {(view) => (
                            <Entry
                                href={itemHref(view)}
                                icon={VIEW_ICONS[view.CollectionType ?? ''] ?? 'folder'}
                                label={view.Name}
                            />
                        )}
                    </For>
                    <Show when={page.props.is_admin}>
                        <p class="px-4 pt-4 pb-1 text-sm text-muted">Administration</p>
                        <For each={ADMIN}>{([href, label, icon]) => <Entry href={href} icon={icon} label={label} />}</For>
                    </Show>
                    <p class="px-4 pt-4 pb-1 text-sm text-muted">Utilisateur</p>
                    <Entry href="/web/preferences" icon="settings" label="Paramètres" />
                    <button
                        type="button"
                        class={entry}
                        data-nav
                        onClick={() => {
                            forget();
                            router.post('/web/logout');
                        }}
                    >
                        <Icon name="logout" class="text-muted" />
                        Se déconnecter
                    </button>
                </aside>
            </Show>
        </div>
    );
}
