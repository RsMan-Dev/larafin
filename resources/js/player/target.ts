import { createSignal } from 'solid-js';
import { api, userId } from '../lib/api';
import { onSocket } from './bus';
import { sendSocket } from './remote';
import type { PlayRequest } from '../platform/playLink';

export type Target = { id: string; name: string; client: string; deviceType?: string; supportedCommands: string[]; userName?: string };

export type Session = {
    Id: string;
    DeviceName: string;
    Client: string;
    DeviceId: string;
    UserName?: string;
    SupportsRemoteControl?: boolean;
    Capabilities?: { SupportedCommands: string[] };
    PlayState?: {
        PositionTicks?: number;
        IsPaused?: boolean;
        IsMuted?: boolean;
        VolumeLevel?: number;
        RepeatMode?: string;
        PlaybackOrder?: string;
        AudioStreamIndex?: number;
        SubtitleStreamIndex?: number;
        CanSeek?: boolean;
    };
    NowPlayingItem?: { Id: string; [key: string]: unknown };
    NowPlayingQueue?: { Id: string; PlaylistItemId: string }[];
    PlaylistItemId?: string;
};

export type PlayOpts = {
    command?: 'PlayNow' | 'PlayNext' | 'PlayLast' | 'PlayShuffle' | 'PlayInstantMix';
    startTicks?: number;
    startIndex?: number;
    mediaSourceId?: string;
    audioStreamIndex?: number;
    subtitleStreamIndex?: number;
};

// Module memory only: the Inertia SPA keeps this module from one page to the next.
const [current, setCurrent] = createSignal<Target | null>(null);
const [session, setSession] = createSignal<Session | null>(null);
export const target = current;

// A play link clicked while a session is controlled starts playback there; the page stays.
addEventListener('larafin:play', (e) => {
    const { ids, ticks, tracks } = (e as CustomEvent<PlayRequest>).detail;
    if (!current()) return;
    e.preventDefault();
    void ids.then((list) => sendPlay(list, { startTicks: ticks, ...tracks }));
});
export const remoteSession = session;

let lastFrame = 0;
let timer: ReturnType<typeof setInterval> | undefined;

const toTarget = (s: Session): Target => ({
    id: s.Id,
    name: s.DeviceName,
    client: s.Client,
    userName: s.UserName,
    supportedCommands: s.Capabilities?.SupportedCommands ?? [],
});

/** Sessions of the user that accept remote control, without this web app's own device. */
export async function listTargets(): Promise<Target[]> {
    const all = await api<Session[]>('/Sessions', { query: { ControllableByUserId: userId() } });
    return all.filter((s) => s.DeviceId !== 'larafin-web' && s.SupportsRemoteControl).map(toTarget);
}

function feed(list: Session[]) {
    const cur = current();
    if (!cur) return;
    const s = list.find((x) => x.Id === cur.id);
    if (s) setSession(s);
    else setTarget(null);
}

onSocket('Sessions', (list: Session[]) => {
    lastFrame = Date.now();
    feed(list);
});

async function pollSession() {
    // Frames arrive every few hundred ms while the socket is open; polling only covers a closed socket.
    if (Date.now() - lastFrame < 5000) return;
    const list = await api<Session[]>('/Sessions', { query: { ControllableByUserId: userId() } }).catch(() => undefined);
    if (list) feed(list);
}

/** Chooses the controlled session, or `null` to go back to « Mon appareil ». */
export function setTarget(t: Target | null) {
    clearInterval(timer);
    timer = undefined;
    setCurrent(t);
    setSession(null);
    if (!t) {
        sendSocket('SessionsStop');
        return;
    }
    sendSocket('SessionsStart', '100,800');
    timer = setInterval(pollSession, 5000);
}

/** Starts playback on the target; a `null` target makes it a no-op. */
export async function sendPlay(ids: string[], opts: PlayOpts = {}): Promise<void> {
    const t = current();
    if (!t) return;
    await api(`/Sessions/${t.id}/Playing`, {
        method: 'POST',
        query: {
            ItemIds: ids.join(','),
            PlayCommand: opts.command ?? 'PlayNow',
            StartPositionTicks: opts.startTicks,
            StartIndex: opts.startIndex,
            MediaSourceId: opts.mediaSourceId,
            AudioStreamIndex: opts.audioStreamIndex,
            SubtitleStreamIndex: opts.subtitleStreamIndex,
        },
    }).catch(() => undefined);
}

/** Sends a transport command to the target; a `null` target makes it a no-op. */
export async function sendState(
    command: 'Pause' | 'Unpause' | 'PlayPause' | 'Stop' | 'NextTrack' | 'PreviousTrack' | 'Rewind' | 'FastForward' | 'Seek',
    seekTicks?: number,
): Promise<void> {
    const t = current();
    if (!t) return;
    await api(`/Sessions/${t.id}/Playing/${command}`, {
        method: 'POST',
        query: { SeekPositionTicks: command === 'Seek' ? seekTicks : undefined },
    }).catch(() => undefined);
}

/** Sends a general command (SetVolume, Mute, SetRepeatMode…) to the target; a `null` target makes it a no-op. */
export async function sendCommand(name: string, args?: Record<string, string | number>): Promise<void> {
    const t = current();
    if (!t) return;
    await api(`/Sessions/${t.id}/Command`, { method: 'POST', body: { Name: name, Arguments: args ?? {} } }).catch(() => undefined);
}
