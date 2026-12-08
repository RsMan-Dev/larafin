import { onCleanup, onMount, type Component } from 'solid-js';
import { Dynamic } from 'solid-js/web';
import AppShell from '../components/templates/AppShell';
import Channels from '../components/organisms/LiveTv/Channels';
import Guide from '../components/organisms/LiveTv/Guide';
import Programs from '../components/organisms/LiveTv/Programs';
import Recordings from '../components/organisms/LiveTv/Recordings';
import { Schedule, SeriesRules } from '../components/organisms/LiveTv/Timers';
import { installNav } from '../input/nav';
import { t } from '../lib/i18n';

const TABS: [string, string, string, Component][] = [
    ['programs', 'library.livetv.programs', 'live_tv', Programs],
    ['guide', 'library.livetv.guide', 'grid_view', Guide],
    ['channels', 'library.livetv.channels', 'tv', Channels],
    ['recordings', 'library.livetv.recordings', 'video_library', Recordings],
    ['schedule', 'library.livetv.schedule', 'schedule', Schedule],
    ['series', 'library.livetv.series', 'repeat', SeriesRules],
];

export default function LiveTv(props: { tab: string }) {
    onMount(() => onCleanup(installNav()));
    return (
        <AppShell
            title={t('library.livetv.title')}
            tabs={TABS.map(([tab, label, icon]) => ({ label: t(label), icon, href: `/web/livetv/${tab}`, current: props.tab === tab }))}
        >
            <Dynamic component={TABS.find((t) => t[0] === props.tab)?.[3]} />
        </AppShell>
    );
}
