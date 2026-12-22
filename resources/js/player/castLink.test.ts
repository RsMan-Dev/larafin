// @vitest-environment node
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import {
    CAST_MAX_BITRATE,
    CAST_NAMESPACE,
    CastLink,
    STALE_MS,
    castAppearance,
    castBitrate,
    castBody,
    castCommand,
    isCastError,
    type CastEnd,
    type CastSessionLike,
} from './castLink';

/** A `chrome.cast.Session` stand-in: the test drives its listeners like the SDK would. */
function fakeSession(name = 'Salon TV') {
    const updates: Array<(alive: boolean) => void> = [];
    const messages: Array<(ns: string, msg: string | object) => void> = [];
    const sent: string[] = [];
    let sendError = false;
    const session: CastSessionLike = {
        receiver: { friendlyName: name },
        addUpdateListener: (fn) => updates.push(fn),
        addMessageListener: (_ns, fn) => messages.push(fn),
        sendMessage: (_ns, message, ok, err) => (sendError ? err('channel') : (sent.push(message), ok())),
        setReceiverVolumeLevel: () => undefined,
        stop: (ok) => ok(),
    };
    return {
        session,
        sent,
        sdkUpdate: (alive: boolean) => updates.forEach((fn) => fn(alive)),
        frame: (msg: object) => messages.forEach((fn) => fn(CAST_NAMESPACE, JSON.stringify(msg))),
        failSends: () => (sendError = true),
    };
}

const playing = { type: 'playbackprogress', data: { PlayState: { IsPaused: false } } };
const paused = { type: 'playbackprogress', data: { PlayState: { IsPaused: true } } };

describe('CastLink session end', () => {
    beforeEach(() => vi.useFakeTimers());
    afterEach(() => vi.useRealTimers());

    function start() {
        const fake = fakeSession();
        const link = new CastLink(fake.session, () => Date.now());
        const ends: CastEnd[] = [];
        link.onEnd((r) => ends.push(r));
        return { ...fake, link, ends };
    }

    it('ends when the SDK reports the session dead (SESSION_ENDED / isAlive false)', () => {
        const { link, ends, sdkUpdate } = start();
        sdkUpdate(true);
        expect(link.active).toBe(true);
        sdkUpdate(false);
        expect(link.active).toBe(false);
        expect(ends).toEqual(['session-ended']);
    });

    it('ends when the receiver list empties while connected (CAST_STATE NO_DEVICES)', () => {
        const { link, ends } = start();
        link.lost();
        expect(ends).toEqual(['no-receiver']);
        expect(link.active).toBe(false);
    });

    it('ends when a message cannot be sent, and sends nothing afterwards', () => {
        const { link, ends, failSends, sent } = start();
        failSends();
        link.send({ command: 'Pause' });
        expect(ends).toEqual(['send-failed']);
        link.send({ command: 'Unpause' });
        expect(sent).toEqual([]);
    });

    it('ends when playback runs but no frame arrives for STALE_MS (silent link)', () => {
        const { link, ends, frame } = start();
        frame({ type: 'playbackstart' });
        vi.advanceTimersByTime(STALE_MS - 5_000);
        frame(playing);
        vi.advanceTimersByTime(STALE_MS - 5_000);
        expect(link.active).toBe(true);
        vi.advanceTimersByTime(STALE_MS);
        expect(ends).toEqual(['stale']);
    });

    it('does not end a paused or idle receiver for silence: it is silent by design', () => {
        const { link, frame } = start();
        frame(paused);
        vi.advanceTimersByTime(10 * STALE_MS);
        expect(link.active).toBe(true);
    });

    it('ends with stopped when the app is stopped on the TV', () => {
        const { link, ends } = start();
        link.stop();
        expect(ends).toEqual(['stopped']);
    });

    it('reports the end once, whichever signal came first', () => {
        const { link, ends, sdkUpdate } = start();
        sdkUpdate(false);
        link.lost();
        link.stop();
        expect(ends).toEqual(['session-ended']);
    });

    it('relays receiver frames to subscribers, parsed from JSON', () => {
        const { link, frame } = start();
        const seen: unknown[] = [];
        link.onFrame((f) => seen.push(f));
        frame({ type: 'playbackstop', data: {} });
        expect(seen).toEqual([{ type: 'playbackstop', data: {} }]);
    });
});

