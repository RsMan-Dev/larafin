import { api, apiToken } from '../../api';
import { player, type Repeat } from './controller';

type Frame = { MessageType: string; Data: Record<string, unknown> & unknown };
type Handler = (data: any) => void;

const handlers = new Map<string, Handler[]>();
let socket: WebSocket | undefined;
let token = '';

/** Subscribes to one message type of the session socket (SyncPlay, remote commands…); returns the unsubscribe. */
export function onSocket(type: string, fn: Handler) {
    handlers.set(type, [...(handlers.get(type) ?? []), fn]);
    return () => handlers.set(type, (handlers.get(type) ?? []).filter((h) => h !== fn));
}

/** Sends a frame of the socket protocol when it is open. */
export const sendSocket = (type: string, data?: unknown) => socket?.readyState === 1 && socket.send(JSON.stringify({ MessageType: type, Data: data }));

const COMMANDS: Record<string, (d: { SeekPositionTicks?: number }) => void> = {
    Pause: () => player.pause(),
    Unpause: () => player.unpause(),
    PlayPause: () => player.togglePause(),
    Stop: () => player.stop(),
    Seek: (d) => player.seek(d.SeekPositionTicks ?? 0),
    NextTrack: () => player.next(),
    PreviousTrack: () => player.previous(),
    Rewind: () => player.seek(Math.max(0, player.state.positionTicks - 100_000_000)),
    FastForward: () => player.seek(player.state.positionTicks + 300_000_000),
};

onSocket('Playstate', (d) => COMMANDS[d.Command]?.(d));
const REPEAT: Record<string, Repeat> = { RepeatNone: 'none', RepeatAll: 'all', RepeatOne: 'one' };
onSocket('Play', (d: { ItemIds: string[]; StartPositionTicks?: number; StartIndex?: number; PlayCommand?: string }) => {
    if (d.PlayCommand === 'PlayNext') void player.enqueue(d.ItemIds, true);
    else if (d.PlayCommand === 'PlayLast') void player.enqueue(d.ItemIds);
    else void player.play(d.ItemIds, d.StartPositionTicks ?? 0, d.StartIndex ?? 0).then(() => { if (d.PlayCommand === 'PlayShuffle') player.toggleShuffle(); });
});
onSocket('GeneralCommand', (d: { Name: string; Arguments?: Record<string, string> }) => {
    if (d.Name === 'SetVolume') player.setVolume(Number(d.Arguments?.Volume ?? 100) / 100);
    else if (d.Name === 'Mute') player.setMuted(true);
    else if (d.Name === 'Unmute') player.setMuted(false);
    else if (d.Name === 'ToggleMute') player.setMuted(!player.state.muted);
    else if (d.Name === 'SetRepeatMode') player.setRepeat(REPEAT[d.Arguments?.RepeatMode ?? ''] ?? 'none');
    else if (d.Name === 'SetShuffleQueue') player.toggleShuffle();
});
onSocket('ForceKeepAlive', () => sendSocket('KeepAlive'));

/** Opens the session socket once, so other sessions can control this one; call again freely. */
export function connectRemote() {
    token = token || apiToken();
    if (socket || !token) return;
    void api('/Sessions/Capabilities/Full', {
        method: 'POST',
        body: { PlayableMediaTypes: ['Audio', 'Video'], SupportedCommands: ['SetVolume', 'Mute', 'Unmute', 'ToggleMute', 'SetRepeatMode', 'SetShuffleQueue'], SupportsMediaControl: true },
    }).catch(() => undefined);
    const open = () => {
        const ws = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/socket?ApiKey=${token}&deviceId=larafin-web`);
        socket = ws;
        ws.onmessage = (e) => {
            const frame = JSON.parse(String(e.data)) as Frame;
            handlers.get(frame.MessageType)?.forEach((fn) => fn(frame.Data));
        };
        ws.onclose = () => {
            socket = undefined;
            setTimeout(open, 5000);
        };
    };
    open();
}
