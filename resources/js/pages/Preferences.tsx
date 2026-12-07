import { usePage } from '../lib/inertia';
import { Show } from 'solid-js';
import { Dynamic } from 'solid-js/web';
import AppShell from '../components/templates/AppShell';
import Controls from '../components/organisms/Preferences/Controls';
import Display from '../components/organisms/Preferences/Display';
import HomeSections from '../components/organisms/Preferences/HomeSections';
import Menu from '../components/organisms/Preferences/Menu';
import Playback from '../components/organisms/Preferences/Playback';
import Profile from '../components/organisms/Preferences/Profile';
import QuickConnect from '../components/organisms/Preferences/QuickConnect';
import Subtitles from '../components/organisms/Preferences/Subtitles';
import type { SharedProps } from '../types';
import Slot from '../extensions/Slot';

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
            <Show when={!props.section}>
                <Slot name="settings.sections" class="mx-auto block max-w-2xl px-4" />
            </Show>
        </AppShell>
    );
}
