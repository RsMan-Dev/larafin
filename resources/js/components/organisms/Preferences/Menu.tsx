import { Link, router } from '../../../lib/inertia';
import { createSignal, For } from 'solid-js';
import Icon from '../../atoms/Icon';

const SECTIONS: [string, string, string][] = [
    ['profile', 'Profil', 'person'],
    ['display', 'Affichage', 'desktop_windows'],
    ['home', "Écran d'accueil", 'home'],
    ['playback', 'Lecture', 'play_circle'],
    ['subtitles', 'Sous-titres', 'subtitles'],
    ['controls', 'Contrôles', 'gamepad'],
    ['quickconnect', 'Connexion rapide', 'phonelink_lock'],
];

/** The settings index: one link per section, then the admin dashboard and sign-out. */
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
                            <Link href={`/web/preferences/${section}`} class="menu-item" data-nav>
                                <Icon name={icon} class="mr-4 text-muted" />
                                {label}
                            </Link>
                        </li>
                    )}
                </For>
                {/* the Android app's own settings (video player type...), as jellyfin-web's "Client settings" */}
                {shell()?.openClientSettings && (
                    <li>
                        <button type="button" class="menu-item" data-nav onClick={() => shell()?.openClientSettings?.()}>
                            <Icon name="phone_android" class="mr-4 text-muted" />
                            Paramètres de l'application
                        </button>
                    </li>
                )}
                {props.isAdmin && (
                    <li>
                        <Link href="/web/admin" class="menu-item" data-nav>
                            <Icon name="dashboard" class="mr-4 text-muted" />
                            Tableau de bord
                        </Link>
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
                        Se déconnecter
                    </button>
                </li>
            </ul>
        </nav>
    );
}
