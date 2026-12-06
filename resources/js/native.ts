import { router } from 'inertia-adapter-solid';
import { makePersisted } from '@solid-primitives/storage';
import { createSignal } from 'solid-js';
import { api, userId } from './api';
type Remote = typeof import('./components/organisms/Player/target');
let remote: Remote | undefined;

// Bridge to the official Jellyfin Android app, which wraps this page in a WebView and injects window.NativeShell.

type Server = { Id: string; ManualAddress: string; UserId: string; AccessToken: string };
type MediaAction = 'playbackstart' | 'timeupdate' | 'pause' | 'unpause' | 'playbackstop';
type Shell = {
    enableFullscreen?(): void;
    disableFullscreen?(): void;
    openUrl?(url: string): void;
    updateMediaSession?(info: Record<string, unknown>): void;
    hideMediaSession?(): void;
    selectServer?(): void;
    AppHost?: { deviceId?(): string; deviceName?(): string; appName?(): string; appVersion?(): string; exit?(): void };
};
type PlaybackManager = {
    unpause(): void;
    pause(): void;
    playPause(): void;
    previousTrack(): void;
    nextTrack(): void;
    rewind(): void;
    fastForward(): void;
    stop(): void;
    volumeUp(): void;
    volumeDown(): void;
    seekMs(ms: number): void;
    sendCommand(command: { Name: string; Arguments?: { Volume?: number } }): void;
};
type NavigationHelper = { goBack(): void; playbackManager: PlaybackManager };
type EmbyPage = { canGoBack(): boolean; back(): void; goHome(): void };

declare global {
    interface Window {
        NativeShell?: Shell;
        NativeInterface?: unknown;
        NativePlayer?: { isEnabled(): boolean; loadPlayer(options: string, preferences: string): void };
        NavigationHelper?: NavigationHelper;
        Emby?: { Page: EmbyPage };
    }
}

const KEY = 'jellyfin_credentials';
const NOOP = () => undefined;
const IDLE: PlaybackManager = {
    unpause: NOOP,
    pause: NOOP,
    playPause: NOOP,
    previousTrack: NOOP,
    nextTrack: NOOP,
    rewind: NOOP,
    fastForward: NOOP,
    stop: NOOP,
    volumeUp: NOOP,
    volumeDown: NOOP,
    seekMs: NOOP,
    sendCommand: NOOP,
};

const shell = (): Shell => {
    if (!window.NativeShell) throw new Error('not running in the Jellyfin app');
    return window.NativeShell;
};

// The page script runs before the app's injected nativeshell.js is guaranteed to be there, so wait for load once.
const loaded = () =>
    new Promise<void>((resolve) => {
        if (document.readyState === 'complete') resolve();
        else addEventListener('load', () => resolve(), { once: true });
    });

// Desktop shells omit some AppHost methods, so each field falls back to a safe value.
const [deviceId] = makePersisted(createSignal<string>(crypto.randomUUID()), { name: 'larafin_device_id', serialize: String, deserialize: (raw) => raw });

const authorization = (token?: string) => {
    const host = shell().AppHost;
    const fields: Record<string, string> = {
        Client: host?.appName?.() ?? 'Jellyfin Web',
        Device: host?.deviceName?.() ?? 'Browser',
        DeviceId: host?.deviceId?.() ?? deviceId(),
        Version: host?.appVersion?.() ?? '1.0.0',
        ...(token ? { Token: token } : {}),
    };
    return (
        'MediaBrowser ' +
        Object.entries(fields)
            .map(([k, v]) => `${k}="${encodeURIComponent(v)}"`)
            .join(', ')
    );
};

const [creds, setCreds] = makePersisted(createSignal<{ Servers: Server[] } | null>(null), { name: KEY });

const credentials = (): Server | undefined => creds()?.Servers?.[0];

const toMs = (seconds: number) => (Number.isFinite(seconds) ? Math.round(seconds * 1000) : 0);

export const inApp = (): boolean => !!window.NativeShell;