describe('the Cast message envelope (jellyfin-web chromecastPlayer shape)', () => {
    const items = { items: [{ Id: 'a' }] };
    const settings = { bitrate: undefined, display: {}, burnIn: '' };

    it('carries maxBitrate on every message, so the receiver never measures the link before a play', () => {
        for (const command of ['PlayNow', 'PlayNext', 'PlayLast', 'PlayShuffle', 'PlayInstantMix', 'Seek', 'Pause', 'Mute']) {
            const body = castBody(command, items, settings);
            expect(body.maxBitrate, command).toBe(CAST_MAX_BITRATE);
        }
        expect(castBody('Pause', {}, settings).maxBitrate).toBe(CAST_MAX_BITRATE);
    });

    it('sends the user Chromecast cap when set, never above the receiver ceiling', () => {
        expect(castBody('PlayNow', items, { ...settings, bitrate: '20000000' }).maxBitrate).toBe(20_000_000);
        expect(castBody('PlayNow', items, { ...settings, bitrate: '' }).maxBitrate).toBe(CAST_MAX_BITRATE);
        expect(castBody('PlayNow', items, { ...settings, bitrate: '999000000' }).maxBitrate).toBe(CAST_MAX_BITRATE);
        expect(castBitrate('0')).toBe(CAST_MAX_BITRATE);
    });

    it('maps PlayShuffle and PlayInstantMix to the receiver names, and nothing else', () => {
        expect(castCommand('PlayShuffle')).toBe('Shuffle');
        expect(castCommand('PlayInstantMix')).toBe('InstantMix');
        expect(castCommand('PlayNow')).toBe('PlayNow');
        expect(castBody('PlayShuffle', items, settings).command).toBe('Shuffle');
        expect(castBody('PlayInstantMix', items, settings).command).toBe('InstantMix');
        expect(castBody('SetVolume', {}, settings).command).toBe('SetVolume');
    });

    it('sends the subtitle look and burn-in only with items, as jellyfin-web does', () => {
        const withItems = castBody('PlayNow', items, { ...settings, burnIn: 'Image' });
        expect(withItems.subtitleBurnIn).toBe('Image');
        expect(withItems).toHaveProperty('subtitleAppearance');
        const without = castBody('Seek', { position: 3 }, settings);
        expect(without).not.toHaveProperty('subtitleAppearance');
        expect(without).not.toHaveProperty('subtitleBurnIn');
    });

    it('maps larafin subtitle prefs to the receiver keys it reads (colour without #, 6 digits)', () => {
        expect(castAppearance({ subtitleFont: 'Arial', subtitleTextColor: '#ff0', subtitleTextBackground: 'transparent', subtitleTextSize: '1.5' })).toEqual({
            font: 'Arial',
            textColor: 'ffff00',
            textBackground: 'transparent',
            textSize: 'extralarge',
        });
        expect(castAppearance({ subtitleTextColor: 'red' })).toEqual({});
        expect(castAppearance({ subtitleTextSize: '0.7' })).toEqual({ textSize: 'smaller' });
    });
});

describe('CastLink receiver errors', () => {
    beforeEach(() => vi.useFakeTimers());
    afterEach(() => vi.useRealTimers());

    it('recognises the two error frames the receiver sends', () => {
        expect(isCastError('playbackerror')).toBe(true);
        expect(isCastError('connectionerror')).toBe(true);
        expect(isCastError('playbackprogress')).toBe(false);
    });

    it('relays playbackerror with its code, and keeps the session: the receiver is idle, the link is not dead', () => {
        const fake = fakeSession();
        const link = new CastLink(fake.session, () => Date.now());
        const ends: CastEnd[] = [];
        const seen: unknown[] = [];
        link.onEnd((r) => ends.push(r));
        link.onFrame((f) => seen.push(f));
        fake.frame({ type: 'playbackstart' });
        fake.frame({ type: 'playbackerror', message: 'RateLimitExceeded' });
        expect(seen).toContainEqual({ type: 'playbackerror', message: 'RateLimitExceeded' });
        expect(link.active).toBe(true);
        vi.advanceTimersByTime(10 * STALE_MS);
        expect(link.active).toBe(true);
        expect(ends).toEqual([]);
    });

    it('stops watching for silence after an error, as the receiver is idle by design', () => {
        const fake = fakeSession();
        const link = new CastLink(fake.session, () => Date.now());
        fake.frame({ type: 'playbackstart' });
        fake.frame({ type: 'connectionerror', message: '' });
        vi.advanceTimersByTime(10 * STALE_MS);
        expect(link.active).toBe(true);
    });
});
