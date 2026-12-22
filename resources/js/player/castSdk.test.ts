// @vitest-environment node
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import { SDK_URL, SDK_WAIT_MS, adapt, castPlatform, resolveCastSdk, type CastHost, type ChromeCast } from './castSdk';

/** The app's injected host: a WebView with NativeShell, no `window.chrome` until the Cast script runs. */
const appHost = (supports: boolean | ((f: string) => boolean) = true): CastHost => ({
    NativeShell: { AppHost: { supports: typeof supports === 'function' ? supports : () => supports } },
});

/** Stands in for the app's chrome.cast shim: `isAvailable` turns true after `readyAfter` ms (never when undefined). */
function fakeShim(readyAfter?: number) {
    const calls: unknown[][] = [];
    const configs: Array<{ sessionRequest: unknown; session: unknown; receivers: unknown }> = [];
    const cc: ChromeCast = {
        isAvailable: false,
        initialize: (_config, ok) => (calls.push(['initialize']), ok()),
        requestSession: (ok) => ok({ receiver: { friendlyName: 'Salon TV' } } as never),
        SessionRequest: class {
            constructor(public appId: string) {
                calls.push(['SessionRequest', appId]);
            }
        } as unknown as ChromeCast['SessionRequest'],
        ApiConfig: class {
            constructor(sessionRequest: unknown, session: unknown, receivers: unknown) {
                calls.push(['ApiConfig']);
                configs.push({ sessionRequest, session, receivers });
            }
        } as unknown as ChromeCast['ApiConfig'],
    };
    return {
        cc,
        calls,
        configs,
        /** Simulates the script running: the shim defines window.chrome.cast. */
        install: (host: CastHost) => {
            host.chrome = { cast: cc };
            if (readyAfter !== undefined) setTimeout(() => (cc.isAvailable = true), readyAfter);
        },
    };
}

describe('castPlatform', () => {
    it('is true on Chromium, which has window.chrome', () => {
        expect(castPlatform({ chrome: {} })).toBe(true);
    });

    it('is true in the Jellyfin Android app: NativeShell reports chromecast, with no window.chrome', () => {
        expect(castPlatform(appHost(true))).toBe(true);
    });

    it('asks the AppHost about the chromecast feature', () => {
        const supports = vi.fn(() => true);
        castPlatform(appHost(supports));
        expect(supports).toHaveBeenCalledWith('chromecast');
    });

    it('is false where the app reports no Chromecast (the libre flavour)', () => {
        expect(castPlatform(appHost(false))).toBe(false);
    });

    it('is false in other browsers and in shells without AppHost.supports', () => {
        expect(castPlatform({})).toBe(false);
        expect(castPlatform({ NativeShell: { AppHost: {} } })).toBe(false);
    });
});

describe('resolveCastSdk', () => {
    beforeEach(() => vi.useFakeTimers());
    afterEach(() => vi.useRealTimers());

    it('requests the SDK inside the app even without window.chrome, and offers cast once the shim is available', async () => {
        const host = appHost(true);
        const shim = fakeShim(200);
        const load = vi.fn(async (url: string) => {
            expect(url).toBe(SDK_URL);
            shim.install(host);
        });
        const pending = resolveCastSdk(host, load);
        await vi.advanceTimersByTimeAsync(1000);
        await expect(pending).resolves.toBe(shim.cc);
        expect(load).toHaveBeenCalledTimes(1);
    });

    it('never requests the SDK where the app reports no Chromecast', async () => {
        const load = vi.fn(async () => undefined);
        await expect(resolveCastSdk(appHost(false), load)).resolves.toBeUndefined();
        expect(load).not.toHaveBeenCalled();
    });

    it('never requests the SDK in a browser without a Cast sender', async () => {
        const load = vi.fn(async () => undefined);
        await expect(resolveCastSdk({}, load)).resolves.toBeUndefined();
        expect(load).not.toHaveBeenCalled();
    });

    it('still loads the SDK on desktop Chromium, as before', async () => {
        const host: CastHost = { chrome: {} };
        const shim = fakeShim(0);
        const load = vi.fn(async () => shim.install(host));
        const pending = resolveCastSdk(host, load);
        await vi.advanceTimersByTimeAsync(1000);
        await expect(pending).resolves.toBe(shim.cc);
        expect(load).toHaveBeenCalledWith(SDK_URL);
    });

    it('does not download when chrome.cast is already there, but still waits for it to be available', async () => {
        const shim = fakeShim();
        const host: CastHost = { chrome: { cast: shim.cc } };
        const load = vi.fn(async () => undefined);
        setTimeout(() => (shim.cc.isAvailable = true), 300);
        const pending = resolveCastSdk(host, load);
        await vi.advanceTimersByTimeAsync(1000);
        await expect(pending).resolves.toBe(shim.cc);
        expect(load).not.toHaveBeenCalled();
    });

    it('gives up when the script fails to load', async () => {
        const load = vi.fn(async () => {
            throw new Error('offline');
        });
        await expect(resolveCastSdk(appHost(true), load)).resolves.toBeUndefined();
    });

    it('gives up after SDK_WAIT_MS when the shim never becomes available (native setup failed)', async () => {
        const host = appHost(true);
        const shim = fakeShim(undefined);
        const pending = resolveCastSdk(host, async () => shim.install(host));
        await vi.advanceTimersByTimeAsync(SDK_WAIT_MS + 500);
        await expect(pending).resolves.toBeUndefined();
    });
});

describe('adapt (the chrome.cast shim as the sender sees it)', () => {
    it('builds the config with the receiver app id and forwards session and receiver events', async () => {
        const shim = fakeShim();
        const api = adapt(shim.cc);
        const sessions: unknown[] = [];
        const receivers: boolean[] = [];
        await api.initialize('F007D354', {
            session: (s) => sessions.push(s),
            receivers: (r) => receivers.push(r),
        });
        expect(shim.calls).toEqual([['SessionRequest', 'F007D354'], ['ApiConfig'], ['initialize']]);

        // The shim calls back with the session and with 'available' / 'unavailable' (chrome.cast.ReceiverAvailability).
        const config = shim.configs[0];
        expect(config.sessionRequest).toEqual({ appId: 'F007D354' });
        (config.session as (s: unknown) => void)({ id: 'session' });
        (config.receivers as (r: string) => void)('available');
        (config.receivers as (r: string) => void)('unavailable');
        expect(sessions).toEqual([{ id: 'session' }]);
        expect(receivers).toEqual([true, false]);
    });

    it('rejects initialize when the shim reports an error, so the menu hides cast', async () => {
        const cc: ChromeCast = {
            isAvailable: false,
            initialize: (_c, _ok, err) => err({ code: 'api_not_initialized' }),
            SessionRequest: class {} as unknown as ChromeCast['SessionRequest'],
            ApiConfig: class {} as unknown as ChromeCast['ApiConfig'],
        };
        await expect(
            adapt(cc).initialize('F007D354', { session: () => undefined, receivers: () => undefined }),
        ).rejects.toEqual({
            code: 'api_not_initialized',
        });
    });

    it('resolves requestSession with the shim session', async () => {
        const api = adapt(fakeShim().cc);
        await expect(api.requestSession()).resolves.toEqual({ receiver: { friendlyName: 'Salon TV' } });
    });
});