export async function signIn(name: string, password: string): Promise<void> {
    await loaded();
    if (!inApp()) return;
    const res = await fetch('/Users/AuthenticateByName', {
        method: 'POST',
        headers: { 'content-type': 'application/json', authorization: authorization() },
        body: JSON.stringify({ Username: name, Pw: password }),
    });
    if (!res.ok) throw new Error(`AuthenticateByName ${res.status}`);
    const body = await res.json();
    const server = {
        Id: body.ServerId,
        ManualAddress: location.origin,
        UserId: body.User.Id,
        AccessToken: body.AccessToken,
    };
    setCreds({ Servers: [server] });
    await announce();
}

export async function announce(): Promise<void> {
    await loaded();
    const server = credentials();
    if (!inApp() || !server) return;
    await fetch('/Sessions/Capabilities/Full', {
        method: 'POST',
        headers: { 'content-type': 'application/json', authorization: authorization(server.AccessToken) },
        body: JSON.stringify({
            PlayableMediaTypes: ['Video', 'Audio'],
            SupportedCommands: ['SetVolume'],
            SupportsMediaControl: true,
        }),
    });
}

export const forget = (): void => void setCreds(null);

type Tracks = { audioStreamIndex?: number; subtitleStreamIndex?: number };
const TRACKS = 'larafin_tracks';
const QUEUE = 'larafin_queue';

/** The item after `id` in the queue "Play all" started, if `id` is in it. */
export const queuedAfter = (id: string): string | null => {
    const queue = JSON.parse(sessionStorage.getItem(QUEUE) ?? '[]') as string[];
    // The player's item id is hyphenated, the API's are not.
    const at = queue.indexOf(id.replace(/-/g, ''));
    return at < 0 ? null : (queue[at + 1] ?? null);
};
/** The item before `id` in that queue. */
export const queuedBefore = (id: string): string | null => {
    const queue = JSON.parse(sessionStorage.getItem(QUEUE) ?? '[]') as string[];
    const at = queue.indexOf(id.replace(/-/g, ''));
    return at > 0 ? queue[at - 1] : null;
};
// The item page's pickers; the empty "none" subtitle option is -1, as in jellyfin-web.
const picked = (id: string, name: string) => {
    const value = document.querySelector<HTMLSelectElement>(`select[name=${name}][data-item="${id}"]`)?.value;
    return value === undefined ? undefined : value === '' ? -1 : Number(value);
};

/** The tracks picked on the item page before opening the player, read once. */
export const pickedTracks = (id: string): Tracks | null => {
    const saved = JSON.parse(sessionStorage.getItem(TRACKS) ?? 'null') as (Tracks & { id: string }) | null;
    sessionStorage.removeItem(TRACKS);
    return saved?.id === id ? saved : null;
};

// The app plays video in ExoPlayer, as jellyfin-web's ExoPlayerPlugin does: its WebView refuses play() a few seconds after the click.
const onPlayLink = (e: MouseEvent) => {
    const link = e.target instanceof Element ? e.target.closest<HTMLAnchorElement>('a[href$="/play"]') : null;
    if (!link) return;
    // photos and books open in the WebView, not in ExoPlayer
    if (link.dataset.media === 'Photo' || link.dataset.media === 'Book') return;
    const id = link.pathname.split('/').at(-2) ?? '';
    const tracks = {
        audioStreamIndex: picked(id, 'AudioStreamIndex'),
        subtitleStreamIndex: picked(id, 'SubtitleStreamIndex'),
    };
    sessionStorage.setItem(TRACKS, JSON.stringify({ id, ...tracks }));
    const queue = link.dataset.queue?.split(',') ?? [];
    if (queue.length) sessionStorage.setItem(QUEUE, JSON.stringify(queue));
    else sessionStorage.removeItem(QUEUE);
    // Like Jellyfin's "play all": the whole query, up to 300 items; the page shown stands in until it answers.
    const query = link.dataset.queueQuery;
    const whole = query
        ? api<{ Items: { Id: string }[] }>(`/Users/${userId()}/Items`, { query: JSON.parse(query) }).then(
              (r) => (sessionStorage.setItem(QUEUE, JSON.stringify(r.Items.map((i) => i.Id))), r.Items.map((i) => i.Id)),
              () => queue,
          )
        : Promise.resolve(queue);
    // A controlled session is selected: the click starts playback there and the page stays.
    const r = remote;
    if (r?.target()) {
        e.preventDefault();
        e.stopPropagation();
        void whole.then((ids) => r.sendPlay(ids.length ? ids : [id], { startTicks: Number(link.dataset.ticks ?? 0), ...tracks }));
        return;
    }
    if (!window.NativePlayer?.isEnabled()) return;
    e.preventDefault();
    e.stopPropagation();
    void whole.then((ids) => {
        const options = { ids: ids.length ? ids : [id], startPositionTicks: Number(link.dataset.ticks ?? 0), ...tracks };
        window.NativePlayer?.loadPlayer(
            JSON.stringify(options),
            JSON.stringify({ maxStreamingBitrateLocal: 120e6, maxStreamingBitrateRemote: 120e6 }),
        );
    });
};

