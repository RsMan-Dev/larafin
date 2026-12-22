import { router } from '../lib/inertia';
import { makePersisted } from '@solid-primitives/storage';
import { createSignal } from 'solid-js';
import { Users_authenticateByName } from '../api/apis/Users';
import { Remote_fullCapabilities } from '../api/apis/Remote';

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
    openClientSettings?(): void;
    AppHost?: {
        deviceId?(): string;
        deviceName?(): string;
        appName?(): string;
        appVersion?(): string;
        exit?(): void;
        /** Feature names such as 'chromecast'; the Android app answers chromecast from the Cast SDK's availability. */
        supports?(feature: string): boolean;
    };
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
        ExternalPlayer?: { isEnabled(): boolean; initPlayer(options: string): void };
        ExtPlayer?: { notifyTimeUpdate(ms?: number): void; notifyEnded(): void; notifyCanceled(): void };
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
// randomUUID exists only in secure contexts: plain HTTP on the LAN has getRandomValues alone
const deviceSeed = () => crypto.randomUUID?.() ?? Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, '0')).join('');
const [deviceId] = makePersisted(createSignal<string>(deviceSeed()), { name: 'larafin_device_id', serialize: String, deserialize: (raw) => raw });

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
    const body = await Users_authenticateByName({ body: { Username: name, Pw: password }, headers: { Authorization: authorization() } });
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
    await Remote_fullCapabilities({
        headers: { Authorization: authorization(server.AccessToken) },
        body: {
            PlayableMediaTypes: ['Video', 'Audio'],
            SupportedCommands: ['SetVolume'],
            SupportsMediaControl: true,
        },
    });
}

export const forget = (): void => void setCreds(null);

/** Hooks the Android app's back button and home key to the page; loaded only when the app injected its shell. */
export function install(): void {
    const goBack = () => (history.length > 1 ? history.back() : window.NativeShell?.AppHost?.exit?.());
    window.NavigationHelper = { goBack, playbackManager: IDLE };
    window.Emby = { Page: { canGoBack: () => history.length > 1, back: goBack, goHome: () => router.visit('/web') } };
    void announce().catch(() => undefined);
}

// Returns the cleanup that restores the idle playback manager and leaves fullscreen.
export function bindPlayer(video: HTMLVideoElement, item: { Id: string; Name: string }, stop: () => void): () => void {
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
            unpause: () => void video.play().catch(NOOP),
            pause: () => video.pause(),
            playPause: () => (video.paused ? void video.play().catch(NOOP) : video.pause()),
            previousTrack: NOOP,
            nextTrack: NOOP,
            rewind: () => (video.currentTime -= 10),
            fastForward: () => (video.currentTime += 10),
            stop,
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
