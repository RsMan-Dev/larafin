import { usePage } from '../lib/inertia';
import { t } from '../lib/i18n';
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
    profile: 'prefs.menu.profile',
    display: 'prefs.menu.display',
    home: 'prefs.menu.home',
    playback: 'prefs.menu.playback',
    subtitles: 'prefs.menu.subtitles',
    controls: 'prefs.menu.controls',
    quickconnect: 'prefs.menu.quickConnect',
};

export default function Preferences(props: { section: keyof typeof PAGES | null }) {
    const page = usePage<SharedProps>();
    return (
        <AppShell title={props.section ? t(TITLES[props.section]) : t('common.settings')}>
            <Show when={props.section} fallback={<Menu name={page.props.name} isAdmin={page.props.is_admin} />}>
                {(section) => (
                    <div class="mx-auto max-w-6xl">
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
