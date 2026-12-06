import { usePage } from 'inertia-adapter-solid';
import { Show } from 'solid-js';
import { Dynamic } from 'solid-js/web';
import AppShell from '../components/AppShell';
import Controls from '../components/Preferences/Controls';
import Display from '../components/Preferences/Display';
import HomeSections from '../components/Preferences/HomeSections';
import Menu from '../components/Preferences/Menu';
import Playback from '../components/Preferences/Playback';
import Profile from '../components/Preferences/Profile';
import QuickConnect from '../components/Preferences/QuickConnect';
import Subtitles from '../components/Preferences/Subtitles';
import type { SharedProps } from '../types';

const PAGES = {
    profile: Profile,
    display: Display,
    home: HomeSections,
    playback: Playback,
    subtitles: Subtitles,
    controls: Controls,
    quickconnect: QuickConnect,
};

const TITLES: Record<keyof typeof PAGES, string> = {
    profile: 'Profil',
    display: 'Affichage',
    home: "Écran d'accueil",
    playback: 'Lecture',
    subtitles: 'Sous-titres',
    controls: 'Contrôles',
    quickconnect: 'Connexion rapide',
};

export default function Preferences(props: { section: keyof typeof PAGES | null }) {
    const page = usePage<SharedProps>();
    return (
        <AppShell title={props.section ? TITLES[props.section] : 'Paramètres'}>
            <Show when={props.section} fallback={<Menu name={page.props.name} isAdmin={page.props.is_admin} />}>
                {(section) => (
                    <div class="mx-auto max-w-2xl">
                        <Dynamic component={PAGES[section()]} />
                    </div>
                )}
            </Show>
        </AppShell>
    );
}
