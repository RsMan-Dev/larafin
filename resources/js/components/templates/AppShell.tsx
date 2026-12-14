import { Link, router, usePage } from '../../lib/inertia';
import { For, Show, createEffect, createSignal, lazy, on, onMount } from 'solid-js';
import { makeEventListener } from '@solid-primitives/event-listener';
import { createVisibilityObserver } from '@solid-primitives/intersection-observer';
import type { JSX } from 'solid-js';
import Logo from '../atoms/Logo';
import { Items_userViews } from '../../api/apis/Items';
import type { View } from '../../api/types.gen';
import { itemHref } from '../../lib/items';
import type { SharedProps } from '../../types';
// Out of the entry: they render after the first paint.
const Screensaver = lazy(() => import('../organisms/Library/Screensaver'));
import Icon from '../atoms/Icon';
import Slot from '../../extensions/Slot';
import { t, time } from '../../lib/i18n';
import { isTv } from '../../hooks/appearance';
import { aim } from '../../input/glide';
import { createTimer } from '@solid-primitives/timer';
const SyncPlayButton = lazy(() => import('../organisms/SyncPlay/Menu'));
const AudioBar = lazy(() => import('../organisms/Player/AudioBar'));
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

const ADMIN_GROUPS: [string, [string, string, string][]][] = [
    ['app.shell.adminGroups.server', [
        ['/web/admin', 'adminui.layout.links.dashboard', 'dashboard'],
        ['/web/admin/general', 'adminui.layout.links.general', 'settings'],
        ['/web/admin/users', 'adminui.layout.links.users', 'group'],
        ['/web/admin/libraries', 'adminui.layout.links.libraries', 'video_library'],
        ['/web/admin/metadata', 'adminui.layout.links.metadata', 'edit_note'],
        ['/web/admin/playback', 'adminui.layout.links.playback', 'play_circle'],
    ]],
    ['app.shell.adminGroups.devices', [
        ['/web/admin/devices', 'adminui.layout.links.devices', 'devices'],
        ['/web/admin/activity', 'adminui.layout.links.activity', 'history'],
    ]],
    ['app.shell.adminGroups.livetv', [
        ['/web/admin/livetv', 'adminui.layout.links.livetv', 'live_tv'],
        ['/web/admin/livetv-dvr', 'adminui.layout.links.livetvDvr', 'fiber_manual_record'],
    ]],
    ['app.shell.adminGroups.advanced', [
        ['/web/admin/networking', 'adminui.layout.links.networking', 'lan'],
        ['/web/admin/keys', 'adminui.layout.links.keys', 'key'],
        ['/web/admin/backups', 'adminui.layout.links.backups', 'backup'],
        ['/web/admin/logs', 'adminui.layout.links.logs', 'article'],
        ['/web/admin/tasks', 'adminui.layout.links.tasks', 'schedule'],
    ]],
    ['app.shell.adminGroups.plugins', [
        ['/web/admin/extensions', 'adminui.layout.links.extensions', 'extension'],
    ]],
];

/** The media views, fetched once per session. */
let views: Promise<View[]> | undefined;
const loadViews = () =>
    (views ??= Items_userViews().then(
        (r) => r.Items,
        () => {
            views = undefined;
            return [];
        },
    ));

