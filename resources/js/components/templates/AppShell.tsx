import { Link, router } from '../../lib/inertia';
import { For, Show, createEffect, createSignal, lazy, on, onMount } from 'solid-js';
import { makeEventListener } from '@solid-primitives/event-listener';
import type { JSX } from 'solid-js';
import Logo from '../atoms/Logo';
import ClientNav, { preloadNav } from '../organisms/ClientNav';
import UserMenu from '../organisms/UserMenu';
// Out of the entry: they render after the first paint.
const Screensaver = lazy(() => import('../organisms/Library/Screensaver'));
import Icon from '../atoms/Icon';
import { t, time } from '../../lib/i18n';
import { isTv } from '../../hooks/appearance';
import { aim } from '../../input/glide';
import { createTimer } from '@solid-primitives/timer';
const SyncPlayButton = lazy(() => import('../organisms/SyncPlay/Menu'));
const AudioBar = lazy(() => import('../organisms/Player/AudioBar'));
const CastMenu = lazy(() => import('../organisms/Player/CastMenu'));

export type Tab = { label: string; href: string; icon?: string; current?: boolean };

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

/** The page frame: a row of side bar and main; the header sits above the scrolling content. `pinned` keeps the side bar in the row from 768px and gives the admin side bar `nav`. */
export default function AppShell(props: {
    title?: string;
    tabs?: Tab[];
    back?: boolean;
    transparent?: boolean;
    pinned?: boolean;
    nav?: JSX.Element;
    actions?: JSX.Element;
    children?: JSX.Element;
}) {
    const [open, setOpen] = createSignal(false);
    let drawer!: HTMLElement;
    // The remote lands in the drawer on its first entry; webOS refuses the focus until the slide-in ends, hence the retry on transitionend.
    const focusDrawer = () => {
        if (!open() || drawer.contains(document.activeElement)) return;
        const first = drawer.querySelector<HTMLElement>('a, button');
        if (isTv()) aim(first);
        first?.focus();
    };
    createEffect(on(open, (o) => o && requestAnimationFrame(focusDrawer)));

    onMount(() => {
        makeEventListener(window, 'keydown', (e) => {
            if (e.key === 'Escape' || (e.key === 'ArrowRight' && isTv())) setOpen(false);
        });
    });

    return (
        <div class={`shell text-soft${props.pinned ? ' shell-pinned' : ''}${open() ? ' shell-open' : ''}`}>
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
                {props.nav ?? <ClientNav opened={() => open() || !!props.pinned} />}
            </aside>
            <main class="shell-main">
                <header class={`relative z-40 flex-none ${props.transparent ? 'fade' : ''}`} style={props.transparent ? { '--fade': 'rgba(0,0,0,.6)' } : { background: 'rgba(var(--c-header),.95)' }}>
                    <div class="flex min-h-20 flex-wrap items-center px-4">
                        <div class="flex items-center space-x-1">
                            {/* Jellyfin's back and home buttons, on every page but home */}
                            {(props.back || isTv() || props.pinned || location.pathname !== '/web') && (
                                <>
                                    <Show when={props.back || location.pathname !== '/web'}>
                                        <button type="button" class="icon mx-1" data-nav aria-label={t('common.back')} onClick={() => router.back()}>
                                            <Icon name="arrow_back" />
                                        </button>
                                    </Show>
                                    <Link href="/web" class="btn icon mx-1" data-nav aria-label={t('app.shell.home')}>
                                        <Icon name="home" />
                                    </Link>
                                </>
                            )}
                            <button type="button" class={`icon mx-1 ${isTv() ? 'hidden' : ''} ${props.pinned ? 'md:hidden' : ''}`} data-nav data-drawer-open aria-label={t('app.shell.menu')} onClick={() => setOpen(true)} onPointerEnter={preloadNav} onFocus={preloadNav}>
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
                            {props.actions ?? (
                                <>
                                    <SyncPlayButton class="btn icon mx-1" />
                                    <Show when={!isTv()}>
                                        <CastMenu />
                                    </Show>
                                    <Link href="/web/search" class="btn icon mx-1" data-nav aria-label={t('app.shell.search')}>
                                        <Icon name="search" />
                                    </Link>
                                </>
                            )}
                            <UserMenu />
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
                <main class="shell-scroll anim-fade page" data-scroller>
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
