import { onCleanup, onMount, type Component } from 'solid-js';
import { Dynamic } from 'solid-js/web';
import AppShell from '../components/templates/AppShell';
import Channels from '../components/organisms/LiveTv/Channels';
import Guide from '../components/organisms/LiveTv/Guide';
import Programs from '../components/organisms/LiveTv/Programs';
import Recordings from '../components/organisms/LiveTv/Recordings';
import { Schedule, SeriesRules } from '../components/organisms/LiveTv/Timers';
import { installNav } from '../input/nav';

const TABS: [string, string, string, Component][] = [
    ['programs', 'Programmes', 'live_tv', Programs],
    ['guide', 'Guide', 'grid_view', Guide],
    ['channels', 'Chaînes', 'tv', Channels],
    ['recordings', 'Enregistrements', 'video_library', Recordings],
    ['schedule', 'Planning', 'schedule', Schedule],
    ['series', 'Séries', 'repeat', SeriesRules],
];

export default function LiveTv(props: { tab: string }) {
    onMount(() => onCleanup(installNav()));
    return (
        <AppShell
            title="TV en direct"
            tabs={TABS.map(([tab, label, icon]) => ({ label, icon, href: `/web/livetv/${tab}`, current: props.tab === tab }))}
        >
            <Dynamic component={TABS.find((t) => t[0] === props.tab)?.[3]} />
        </AppShell>
    );
}
