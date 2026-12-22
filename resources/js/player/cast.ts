import { System_publicInfo } from '../api/apis/System';
import { Users_me } from '../api/apis/Users';
import { authToken, userId } from '../lib/api';
import { localPref } from '../lib/prefs';
import { CastLink, castBody, type CastApi, type CastFrame, type CastSessionLike } from './castLink';
import { adapt, castPlatform, resolveCastSdk, type CastHost } from './castSdk';
import type { CastProtocol } from './protocols';

/*
 * Google Cast through the same Web Sender SDK jellyfin-web loads (chrome.cast, the legacy API).
 * The receiver app id is the user's `CastReceiverId` (stable or unstable), as in jellyfin-web's chromecastPlayer.
 * Ids and message shapes: jellyfin/jellyfin-web src/plugins/chromecastPlayer/plugin.js and jellyfin/jellyfin-chromecast
 * src/components/maincontroller.ts; the defaults are Jellyfin.Server/Migrations/Routines/20250420160000_AddDefaultCastReceivers.cs.
 * In the Jellyfin Android app the same URL is answered by the app's chrome.cast shim (see castSdk.ts).
 */

const DEFAULT_RECEIVER = 'F007D354';

function loadScript(url: string): Promise<void> {
    return new Promise((ok, err) => {
        const script = document.createElement('script');
        script.src = url;
        script.async = true;
        script.onload = () => ok();
        script.onerror = () => err(new Error(`failed to load ${url}`));
        document.head.appendChild(script);
    });
}

/** Resolves the SDK as an adapter, or `null` where this page cannot cast. Loads the script only on first call. */
let sdk: Promise<CastApi | null> | undefined;
function loadSdk(): Promise<CastApi | null> {
    sdk ??= resolveCastSdk(window, loadScript).then((cc) => (cc?.initialize ? adapt(cc) : null));
    return sdk;
}

let receiverId: Promise<string> | undefined;
/** The receiver app the user picked in their settings (`CastReceiverId`); the stable one when unset. */
const receiver = () =>
    (receiverId ??= Users_me()
        .then((user) => user.Configuration?.CastReceiverId || DEFAULT_RECEIVER)
        .catch(() => DEFAULT_RECEIVER));

let serverInfo: ReturnType<typeof System_publicInfo> | undefined;
/** Where the TV fetches media from. `localhost` is unreachable from a TV, so the LAN address is used then. */
async function context() {
    serverInfo ??= System_publicInfo();
    const info = await serverInfo;
    const local = /^(localhost|127\.|\[::1\])/.test(location.hostname);
    return {
        userId: userId(),
        deviceId: 'larafin-web',
        accessToken: authToken(),
        // larafin's public info may omit LocalAddress; the origin is the best address left.
        serverAddress: (local && info.LocalAddress) || location.origin,
        serverId: info.Id,
        serverVersion: info.Version,
    };
}

type FrameListener = (f: CastFrame) => void;
const frameListeners = new Set<FrameListener>();
let link: CastLink | undefined;
// Whether the SDK lists a receiver, and the protocol's listeners (adopt, lost, availability).
let receiverListed = false;
const changeListeners = new Set<() => void>();
const changed = () => changeListeners.forEach((l) => l());

/** Hands the receiver's frames to the app (player/target.ts). Ends and changes come through `googleCast.onChange`. */
export function onCast(listener: FrameListener): () => void {
    frameListeners.add(listener);
    return () => frameListeners.delete(listener);
}

function adopt(session: CastSessionLike) {
    link?.lost();
    const next = new CastLink(session);
    link = next;
    next.onFrame((f) => frameListeners.forEach((l) => l(f)));
    next.onEnd(() => {
        if (link === next) link = undefined;
        changed();
    });
    changed();
    return next;
}

// Loads and initialises once per page, on the first call (preloadCast or connect), never before.
let ready: Promise<CastApi | null> | undefined;
function ensure(): Promise<CastApi | null> {
    ready ??= loadSdk()
        .then(async (api) => {
            if (!api) return null;
            await api.initialize(await receiver(), {
                // Joins a session the SDK already holds (a page reload while cast was on).
                session: (s) => void adopt(s),
                // The receiver list changed: it emptied while connected means the TV went away.
                receivers: (available) => {
                    receiverListed = available;
                    if (!available) link?.lost();
                    changed();
                },
            });
            return api;
        })
        .catch(() => null);
    return ready;
}

/** Loads the Cast sender now, where the browser can cast, so receivers are listed by the time a button shows. */
export function preloadCast(): Promise<void> {
    if (!googleCastSupported()) return Promise.resolve();
    return ensure().then(() => undefined);
}

const googleCastSupported = (): boolean =>
    castPlatform((typeof window === 'undefined' ? {} : window) as CastHost);

/**
 * Google Cast as a player protocol: the chooser opens on connect, the receiver's app is stopped on disconnect,
 * and the connection ends (and onChange fires) when the TV ends the session or its link goes silent.
 */
export const googleCast: CastProtocol = {
    id: 'googlecast',
    supported: googleCastSupported,
    available: () => googleCastSupported() && receiverListed,
    connected: () => link !== undefined,
    name: () => link?.name,
    async connect() {
        const api = await ensure();
        if (!api) throw new Error('google cast unavailable');
        adopt(await api.requestSession());
    },
    disconnect: () => link?.stop(),
    onChange(cb) {
        changeListeners.add(cb);
        return () => changeListeners.delete(cb);
    },
};

/** Sends a Jellyfin play or remote command to the connected receiver; a no-op without a cast. */
export async function castSend(command: string, options: Record<string, unknown> = {}): Promise<void> {
    if (!link?.active) return;
    // The display prefs load on the first send (prefs.ts reaches the UI's i18n, which this module keeps out of its import graph).
    const { customPrefs } = await import('./prefs');
    const body = {
        ...castBody(command, options, {
            bitrate: localPref('maxChromecastBitrate'),
            display: await customPrefs(),
            burnIn: localPref('subtitleBurnIn'),
        }),
        receiverName: link.name,
        ...(await context()),
    };
    link.send(body);
}

/** Sets the TV's volume (0–1) through the SDK. */
export function castVolume(level: number): void {
    link?.setVolume(level);
}

/** Stops the receiver app on the TV. */
export function castStop(): void {
    link?.stop();
}