export function installNavigation(): void {
    document.addEventListener('click', onPlayLink, true);
    // Remote keys, gamepad and media keys wait for their chunks: none acts before the first page is up.
    void import('./keys').then((m) => m.installKeys());
    void import('./mediaSession').then((m) => m.installMediaSession());
    void import('./gamepad').then((m) => m.installGamepad());
    void import('./components/organisms/Player/target').then((m) => (remote = m));
    const goBack = () => (history.length > 1 ? history.back() : window.NativeShell?.AppHost?.exit?.());
    window.NavigationHelper = { goBack, playbackManager: IDLE };
    window.Emby = { Page: { canGoBack: () => history.length > 1, back: goBack, goHome: () => router.visit('/web') } };
    // webOS remote Back key
    addEventListener('keydown', (e) => e.keyCode === 461 && goBack());
}

// Returns the cleanup that restores the idle playback manager and leaves fullscreen.
export function bindPlayer(video: HTMLVideoElement, item: { Id: string; Name: string }): () => void {
    const app = window.NativeShell;
    const nav = window.NavigationHelper;
    const send = (action: MediaAction) =>
        app?.updateMediaSession?.({
            action,
            itemId: item.Id,
            title: item.Name,
            artist: '',
            album: '',
            imageUrl: '',
            position: toMs(video.currentTime),
            duration: toMs(video.duration),
            canSeek: true,
            isLocalPlayer: true,
            isPaused: video.paused,
        });
    let last = 0;
    const events: Record<string, () => void> = {
        play: () => send('unpause'),
        pause: () => send('pause'),
        timeupdate: () => {
            if (Date.now() - last < 1000) return;
            last = Date.now();
            send('timeupdate');
        },
        ended: () => send('playbackstop'),
    };
    if (nav)
        nav.playbackManager = {
            unpause: () => void video.play(),
            pause: () => video.pause(),
            playPause: () => (video.paused ? void video.play() : video.pause()),
            previousTrack: NOOP,
            nextTrack: NOOP,
            rewind: () => (video.currentTime -= 10),
            fastForward: () => (video.currentTime += 10),
            stop: () => {
                video.pause();
                history.back();
            },
            volumeUp: () => (video.volume = Math.min(1, video.volume + 0.1)),
            volumeDown: () => (video.volume = Math.max(0, video.volume - 0.1)),
            seekMs: (ms) => (video.currentTime = ms / 1000),
            sendCommand: (command) => {
                if (command.Name === 'SetVolume')
                    video.volume = Math.min(1, Math.max(0, (command.Arguments?.Volume ?? 0) / 100));
            },
        };
    for (const [name, fn] of Object.entries(events)) video.addEventListener(name, fn);
    send('playbackstart');
    app?.enableFullscreen?.();
    return () => {
        for (const [name, fn] of Object.entries(events)) video.removeEventListener(name, fn);
        if (nav) nav.playbackManager = IDLE;
        app?.disableFullscreen?.();
        app?.hideMediaSession?.();
    };
}
