import { createSignal } from 'solid-js';
import { api, userId } from '../../../lib/api';
import { Recordings_cancelSeriesTimer, Recordings_cancelTimer } from '../../../api/apis/Recordings';
import type { BaseItem } from '../../../types';
import { player } from '../../../player/controller';

export type Program = BaseItem & {
    ChannelId: string;
    StartDate: string;
    EndDate: string;
    EpisodeTitle?: string;
    IsMovie?: boolean;
    IsSeries?: boolean;
    IsLive?: boolean;
    IsPremiere?: boolean;
    IsRepeat?: boolean;
};
export type Channel = BaseItem & { ChannelNumber?: string; CurrentProgram?: Program };
export type Timer = {
    Id: string;
    Name: string;
    ChannelId: string;
    ChannelName?: string;
    ProgramId?: string;
    SeriesTimerId?: string;
    StartDate: string;
    EndDate: string;
    Status: string;
    PrePaddingSeconds: number;
    PostPaddingSeconds: number;
    ProgramInfo?: Program;
};
export type SeriesTimer = {
    Id: string;
    Name: string;
    ChannelId?: string;
    ChannelName?: string;
    RecordAnyChannel: boolean;
    RecordAnyTime: boolean;
    RecordNewOnly: boolean;
    SkipEpisodesInLibrary: boolean;
    Days: string[];
    PrePaddingSeconds: number;
    PostPaddingSeconds: number;
    KeepUpTo: number;
    KeepUntil: string;
    StartDate?: string;
    ProgramId?: string;
};

export const list = <T>(path: string, query: Record<string, string | number | boolean> = {}) =>
    api<{ Items: T[] }>(path, { query: { UserId: userId(), ...query } }).then((r) => r.Items, () => [] as T[]);

/** Programmes of the guide: the GET filters in Jellyfin's names, with the finished ones left out unless asked. */
export const programs = (query: Record<string, string | number | boolean>) =>
    list<Program>('/LiveTv/Programs', { ImageTypeLimit: 1, EnableImageTypes: 'Primary', ...query });

let channelList: Promise<Channel[]> | undefined;
/** The channels by number then name, fetched once per page load. */
export const channels = () =>
    (channelList ??= list<Channel>('/LiveTv/Channels', { SortBy: 'SortName', AddCurrentProgram: false, ImageTypeLimit: 1, EnableImageTypes: 'Primary' }));

const [timers, setTimers] = createSignal<Timer[]>([]);
const [seriesTimers, setSeriesTimers] = createSignal<SeriesTimer[]>([]);
export { timers, seriesTimers };

/** Reloads the booked timers; the programme lists do not say which programmes are booked. */
export const refresh = () =>
    Promise.all([list<Timer>('/LiveTv/Timers'), list<SeriesTimer>('/LiveTv/SeriesTimers')]).then(([t, s]) => {
        setTimers(t);
        setSeriesTimers(s);
    });

export const timerOf = (program: { Id: string }) => timers().find((t) => t.ProgramId === program.Id);

export const watch = (channelId: string) => player.play([channelId]);

export const cancelTimer = (id: string) => Recordings_cancelTimer({ path: { id } }).then(refresh);
export const cancelSeriesTimer = (id: string) => Recordings_cancelSeriesTimer({ path: { id } }).then(refresh);

export const defaults = (programId?: string) =>
    api<SeriesTimer & { ChannelId?: string; StartDate?: string; EndDate?: string }>('/LiveTv/Timers/Defaults', { query: { programId } });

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
