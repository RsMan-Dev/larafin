import { Link, router } from '../../../lib/inertia';
import { createSignal, For } from 'solid-js';
import { t } from '../../../lib/i18n';
import Icon from '../../atoms/Icon';
import Slot from '../../../extensions/Slot';
import { SECTION_PAGES } from './sections';

const SECTIONS: [keyof typeof SECTION_PAGES, string, string][] = [
    ['profile', 'prefs.menu.profile', 'person'],
    ['display', 'prefs.menu.display', 'desktop_windows'],
    ['home', 'prefs.menu.home', 'home'],
    ['playback', 'prefs.menu.playback', 'play_circle'],
    ['subtitles', 'prefs.menu.subtitles', 'subtitles'],
    ['controls', 'prefs.menu.controls', 'gamepad'],
    ['quickconnect', 'prefs.menu.quickConnect', 'phonelink_lock'],
];

/** The settings index in Jellyfin's three groups: the user's settings, Administration for admins, then User (server, sign-out). */
export default function Menu(props: { name: string; isAdmin: boolean }) {
    // the app injects its shell after the page script, by the window's load
    const [shell, setShell] = createSignal(window.NativeShell);
    if (document.readyState !== 'complete') addEventListener('load', () => setShell(window.NativeShell), { once: true });
    return (
        <nav class="mx-auto flex max-w-2xl flex-col space-y-1">
            <h2 class="px-4 pb-2 text-xl font-semibold">{props.name}</h2>
            <ul class="flex flex-col space-y-1">
                <For each={SECTIONS}>
                    {([section, label, icon]) => (
                        <li>
                            <Link href={`/web/preferences/${section}`} class="menu-item" data-nav onPointerEnter={() => void SECTION_PAGES[section].preload()} onFocus={() => void SECTION_PAGES[section].preload()}>
                                <Icon name={icon} class="mr-4 text-muted" />
                                {t(label)}
                            </Link>
                        </li>
                    )}
                </For>
                {/* extensions' own settings pages, one `a.menu-item` each */}
                <Slot name="settings.links" />
                {/* the Android app's own settings (video player type...), as jellyfin-web's "Client settings" */}
                {shell()?.openClientSettings && (
                    <li>
                        <button type="button" class="menu-item" data-nav onClick={() => shell()?.openClientSettings?.()}>
                            <Icon name="phone_android" class="mr-4 text-muted" />
                            {t('prefs.menu.appSettings')}
                        </button>
                    </li>
                )}
            </ul>
            {props.isAdmin && (
                <>
                    <h2 class="px-4 pt-6 pb-2 text-xl font-semibold">{t('app.shell.admin')}</h2>
                    <ul class="flex flex-col space-y-1">
                        <li>
                            <Link href="/web/admin" class="menu-item" data-nav>
                                <Icon name="dashboard" class="mr-4 text-muted" />
                                {t('prefs.menu.dashboard')}
                            </Link>
                        </li>
                    </ul>
                </>
            )}
            <h2 class="px-4 pt-6 pb-2 text-xl font-semibold">{t('app.shell.user')}</h2>
            <ul class="flex flex-col space-y-1">
                {/* the apps' server list, as jellyfin-web's "Select server" */}
                {shell()?.selectServer && (
                    <li>
                        <button type="button" class="menu-item" data-nav onClick={() => shell()?.selectServer?.()}>
                            <Icon name="storage" class="mr-4 text-muted" />
                            {t('prefs.menu.selectServer')}
                        </button>
                    </li>
                )}
                <li>
                    <button
                        type="button"
                        class="menu-item"
                        data-nav
                        onClick={() => {
                            if (window.NativeShell) void import('../../../platform/native').then((m) => m.forget());
                            router.post('/web/logout');
                        }}
                    >
                        <Icon name="logout" class="mr-4 text-muted" />
                        {t('prefs.menu.signOut')}
                    </button>
                </li>
            </ul>
        </nav>
    );
}
