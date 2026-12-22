// AirPlay for the video and audio elements, as jellyfin-web's htmlVideoPlayer and htmlAudioPlayer plugins do:
// offered on Safari and iOS only (their `supports()`), and the picker opened by webkitShowPlaybackTargetPicker().
// The WebKit events are used too, so the button shows only while a target is there and lights while playback goes to one.
import { createEffect, createSignal, on, onCleanup } from 'solid-js';
import type { Accessor } from 'solid-js';
import { ios, safari } from './browser';
import type { CastProtocol, ProtocolRoute } from './protocols';

/** jellyfin-web's `browser.safari || browser.iOS || browser.iPad`; browser.ts reads iPadOS 13+ Safari as iPad too. */
export const airPlaySupported = (b: { safari: boolean; ios: boolean } = { safari, ios }): boolean => b.safari || b.ios;

type WirelessMedia = HTMLMediaElement & {
    webkitShowPlaybackTargetPicker?: () => void;
    webkitCurrentPlaybackTargetIsWireless?: boolean;
    requestAirPlay?: () => Promise<void>;
};
// The document-level API jellyfin-web tests for first (not a standard; kept so both paths match).
type AirPlayDocument = Document & {
    AirPlayEnabled?: boolean;
    AirplayElement?: unknown;
    exitAirPlay?: () => Promise<void>;
};

/** AirPlay for one media element: the protocol's view of it, with the listeners to detach on `dispose`. */
export function airPlayProtocol(
    el: HTMLMediaElement,
    supported: boolean = airPlaySupported(),
): CastProtocol & { dispose(): void } {
    const media = el as WirelessMedia;
    const doc = typeof document === 'undefined' ? undefined : (document as AirPlayDocument);
    let targetAvailable = false;
    const listeners = new Set<() => void>();
    const emit = () => listeners.forEach((l) => l());
    const onAvailability = (e: Event) => {
        targetAvailable = (e as Event & { availability?: string }).availability === 'available';
        emit();
    };
    // Allows AirPlay for this element (WebKit's attribute; harmless where unused).
    if (supported) {
        el.setAttribute('x-webkit-airplay', 'allow');
        el.addEventListener('webkitplaybacktargetavailabilitychanged', onAvailability);
        el.addEventListener('webkitcurrentplaybacktargetiswirelesschanged', emit);
    }
    // jellyfin-web's isAirPlayEnabled reads document.AirplayElement only where document.AirPlayEnabled exists; elsewhere the element's wireless flag tells.
    const connected = () => {
        if (!supported) return false;
        if (doc?.AirPlayEnabled) return !!doc.AirplayElement;
        return !!media.webkitCurrentPlaybackTargetIsWireless;
    };
    return {
        id: 'airplay',
        supported: () => supported,
        available: () => supported && targetAvailable,
        connected,
        name: () => undefined,
        async connect() {
            // Connect starts AirPlay only; disconnect is the one that stops it.
            if (!supported || connected()) return;
            if (doc?.AirPlayEnabled) {
                // jellyfin-web's requestAirPlay (exit is in disconnect()).
                await media.requestAirPlay?.().catch((err: unknown) => console.error('Error requesting AirPlay', err));
                return;
            }
            // jellyfin-web's fallback: the picker, where the element chooses the device.
            media.webkitShowPlaybackTargetPicker?.();
        },
        disconnect() {
            if (!supported) return;
            if (doc?.AirPlayEnabled)
                void doc.exitAirPlay?.().catch((err: unknown) => console.error('Error exiting AirPlay', err));
            else media.webkitShowPlaybackTargetPicker?.();
        },
        onChange(cb) {
            listeners.add(cb);
            return () => listeners.delete(cb);
        },
        dispose() {
            listeners.clear();
            if (supported) {
                el.removeEventListener('webkitplaybacktargetavailabilitychanged', onAvailability);
                el.removeEventListener('webkitcurrentplaybacktargetiswirelesschanged', emit);
            }
        },
    };
}

/** The reactive view of an element's AirPlay for a component: follows the element, detaches when it changes or the owner goes. */
export function createAirPlayRoute(el: Accessor<HTMLMediaElement | undefined | null>): ProtocolRoute {
    const [route, setRoute] = createSignal<(CastProtocol & { dispose(): void }) | undefined>();
    const [tick, setTick] = createSignal(0);
    createEffect(
        on(el, (media) => {
            if (!media) return setRoute(undefined);
            const next = airPlayProtocol(media);
            const stop = next.onChange(() => setTick((n) => n + 1));
            setRoute(next);
            setTick((n) => n + 1);
            onCleanup(() => {
                stop();
                next.dispose();
            });
        }),
    );
    return {
        id: 'airplay',
        /** Shown only while a target is available, as jellyfin-web's button after the availability check. */
        available: () => (tick(), route()?.available() ?? false),
        connected: () => (tick(), route()?.connected() ?? false),
        name: () => (tick(), route()?.name()),
        connect: () => route()?.connect() ?? Promise.resolve(),
        disconnect: () => route()?.disconnect(),
    };
}
