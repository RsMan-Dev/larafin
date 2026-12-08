import { Link } from '../../lib/inertia';
import { For, createSignal, onCleanup, onMount } from 'solid-js';
import type { JSX } from 'solid-js';
import { installNav } from '../../input/nav';
import { t } from '../../lib/i18n';
import AppShell from './AppShell';
import Icon from '../atoms/Icon';

const LINKS = () =>
    [
        ['dashboard', '/web/admin', t('adminui.layout.links.dashboard'), 'dashboard'],
        ['general', '/web/admin/general', t('adminui.layout.links.general'), 'settings'],
        ['users', '/web/admin/users', t('adminui.layout.links.users'), 'group'],
        ['libraries', '/web/admin/libraries', t('adminui.layout.links.libraries'), 'video_library'],
        ['playback', '/web/admin/playback', t('adminui.layout.links.playback'), 'play_circle'],
        ['devices', '/web/admin/devices', t('adminui.layout.links.devices'), 'devices'],
        ['activity', '/web/admin/activity', t('adminui.layout.links.activity'), 'history'],
        ['networking', '/web/admin/networking', t('adminui.layout.links.networking'), 'lan'],
        ['keys', '/web/admin/keys', t('adminui.layout.links.keys'), 'key'],
        ['tasks', '/web/admin/tasks', t('adminui.layout.links.tasks'), 'schedule'],
        ['extensions', '/web/admin/extensions', t('adminui.layout.links.extensions'), 'extension'],
        ['livetv', '/web/admin/livetv', t('adminui.layout.links.livetv'), 'live_tv'],
        ['livetv-dvr', '/web/admin/livetv-dvr', t('adminui.layout.links.livetvDvr'), 'fiber_manual_record'],
        ['logs', '/web/admin/logs', t('adminui.layout.links.logs'), 'article'],
        ['backups', '/web/admin/backups', t('adminui.layout.links.backups'), 'backup'],
        ['metadata', '/web/admin/metadata', t('adminui.layout.links.metadata'), 'edit_note'],
    ] as const;

/** Admin frame: fixed sidebar on desktop, drawer on mobile, page content beside it. */
export default function AdminLayout(props: { section: string; title: string; children: JSX.Element }) {
    const [open, setOpen] = createSignal(false);
    onMount(() => onCleanup(installNav()));

    return (
        <AppShell title={props.title}>
            {open() && (
                <button type="button" tabindex="-1" aria-hidden="true" class="bare fixed inset-x-0 top-14 bottom-0 z-30 bg-black/50 md:hidden" onClick={() => setOpen(false)} />
            )}
            <nav
                aria-label={t('adminui.layout.nav')}
                class={`fixed top-14 bottom-0 left-0 z-40 w-60 max-w-[85vw] flex-col space-y-1 overflow-y-auto bg-panel p-2 md:flex ${open() ? 'flex' : 'hidden'}`}
                onClick={(e) => {
                    if ((e.target as Element).closest('a')) setOpen(false);
                }}
            >
                <For each={LINKS()}>
                    {([key, href, label, icon]) => (
                        <Link
                            href={href}
                            class="nav-link flex items-center"
                            data-nav
                            aria-current={props.section === key ? 'page' : undefined}
                        >
                            <Icon name={icon} class="mr-4 text-muted" />
                            {label}
                        </Link>
                    )}
                </For>
            </nav>
            <div class="md:ml-60">
                <button
                    type="button"
                    class="mb-4 md:hidden"
                    data-nav
                    aria-expanded={open()}
                    onClick={() => setOpen(!open())}
                >
                    <Icon name="menu" size={20} class="mr-2" />
                    {t('adminui.layout.sections')}
                </button>
                <h1 class="mb-6 text-2xl font-light">{props.title}</h1>
                {props.children}
            </div>
        </AppShell>
    );
}
