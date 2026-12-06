import { Link, router } from 'inertia-adapter-solid';
import { For, Show } from 'solid-js';
import { forget } from '../../native';
import Icon from '../Icon';

const SECTIONS: [string, string, string][] = [
    ['profile', 'Profil', 'person'],
    ['display', 'Affichage', 'desktop_windows'],
    ['home', "Écran d'accueil", 'home'],
    ['playback', 'Lecture', 'play_circle'],
    ['subtitles', 'Sous-titres', 'subtitles'],
    ['controls', 'Contrôles', 'gamepad'],
    ['quickconnect', 'Connexion rapide', 'phonelink_lock'],
];

const row = 'focusable flex items-center rounded-lg px-4 py-3 text-base text-soft';

/** The settings index: one link per section, then the admin dashboard and sign-out. */
export default function Menu(props: { name: string; isAdmin: boolean }) {
    return (
        <nav class="mx-auto flex max-w-2xl flex-col space-y-1">
            <h2 class="px-4 pb-2 text-xl font-semibold">{props.name}</h2>
            <For each={SECTIONS}>
                {([section, label, icon]) => (
                    <Link href={`/web/preferences/${section}`} class={row} data-nav>
                        <Icon name={icon} class="mr-4 text-muted" />
                        {label}
                    </Link>
                )}
            </For>
            <Show when={props.isAdmin}>
                <Link href="/web/admin" class={row} data-nav>
                    <Icon name="dashboard" class="mr-4 text-muted" />
                    Tableau de bord
                </Link>
            </Show>
            <button
                type="button"
                class={row}
                data-nav
                onClick={() => {
                    forget();
                    router.post('/web/logout');
                }}
            >
                <Icon name="logout" class="mr-4 text-muted" />
                Se déconnecter
            </button>
        </nav>
    );
}
