import { Link } from 'inertia-adapter-solid';
import { For, Show, createSignal, onCleanup, onMount } from 'solid-js';
import type { JSX } from 'solid-js';
import { installNav } from '../../nav';
import AppShell from '../AppShell';
import Icon from '../Icon';

const LINKS = [
    ['dashboard', '/web/admin', 'Tableau de bord', 'dashboard'],
    ['general', '/web/admin/general', 'Paramètres généraux', 'settings'],
    ['users', '/web/admin/users', 'Utilisateurs', 'group'],
    ['libraries', '/web/admin/libraries', 'Bibliothèques', 'video_library'],
    ['playback', '/web/admin/playback', 'Lecture', 'play_circle'],
    ['devices', '/web/admin/devices', 'Appareils', 'devices'],
    ['activity', '/web/admin/activity', 'Activité', 'history'],
    ['networking', '/web/admin/networking', 'Réseau', 'lan'],
    ['keys', '/web/admin/keys', "Clés d'API", 'key'],
    ['tasks', '/web/admin/tasks', 'Tâches planifiées', 'schedule'],
    ['livetv', '/web/admin/livetv', 'Live TV', 'live_tv'],
    ['livetv-dvr', '/web/admin/livetv-dvr', 'Enregistrements', 'fiber_manual_record'],
    ['logs', '/web/admin/logs', 'Journaux', 'article'],
    ['backups', '/web/admin/backups', 'Sauvegardes', 'backup'],
    ['metadata', '/web/admin/metadata', 'Gestionnaire de métadonnées', 'edit_note'],
] as const;

/** Admin frame: fixed sidebar on desktop, drawer on mobile, page content beside it. */
export default function AdminLayout(props: { section: string; title: string; children: JSX.Element }) {
    const [open, setOpen] = createSignal(false);
    onMount(() => onCleanup(installNav()));

    return (
        <AppShell title={props.title}>
            <Show when={open()}>
                <div class="fixed inset-x-0 top-14 bottom-0 z-30 bg-black/50 md:hidden" onClick={() => setOpen(false)} />
            </Show>
            <nav
                aria-label="Administration"
                class={`fixed top-14 bottom-0 left-0 z-40 w-60 max-w-[85vw] flex-col space-y-1 overflow-y-auto bg-panel p-2 md:flex ${open() ? 'flex' : 'hidden'}`}
                onClick={(e) => {
                    if ((e.target as Element).closest('a')) setOpen(false);
                }}
            >
                <For each={LINKS}>
                    {([key, href, label, icon]) => (
                        <Link
                            href={href}
                            class={`focusable flex items-center rounded-lg px-4 py-2.5 text-sm ${props.section === key ? 'bg-white/10 text-white' : 'text-soft'}`}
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
                    class="focusable mb-4 flex items-center rounded-full bg-raised px-4 py-2 text-sm md:hidden"
                    data-nav
                    aria-expanded={open()}
                    onClick={() => setOpen(!open())}
                >
                    <Icon name="menu" size={20} class="mr-2" />
                    Sections
                </button>
                <h1 class="mb-6 text-2xl font-light">{props.title}</h1>
                {props.children}
            </div>
        </AppShell>
    );
}