// `exact` entries tell home tabs apart by their query; the others match their path whatever the tab.
function Entry(props: { href: string; icon: string; label: string; exact?: boolean }) {
    const page = usePage();
    const here = () => (props.exact ? page.url : page.url.split('?')[0]) === props.href;
    return (
        <Link
            href={props.href}
            class="drawer-entry"
            data-nav
            aria-current={here() ? 'page' : undefined}
        >
            <Icon name={props.icon} class="mr-4 text-muted" />
            <span class="truncate">{props.label}</span>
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
                                class="nav-link mx-2 my-1 flex h-10 shrink-0 items-center"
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

/** The page frame: a row of side bar and main; the header floats over the top of the scrolling content. `pinned` keeps the side bar in the row from 768px. */
export default function AppShell(props: {
    title?: string;
    tabs?: Tab[];
    back?: boolean;
    transparent?: boolean;
    pinned?: boolean;
    children?: JSX.Element;
}) {
    const page = usePage<SharedProps>();
    const [open, setOpen] = createSignal(false);
    let drawer!: HTMLElement;
    // The bar is see-through only at the top: scrolled content must not show under its buttons.
    // A sentinel, not a scroll listener: reading scrollY on every scroll forces a layout per frame.
    let top!: HTMLDivElement;
    const atTop = createVisibilityObserver({ initialValue: true })(() => top);
    // The remote lands in the drawer on its first entry; webOS refuses the focus until the slide-in ends, hence the retry on transitionend.
    const focusDrawer = () => {
        if (!open() || drawer.contains(document.activeElement)) return;
        const first = drawer.querySelector<HTMLElement>('a, button');
        if (isTv()) aim(first);
        first?.focus();
    };
    const [mediaViews, setViews] = createSignal<View[]>([]);
    createEffect(on(open, (o) => {
        if (!o) return;
        if (!props.pinned) void loadViews().then(setViews);
        requestAnimationFrame(focusDrawer);
    }));

    onMount(() => {
        makeEventListener(window, 'keydown', (e) => {
            if (e.key === 'Escape' || (e.key === 'ArrowRight' && isTv())) setOpen(false);
        });
    });

    return (
        <div class={`shell text-soft${props.pinned ? ' shell-pinned' : ''}`}>
            <div
                class="shell-veil fixed inset-0 z-50 bg-black/40 transition-opacity duration-[240ms] ease-out"
                classList={{ 'opacity-100': open(), 'pointer-events-none opacity-0': !open() }}
                onClick={() => setOpen(false)}
            />
            {/* Kept mounted so the slide-out plays; visibility (not inert: Chrome 61) keeps its links out of focus once closed. */}
            <aside
                ref={drawer}
                onTransitionEnd={focusDrawer}
                data-drawer
                class={`shell-drawer fixed inset-y-0 left-0 z-50 flex w-80 max-w-[85vw] flex-col overflow-y-auto bg-header/90 p-3 transition-[transform,visibility] duration-[240ms] ease-out ${open() ? 'translate-x-0' : 'invisible -translate-x-full'}`}
                aria-hidden={open() || props.pinned ? undefined : 'true'}
                onClick={(e) => {
                    if ((e.target as Element).closest('a,button')) setOpen(false);
                }}
            >
                <Show when={!props.pinned}>
                    <Entry href="/web" icon="home" label={t('app.shell.home')} exact />
                    <Entry href="/web?tab=favorites" icon="favorite" label={t('app.shell.favorites')} exact />
                    <section>
                        <h2 class="label px-4 pt-4 pb-1">{t('app.shell.media')}</h2>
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
                    <Slot name="nav.links" />
                </Show>
                <Show when={page.props.is_admin}>
                    <Show
                        when={props.pinned}
                        fallback={
                            <section>
                                <h2 class="label px-4 pt-4 pb-1">{t('app.shell.admin')}</h2>
                                <Entry href="/web/admin" icon="dashboard" label={t('adminui.layout.links.dashboard')} exact />
                            </section>
                        }
                    >
                        <For each={ADMIN_GROUPS}>
                            {([title, links]) => (
                                <section>
                                    <h2 class="label px-4 pt-4 pb-1">{t(title)}</h2>
                                    <For each={links}>{([href, label, icon]) => <Entry href={href} icon={icon} label={t(label)} exact={href === '/web/admin'} />}</For>
                                </section>
                            )}
                        </For>
                    </Show>
                </Show>
                <Show when={!props.pinned}>
                    <section>
                        <h2 class="label px-4 pt-4 pb-1">{t('app.shell.user')}</h2>
                        <Entry href="/web/preferences" icon="settings" label={t('common.settings')} />
                        <button
                            type="button"
                            class="menu-item"
                            data-nav
                            onClick={() => {
                                if (window.NativeShell) void import('../../platform/native').then((m) => m.forget());
                                router.post('/web/logout');
                            }}
                        >
                            <Icon name="logout" class="mr-4 text-muted" />
                            {t('app.shell.logout')}
                        </button>
                    </section>
                </Show>
            </aside>
            <main class="shell-main">
                <header
                    class="absolute inset-x-0 top-0 z-40"
                    style={{
                        background: !atTop()
                            ? 'rgba(var(--c-header),.95)'
                            : props.transparent
                              ? 'linear-gradient(180deg, rgba(0,0,0,.6), transparent)'
                              : 'linear-gradient(180deg, rgba(var(--c-header),.95) 30%, rgba(var(--c-header),.5) 55%, transparent 90%)',
                    }}
                >
                    <div class="flex h-20 items-center px-4">
                        <div class="flex items-center space-x-1">
                            {(props.back || isTv() || props.pinned) && (
                                <>
                                    <Show when={props.back}>
                                        <button type="button" class="icon mx-1" data-nav aria-label={t('common.back')} onClick={() => router.back()}>
                                            <Icon name="arrow_back" />
                                        </button>
                                    </Show>
                                    <Link href="/web" class="btn icon mx-1" data-nav aria-label={t('app.shell.home')}>
                                        <Icon name="home" />
                                    </Link>
                                </>
                            )}
                            <button type="button" class={`icon mx-1 ${isTv() ? 'hidden' : ''} ${props.pinned ? 'md:hidden' : ''}`} data-nav data-drawer-open aria-label={t('app.shell.menu')} onClick={() => setOpen(true)}>
                                <Icon name="menu" />
                            </button>
                            <Show
                                when={props.title}
                                fallback={
                                    <Link href="/web" class="focusable ml-2 rounded" data-nav aria-label={t('app.shell.home')}>
                                        <Logo />
                                    </Link>
                                }
                            >
                                <h1 class="ml-2 truncate text-lg font-normal">{props.title}</h1>
                            </Show>
                        </div>
                        <Tabs tabs={props.tabs ?? []} class="hidden flex-1 justify-center space-x-2 md:flex" />
                        <div class="ml-auto flex items-center space-x-1">
                            <SyncPlayButton class="btn icon mx-1" />
                            <Show when={!isTv()}>
                                <CastMenu />
                            </Show>
                            <Link href="/web/search" class="btn icon mx-1" data-nav aria-label={t('app.shell.search')}>
                                <Icon name="search" />
                            </Link>
                            <Link
                                href="/web/preferences"
                                class="focusable mr-4 ml-1 grid h-8 w-8 place-items-center rounded-full border border-line"
                                data-nav
                                aria-label={t('app.shell.preferences')}
                            >
                                <Icon name="person" size={20} />
                            </Link>
                            <Show when={isTv()}>
                                <Clock />
                            </Show>
                        </div>
                    </div>
                    <Show when={props.tabs}>
                        <Tabs
                            tabs={props.tabs ?? []}
                            class="scroller flex h-12 items-center overflow-x-auto md:hidden"
                        />
                    </Show>
                </header>
                <main
                    class={`shell-scroll anim-fade px-[3.3vw] pt-22 pb-12 ${props.tabs ? 'max-md:pt-35' : ''}`}
                    data-scroller
                >
                    <div ref={top} class="pointer-events-none absolute inset-x-0 top-0 h-2" />
                    {props.children}
                </main>
            </main>
            <AudioBar />
            <Screensaver />
        </div>
    );
}

function Clock() {
    const [now, setNow] = createSignal(Date.now());
    createTimer(() => setNow(Date.now()), 10_000, setInterval);
    return <span class="mr-4 text-lg tabular-nums">{time(now())}</span>;
}
