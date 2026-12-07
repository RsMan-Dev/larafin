import { createSignal } from 'solid-js';
import { userId } from '../lib/api';
import { Dashboard_sessions } from '../api/apis/Dashboard';
import { Remote_general, Remote_play, Remote_playstate } from '../api/apis/Remote';
import { onSocket } from './bus';
import { sendSocket } from './remote';
import type { PlayRequest } from '../platform/playLink';
import type { Session } from '../api/types.gen';

export type Target = { id: string; name: string; client: string; deviceType?: string; supportedCommands: string[]; userName?: string };

export type { Session };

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
    const all = await Dashboard_sessions({ query: { controllableByUserId: userId() } });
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
    const list = await Dashboard_sessions({ query: { controllableByUserId: userId() } }).catch(() => undefined);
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
    await Remote_play({
        path: { sessionId: t.id },
        query: {
            itemIds: ids.join(','),
            playCommand: opts.command,
            startPositionTicks: opts.startTicks,
            startIndex: opts.startIndex,
            mediaSourceId: opts.mediaSourceId,
            audioStreamIndex: opts.audioStreamIndex,
            subtitleStreamIndex: opts.subtitleStreamIndex,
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
    await Remote_playstate({
        path: { sessionId: t.id, command },
        query: { seekPositionTicks: command === 'Seek' ? seekTicks : undefined },
    }).catch(() => undefined);
}

/** Sends a general command (SetVolume, Mute, SetRepeatMode…) to the target; a `null` target makes it a no-op. */
export async function sendCommand(name: string, args?: Record<string, string | number>): Promise<void> {
    const t = current();
    if (!t) return;
    const Arguments = Object.fromEntries(Object.entries(args ?? {}).map(([k, v]) => [k, String(v)]));
    await Remote_general({ path: { sessionId: t.id }, body: { Name: name, Arguments } }).catch(() => undefined);
}
