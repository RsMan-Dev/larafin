// @vitest-environment node
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';

// cast.ts reads the receiver's settings and the server's address at first use: both are stubbed here.
vi.mock('../api/apis/System', () => ({ System_publicInfo: () => Promise.resolve({ Id: 'server', Version: '1' }) }));
vi.mock('../api/apis/Users', () => ({ Users_me: () => Promise.resolve({ Configuration: {} }) }));
vi.mock('../lib/api', () => ({ authToken: () => 'token', userId: () => 'user' }));

type Config = { session(s: unknown): void; receivers(r: string): void };

/** A session as the Cast SDK gives it, with the listeners captured so a test can play the TV's part. */
function fakeSession(name = 'Living room') {
    const updates: Array<(alive: boolean) => void> = [];
    const messages: Array<(ns: string, raw: string) => void> = [];
    return {
        receiver: { friendlyName: name },
        addUpdateListener: (fn: (alive: boolean) => void) => updates.push(fn),
        addMessageListener: (_ns: string, fn: (ns: string, raw: string) => void) => messages.push(fn),
        sendMessage: vi.fn((_ns: string, _msg: string, ok: () => void) => ok()),
        setReceiverVolumeLevel: vi.fn(),
        stop: vi.fn((ok: () => void) => ok()),
        endUpdate: (alive: boolean) => updates.forEach((f) => f(alive)),
        frame: (raw: string) => messages.forEach((f) => f('urn:x-cast:com.connectsdk', raw)),
    };
}
type FakeSession = ReturnType<typeof fakeSession>;

/** A `chrome.cast` with the SDK ready; `config` is what the page initialised the SDK with. */
function fakeCast() {
    const cast = {
        isAvailable: true,
        config: undefined as Config | undefined,
        session: fakeSession() as FakeSession,
        rejectNext: false,
        initialize: (config: Config, ok: () => void) => {
            cast.config = config;
            ok();
        },
        requestSession: (ok: (s: unknown) => void, err: (e: unknown) => void) => {
            if (cast.rejectNext) err(new Error('cancelled'));
            else ok(cast.session);
        },
        SessionRequest: class {
            constructor(public appId: string) {}
        },
        ApiConfig: class {
            constructor(
                public request: unknown,
                public session: Config['session'],
                public receivers: Config['receivers'],
            ) {}
        },
    };
    return cast;
}

let cast: ReturnType<typeof fakeCast>;
beforeEach(() => {
    cast = fakeCast();
    vi.stubGlobal('window', { chrome: { cast } });
    vi.resetModules();
});
afterEach(() => {
    vi.unstubAllGlobals();
});

/** Loads cast.ts fresh (its SDK state is per page) and waits for the sender to initialise. */
async function load() {
    const mod = await import('./cast');
    await mod.preloadCast();
    return mod;
}

describe('googleCast: the sender on this page', () => {
    it('is supported only where the page has a Cast sender or the Android app bridge', async () => {
        vi.stubGlobal('window', {});
        const none = await import('./cast');
        expect(none.googleCast.supported()).toBe(false);
        vi.stubGlobal('window', { NativeShell: { AppHost: { supports: (f: string) => f === 'chromecast' } } });
        vi.resetModules();
        const android = await import('./cast');
        expect(android.googleCast.supported()).toBe(true);
    });

    it('loads nothing where it is not supported', async () => {
        vi.stubGlobal('window', {});
        const mod = await import('./cast');
        await mod.preloadCast();
        expect(cast.config).toBeUndefined();
    });
});

describe('googleCast: availability', () => {
    it('is unavailable until the SDK lists a receiver, then follows the receiver list', async () => {
        const { googleCast } = await load();
        const changed = vi.fn();
        googleCast.onChange(changed);
        expect(googleCast.available()).toBe(false);
        cast.config!.receivers('available');
        expect(googleCast.available()).toBe(true);
        expect(changed).toHaveBeenCalledTimes(1);
        cast.config!.receivers('unavailable');
        expect(googleCast.available()).toBe(false);
        expect(changed).toHaveBeenCalledTimes(2);
    });

    it('ends a connection when the receiver list empties (the TV went away)', async () => {
        const { googleCast } = await load();
        cast.config!.receivers('available');
        await googleCast.connect();
        expect(googleCast.connected()).toBe(true);
        cast.config!.receivers('unavailable');
        expect(googleCast.connected()).toBe(false);
    });
});

describe('googleCast: the connection', () => {
    it('connects through the chooser and names the receiver', async () => {
        const { googleCast } = await load();
        const changed = vi.fn();
        googleCast.onChange(changed);
        cast.config!.receivers('available');
        await googleCast.connect();
        expect(googleCast.connected()).toBe(true);
        expect(googleCast.name()).toBe('Living room');
        expect(changed).toHaveBeenCalled();
    });

    it('adopts a session the SDK already holds, as after a page reload', async () => {
        const { googleCast } = await load();
        const changed = vi.fn();
        googleCast.onChange(changed);
        cast.config!.session(cast.session);
        expect(googleCast.connected()).toBe(true);
        expect(changed).toHaveBeenCalledTimes(1);
    });

    it('ends in the UI when the TV ends the session', async () => {
        const { googleCast } = await load();
        const changed = vi.fn();
        googleCast.onChange(changed);
        await googleCast.connect();
        cast.session.endUpdate(false);
        expect(googleCast.connected()).toBe(false);
        expect(googleCast.name()).toBeUndefined();
        expect(changed).toHaveBeenCalledTimes(2);
    });

    it('disconnect stops the receiver app, which ends the connection', async () => {
        const { googleCast } = await load();
        await googleCast.connect();
        googleCast.disconnect();
        expect(cast.session.stop).toHaveBeenCalledTimes(1);
        expect(googleCast.connected()).toBe(false);
    });

    it('a cancelled chooser rejects and leaves it disconnected', async () => {
        const { googleCast } = await load();
        cast.rejectNext = true;
        await expect(googleCast.connect()).rejects.toThrow('cancelled');
        expect(googleCast.connected()).toBe(false);
    });

    it('stops notifying after the listener is removed', async () => {
        const { googleCast } = await load();
        const changed = vi.fn();
        const stop = googleCast.onChange(changed);
        stop();
        await googleCast.connect();
        expect(changed).not.toHaveBeenCalled();
    });

    it('passes the receiver frames to the app while connected', async () => {
        const { googleCast, onCast } = await load();
        const frames = vi.fn();
        onCast(frames);
        await googleCast.connect();
        cast.session.frame(JSON.stringify({ type: 'playbackprogress', data: { PlayState: { IsPaused: false } } }));
        expect(frames).toHaveBeenCalledWith({ type: 'playbackprogress', data: { PlayState: { IsPaused: false } } });
    });
});
