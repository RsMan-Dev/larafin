import { createSignal } from 'solid-js';
import { LiveTv_channels, LiveTv_programs } from '../../../api/apis/LiveTv';
import { Recordings_cancelSeriesTimer, Recordings_cancelTimer, Recordings_seriesTimers, Recordings_timerDefaults, Recordings_timers } from '../../../api/apis/Recordings';
import type { Channel, LiveTvProgramsData, Program, SeriesTimer, Timer } from '../../../api/types.gen';
import { player } from '../../../player/controller';
import { listItems } from '../../../lib/items';

export type { Channel, Program, SeriesTimer, Timer };

/** Programmes of the guide: the GET filters in Jellyfin's names, with the finished ones left out unless asked. */
export const programs = (query: NonNullable<LiveTvProgramsData['query']>) =>
    listItems(LiveTv_programs({ query }));

let channelList: Promise<Channel[]> | undefined;
/** The channels by number then name, fetched once per page load. */
export const channels = () =>
    (channelList ??= listItems(LiveTv_channels()));

const [timers, setTimers] = createSignal<Timer[]>([]);
const [seriesTimers, setSeriesTimers] = createSignal<SeriesTimer[]>([]);
export { timers, seriesTimers };

/** Reloads the booked timers; the programme lists do not say which programmes are booked. */
export const refresh = () =>
    Promise.all([listItems(Recordings_timers()), listItems(Recordings_seriesTimers())]).then(([t, s]) => {
        setTimers(t);
        setSeriesTimers(s);
    });

export const timerOf = (program: { Id: string }) => timers().find((t) => t.ProgramId === program.Id);

export const watch = (channelId: string) => player.play([channelId]);

export const cancelTimer = (id: string) => Recordings_cancelTimer({ path: { timerId: id } }).then(refresh);
export const cancelSeriesTimer = (id: string) => Recordings_cancelSeriesTimer({ path: { timerId: id } }).then(refresh);

export const defaults = (programId?: string) => Recordings_timerDefaults({ query: { programId } });

const dayFormat = new Intl.DateTimeFormat('fr-FR', { weekday: 'short', day: 'numeric', month: 'short' });
const timeFormat = new Intl.DateTimeFormat('fr-FR', { hour: '2-digit', minute: '2-digit' });
export const day = (iso: string) => dayFormat.format(new Date(iso));
export const hour = (iso: string) => timeFormat.format(new Date(iso));
/** « lun. 3 déc., 20:00 - 21:00 » */
export const span = (start: string, end: string) => `${day(start)}, ${hour(start)} - ${hour(end)}`;
export const airing = (p: { StartDate: string; EndDate: string }) => {
    const now = Date.now();
    return Date.parse(p.StartDate) <= now && Date.parse(p.EndDate) > now;
};
