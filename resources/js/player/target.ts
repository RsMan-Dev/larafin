import { createSignal } from 'solid-js';
import { userId } from '../lib/api';
import { Dashboard_sessions } from '../api/apis/Dashboard';
import { Items_index } from '../api/apis/Items';
import { Remote_general, Remote_play, Remote_playstate } from '../api/apis/Remote';
import { onSocket } from './bus';
import { sendSocket } from './remote';
import { t } from '../lib/i18n';
import { toast } from '../extensions/host';
import { castCommand, isCastError, type CastFrame } from './castLink';
import { castSend, castStop, castVolume, googleCast, onCast } from './cast';
import { liveSession, ownRemoteSessions } from './sessions';
import type { ProtocolId } from './protocols';
import type { PlayRequest } from '../platform/playLink';
import type { Session } from '../api/types.gen';

type BaseTarget = {
    id: string;
    name: string;
    client: string;
    deviceType?: string;
    supportedCommands: string[];
    userName?: string;
};
/**
 * `session`: a Jellyfin remote-control session, driven through the server.
 * `protocol`: a receiver of a player protocol (player/protocols.ts), driven from this page through its transport.
 */
export type Target = (BaseTarget & { kind?: 'session' }) | (BaseTarget & { kind: 'protocol'; protocol: ProtocolId });

export type { Session };

export type PlayOpts = {
    command?: 'PlayNow' | 'PlayNext' | 'PlayLast' | 'PlayShuffle' | 'PlayInstantMix';
    startTicks?: number;
    startIndex?: number;
    mediaSourceId?: string;
    audioStreamIndex?: number;
    subtitleStreamIndex?: number;
};

/** What a protocol target takes from this page: the Jellyfin play and remote commands over its channel, and its volume. */
type Transport = {
    client: string;
    /** The Jellyfin commands the receiver accepts from this sender (jellyfin-web lists more; these are the ones wired here). */
    commands: string[];
    send(command: string, options?: Record<string, unknown>): Promise<void>;
    volume(level: number): void;
    stop(): void;
};
const transports: Partial<Record<ProtocolId, Transport>> = {
    googlecast: {
        client: 'Google Cast',
        commands: ['Mute', 'Unmute', 'SetVolume', 'SetAudioStreamIndex', 'SetSubtitleStreamIndex'],
        send: castSend,
        volume: castVolume,
        stop: castStop,
    },
};
const transportOf = (t: Target) => (t.kind === 'protocol' ? transports[t.protocol] : undefined);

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
    kind: 'session',
});

/** The Jellyfin sessions of this account that accept remote control, without this web app's own device. */
export async function listTargets(): Promise<Target[]> {
    const all = await Dashboard_sessions({ query: { controllableByUserId: userId() } });
    return ownRemoteSessions(all, userId()).map(toTarget);
}

function feed(list: Session[]) {
    const cur = current();
    if (!cur || cur.kind === 'protocol') return;
    const s = liveSession(list, cur.id);
    if (s) setSession(s);
    else setTarget(null);
}

onSocket('Sessions', (list: Session[]) => {
    lastFrame = Date.now();
    feed(list);
});

// Receiver frames carry the now-playing state in the same shape as a Jellyfin session's, so the player's
// existing views read them through `remoteSession()`.
onCast((f) => {
    if (isCastError(f.type)) return castFailed(f);
    if (!f.data || current()?.kind !== 'protocol') return;
    setSession({
        Id: 'google-cast',
        NowPlayingItem: f.data.NowPlayingItem,
        PlayState: f.data.PlayState,
    } as unknown as Session);
});

// The protocol's connection is the target's: it starts when a receiver is adopted (chosen, or joined after a reload)
// and ends when the receiver ends it or its link goes silent, which leaves protocol mode without sending anything back.
googleCast.onChange(() => {
    const cur = current();
    const on = cur?.kind === 'protocol' && cur.protocol === 'googlecast';
    if (googleCast.connected() && !on) setTarget(protocolTarget('googlecast'));
    else if (!googleCast.connected() && on) setTarget(null);
});

/** Chooses the controlled session or protocol receiver, or `null` to go back to « Mon appareil ». */
export function setTarget(t: Target | null) {
    const prev = current();
    clearInterval(timer);
    timer = undefined;
    setCurrent(t);
    setSession(null);
    if (prev?.kind === 'protocol' && prev.protocol !== (t?.kind === 'protocol' ? t.protocol : undefined))
        transports[prev.protocol]?.stop();
    if (!t || t.kind === 'protocol') {
        if (prev?.kind !== 'protocol') sendSocket('SessionsStop');
        return;
    }
    sendSocket('SessionsStart', '100,800');
    // Frames arrive every few hundred ms while the socket is open; polling only covers a closed socket.
    timer = setInterval(async () => {
        if (Date.now() - lastFrame < 5000) return;
        const list = await Dashboard_sessions({ query: { controllableByUserId: userId() } }).catch(() => undefined);
        if (list) feed(list);
    }, 5000);
}

