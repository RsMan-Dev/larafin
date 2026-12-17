import { usePage } from '../lib/inertia';
import { t } from '../lib/i18n';
import { Show } from 'solid-js';
import { Dynamic } from 'solid-js/web';
import AppShell from '../components/templates/AppShell';
import Menu from '../components/organisms/Preferences/Menu';
import { SECTION_PAGES as PAGES } from '../components/organisms/Preferences/sections';
import type { SharedProps } from '../types';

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
        </AppShell>
    );
}
