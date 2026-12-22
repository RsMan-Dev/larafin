import type { CastApi, CastSessionLike } from './castLink';

/*
 * Loading of the Google Cast sender, free of the DOM so the platform rules can be tested with fakes.
 * Two hosts provide `chrome.cast`: desktop Chromium (the Web Sender SDK from gstatic) and the official Jellyfin
 * Android app, whose WebView answers the same gstatic URL with its own `chrome.cast` shim (chrome.cast.js in
 * jellyfin-android), bridged to the native Cast SDK. The shim sets `chrome.cast.isAvailable` once the native setup is
 * done, so both hosts wait for that flag before the API is used.
 */

export const SDK_URL = 'https://www.gstatic.com/cv/js/sender/v1/cast_sender.js';
export const SDK_WAIT_MS = 5000;
const POLL_MS = 100;

export type ChromeCast = {
    isAvailable?: boolean;
    initialize?: (config: unknown, ok: () => void, err: (e: unknown) => void) => void;
    requestSession?: (ok: (s: never) => void, err: (e: unknown) => void) => void;
    SessionRequest?: new (appId: string) => unknown;
    ApiConfig?: new (request: unknown, session: (s: never) => void, receivers: (r: string) => void) => unknown;
};

/** The part of `window` this module reads. */
export type CastHost = {
    chrome?: { cast?: ChromeCast };
    NativeShell?: { AppHost?: { supports?(feature: string): boolean } };
};

/**
 * Whether this page should load the Cast sender at all. Chromium has `window.chrome`; the Jellyfin Android app
 * has none before the script runs, but its AppHost reports Chromecast (the libre flavour reports false).
 */
export function castPlatform(host: CastHost): boolean {
    return 'chrome' in host || host.NativeShell?.AppHost?.supports?.('chromecast') === true;
}

/** Resolves with `chrome.cast` once `isAvailable` is set, or `undefined` when it never is within `waitMs`. */
export function waitForCast(read: () => ChromeCast | undefined, waitMs = SDK_WAIT_MS): Promise<ChromeCast | undefined> {
    return new Promise((resolve) => {
        const started = Date.now();
        const check = () => {
            const cc = read();
            if (cc?.isAvailable) return resolve(cc);
            if (Date.now() - started > waitMs) return resolve(undefined);
            setTimeout(check, POLL_MS);
        };
        check();
    });
}

/**
 * Resolves the `chrome.cast` API for this host, or `undefined` where the page cannot cast.
 * `load` fetches the sender script; it runs only when `chrome.cast` is not there yet and the host can cast.
 */
export async function resolveCastSdk(
    host: CastHost,
    load: (url: string) => Promise<void>,
): Promise<ChromeCast | undefined> {
    if (!host.chrome?.cast) {
        // Only hosts with a Cast sender get the script at all: other browsers download nothing.
        if (!castPlatform(host)) return undefined;
        try {
            await load(SDK_URL);
        } catch {
            return undefined;
        }
    }
    return waitForCast(() => host.chrome?.cast);
}

/** Reduces `chrome.cast` to the sender's `CastApi`. */
export function adapt(cc: ChromeCast): CastApi {
    return {
        initialize: async (receiverId, handlers) => {
            // The SDK is initialised once per page, with the receiver the user chose.
            const config = new cc.ApiConfig!(
                new cc.SessionRequest!(receiverId),
                (s) => handlers.session(s as unknown as CastSessionLike),
                (r) => handlers.receivers(r === 'available'),
            );
            await new Promise<void>((ok, err) => cc.initialize!(config, ok, err));
        },
        requestSession: () =>
            new Promise((ok, err) => cc.requestSession!((s) => ok(s as unknown as CastSessionLike), err)),
    };
}
