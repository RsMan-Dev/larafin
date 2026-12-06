import { Match, Switch, onCleanup, onMount } from 'solid-js';
import AppShell from '../components/templates/AppShell';
import Channels from '../components/organisms/LiveTv/Channels';
import Guide from '../components/organisms/LiveTv/Guide';
import Programs from '../components/organisms/LiveTv/Programs';
import Recordings from '../components/organisms/LiveTv/Recordings';
import { Schedule, SeriesRules } from '../components/organisms/LiveTv/Timers';
import { installNav } from '../input/nav';

const TABS: [string, string, string][] = [
    ['programs', 'Programmes', 'live_tv'],
    ['guide', 'Guide', 'grid_view'],
    ['channels', 'Chaînes', 'tv'],
    ['recordings', 'Enregistrements', 'video_library'],
    ['schedule', 'Planning', 'schedule'],
    ['series', 'Séries', 'repeat'],
];

export default function LiveTv(props: { tab: string }) {
    onMount(() => onCleanup(installNav()));
    return (
        <AppShell
            title="TV en direct"
            tabs={TABS.map(([tab, label, icon]) => ({ label, icon, href: `/web/livetv/${tab}`, current: props.tab === tab }))}
        >
            <Switch>
                <Match when={props.tab === 'programs'}><Programs /></Match>
                <Match when={props.tab === 'guide'}><Guide /></Match>
                <Match when={props.tab === 'channels'}><Channels /></Match>
                <Match when={props.tab === 'recordings'}><Recordings /></Match>
                <Match when={props.tab === 'schedule'}><Schedule /></Match>
                <Match when={props.tab === 'series'}><SeriesRules /></Match>
            </Switch>
        </AppShell>
    );
}