/** The target of a protocol's connected receiver: the protocol's name for it, and its transport's commands. */
const protocolTarget = (id: ProtocolId): Target => {
    const transport = transports[id];
    return {
        id,
        name: googleCast.name() ?? 'Google Cast',
        client: transport?.client ?? id,
        deviceType: 'cast',
        supportedCommands: transport?.commands ?? [],
        kind: 'protocol',
        protocol: id,
    };
};

/** A receiver error: the playback did not start, so the receiver is idle. The cast session stays up for the next play. */
function castFailed(f: CastFrame) {
    toast(
        f.type === 'playbackerror' ? t('player.cast.playbackError', { code: f.message ?? '' }) : t('player.cast.connectionError'),
        'error',
    );
    if (current()?.kind === 'protocol') setSession(null);
}

/** The item stubs jellyfin-web sends (Id, ServerId, Name, Type, MediaType, IsFolder), read from the server; `Id` alone on failure. */
async function castItems(ids: string[]) {
    const items = await Items_index({ query: { ids: ids.join(',') } }).then(
        // The generated type is a union of item kinds; only these fields are read.
        (r) => r.Items as { Id?: string; ServerId?: string; Name?: string; Type?: string; MediaType?: string; IsFolder?: boolean }[] | undefined,
        () => undefined,
    );
    return items?.length
        ? items.map(({ Id, ServerId, Name, Type, MediaType, IsFolder }) => ({ Id, ServerId, Name, Type, MediaType, IsFolder }))
        : ids.map((Id) => ({ Id }));
}

/** Starts playback on the target; a `null` target makes it a no-op. */
export async function sendPlay(ids: string[], opts: PlayOpts = {}): Promise<void> {
    const t = current();
    if (!t) return;
    if (t.kind === 'protocol') {
        const command = opts.command ?? 'PlayNow';
        // The receiver's Shuffle and InstantMix take the item itself, with its type (what the receiver's getShuffleItems reads).
        const items = ['Shuffle', 'InstantMix'].includes(castCommand(command)) ? await castItems(ids) : ids.map((Id) => ({ Id }));
        await transportOf(t)?.send(command, {
            items,
            startPositionTicks: opts.startTicks,
            startIndex: opts.startIndex,
            mediaSourceId: opts.mediaSourceId,
            audioStreamIndex: opts.audioStreamIndex,
            subtitleStreamIndex: opts.subtitleStreamIndex,
        });
        return;
    }
    await Remote_play({
        path: { sessionId: t.id },
        query: {
            itemIds: ids.join(','),
            playCommand: opts.command ?? 'PlayNow',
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
    command:
        | 'Pause'
        | 'Unpause'
        | 'PlayPause'
        | 'Stop'
        | 'NextTrack'
        | 'PreviousTrack'
        | 'Rewind'
        | 'FastForward'
        | 'Seek',
    seekTicks?: number,
): Promise<void> {
    const t = current();
    if (!t) return;
    if (t.kind === 'protocol') {
        // The receiver takes seconds; Jellyfin's ticks are 10 million per second.
        if (command === 'Seek') return transportOf(t)?.send('Seek', { position: (seekTicks ?? 0) / 10_000_000 });
        if (['Rewind', 'FastForward'].includes(command)) return;
        return transportOf(t)?.send(command);
    }
    await Remote_playstate({
        path: { sessionId: t.id, command },
        query: { seekPositionTicks: command === 'Seek' ? seekTicks : undefined },
    }).catch(() => undefined);
}

/** Sends a general command (SetVolume, Mute, SetRepeatMode…) to the target; a `null` target makes it a no-op. */
export async function sendCommand(name: string, args?: Record<string, string | number>): Promise<void> {
    const t = current();
    if (!t) return;
    if (t.kind === 'protocol') {
        const transport = transportOf(t);
        if (name === 'SetVolume') return transport?.volume(Math.min(100, Math.max(0, Number(args?.Volume ?? 0))) / 100);
        if (name === 'Mute' || name === 'Unmute') return transport?.send(name);
        if (name === 'SetAudioStreamIndex' || name === 'SetSubtitleStreamIndex')
            return transport?.send(name, { index: Number(args?.Index ?? -1) });
        return;
    }
    const Arguments = Object.fromEntries(Object.entries(args ?? {}).map(([k, v]) => [k, String(v)]));
    await Remote_general({ path: { sessionId: t.id }, body: { Name: name, Arguments } }).catch(() => undefined);
}
