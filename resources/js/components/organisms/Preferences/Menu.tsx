import { Link, router } from '../../../lib/inertia';
import { For, Show } from 'solid-js';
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
                <Show when={props.isAdmin}>
                    <li>
                        <Link href="/web/admin" class="menu-item" data-nav>
                            <Icon name="dashboard" class="mr-4 text-muted" />
                            Tableau de bord
                        </Link>
                    </li>
                </Show>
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
