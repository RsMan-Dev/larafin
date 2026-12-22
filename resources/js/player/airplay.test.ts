// @vitest-environment node
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';

// browser.ts reads the user agent and builds media elements at load, so the Safari/iOS flags are set per test.
const flags = vi.hoisted(() => ({ safari: false, ios: false }));
vi.mock('./browser', () => flags);

import { airPlayProtocol, airPlaySupported } from './airplay';

/** A media element as WebKit gives it: the AirPlay methods and events, with spies. */
class FakeMedia extends EventTarget {
    webkitCurrentPlaybackTargetIsWireless = false;
    setAttribute = vi.fn();
    webkitShowPlaybackTargetPicker = vi.fn();
    requestAirPlay = vi.fn(() => Promise.resolve());
}
const media = () => new FakeMedia() as unknown as FakeMedia & HTMLMediaElement;

const availability = (el: EventTarget, availability: string) => {
    const ev = new Event('webkitplaybacktargetavailabilitychanged');
    Object.assign(ev, { availability });
    el.dispatchEvent(ev);
};

beforeEach(() => {
    flags.safari = false;
    flags.ios = false;
});
afterEach(() => {
    vi.unstubAllGlobals();
});

describe('airPlaySupported (jellyfin-web: browser.safari || browser.iOS || browser.iPad)', () => {
    it('is supported on Safari and on iOS/iPadOS', () => {
        expect(airPlaySupported({ safari: true, ios: false })).toBe(true);
        expect(airPlaySupported({ safari: false, ios: true })).toBe(true);
        expect(airPlaySupported({ safari: true, ios: true })).toBe(true);
    });

    it('is not supported on other browsers', () => {
        expect(airPlaySupported({ safari: false, ios: false })).toBe(false);
    });

    it('reads the browser flags by default', () => {
        flags.safari = true;
        expect(airPlaySupported()).toBe(true);
        flags.safari = false;
        flags.ios = false;
        expect(airPlaySupported()).toBe(false);
    });
});

describe('airPlayProtocol on a browser without AirPlay', () => {
    it('reports unsupported, never available, and opens nothing', () => {
        const el = media();
        const route = airPlayProtocol(el, false);
        availability(el, 'available');
        expect(route.supported()).toBe(false);
        expect(route.available()).toBe(false);
        void route.connect();
        expect(el.webkitShowPlaybackTargetPicker).not.toHaveBeenCalled();
        expect(el.setAttribute).not.toHaveBeenCalled();
    });
});

describe('airPlayProtocol on Safari (picker path)', () => {
    it('allows AirPlay on the element and shows the button only while a target is available', () => {
        const el = media();
        const route = airPlayProtocol(el, true);
        expect(el.setAttribute).toHaveBeenCalledWith('x-webkit-airplay', 'allow');
        expect(route.available()).toBe(false);
        availability(el, 'available');
        expect(route.available()).toBe(true);
        availability(el, 'not-available');
        expect(route.available()).toBe(false);
    });

    it('opens the target picker on connect and on disconnect, as jellyfin-web does', async () => {
        const el = media();
        const route = airPlayProtocol(el, true);
        await route.connect();
        route.disconnect();
        expect(el.webkitShowPlaybackTargetPicker).toHaveBeenCalledTimes(2);
        expect(el.requestAirPlay).not.toHaveBeenCalled();
    });

    it('reflects the active target through the wireless event', () => {
        const el = media();
        const route = airPlayProtocol(el, true);
        const changed = vi.fn();
        route.onChange(changed);
        expect(route.connected()).toBe(false);
        el.webkitCurrentPlaybackTargetIsWireless = true;
        el.dispatchEvent(new Event('webkitcurrentplaybacktargetiswirelesschanged'));
        expect(route.connected()).toBe(true);
        expect(changed).toHaveBeenCalledTimes(1);
    });

    it('notifies on availability changes and stops after dispose', () => {
        const el = media();
        const route = airPlayProtocol(el, true);
        const changed = vi.fn();
        const stop = route.onChange(changed);
        availability(el, 'available');
        expect(changed).toHaveBeenCalledTimes(1);
        stop();
        availability(el, 'not-available');
        expect(changed).toHaveBeenCalledTimes(1);
        route.dispose();
        availability(el, 'available');
        expect(route.available()).toBe(false);
    });
});

describe('airPlayProtocol where document.AirPlayEnabled exists (requestAirPlay path)', () => {
    it('requests AirPlay on connect only while not connected, and exits it on disconnect', async () => {
        const exitAirPlay = vi.fn(() => Promise.resolve());
        const doc = { AirPlayEnabled: true, AirplayElement: null as unknown, exitAirPlay };
        vi.stubGlobal('document', doc);
        const el = media();
        const route = airPlayProtocol(el, true);
        await route.connect();
        expect(el.requestAirPlay).toHaveBeenCalledTimes(1);
        expect(el.webkitShowPlaybackTargetPicker).not.toHaveBeenCalled();

        doc.AirplayElement = {};
        expect(route.connected()).toBe(true);
        await route.connect();
        expect(el.requestAirPlay).toHaveBeenCalledTimes(1);
        expect(exitAirPlay).not.toHaveBeenCalled();
        route.disconnect();
        expect(exitAirPlay).toHaveBeenCalledTimes(1);
    });
});
