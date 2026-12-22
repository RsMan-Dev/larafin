// The common shape of a way to send playback to another screen. Google Cast (cast.ts) and AirPlay (airplay.ts) implement it,
// so the player's buttons and menu drive either the same way. Only the protocol differs.
import { createSignal, onCleanup } from 'solid-js';

export type ProtocolId = 'googlecast' | 'airplay';

export interface CastProtocol {
    readonly id: ProtocolId;
    /** Whether this browser can use the protocol at all. Synchronous: nothing is loaded to find out. */
    supported(): boolean;
    /** Whether a target can be chosen right now (AirPlay: the element reports one; Cast: a receiver is listed). */
    available(): boolean;
    /** Whether playback is going to a target now. */
    connected(): boolean;
    /** The target's friendly name while connected, when the protocol has one (Cast has it; AirPlay does not expose it). */
    name(): string | undefined;
    /** Opens the device chooser. Must run in a user gesture. */
    connect(): Promise<void>;
    /** Stops the connection (Cast: stops the receiver app; AirPlay: exits AirPlay or opens the picker where it has no exit). */
    disconnect(): void;
    /** Calls back when availability or the connection changes; returns the stop. */
    onChange(cb: () => void): () => void;
}

/** A protocol as the player's components read it: its state as calls, reactive where the component reads them. */
export type ProtocolRoute = {
    id: ProtocolId;
    available(): boolean;
    connected(): boolean;
    name(): string | undefined;
    connect(): Promise<void>;
    disconnect(): void;
};

/** Icon and label key of each protocol's button and menu entry. */
export const PROTOCOL_UI: Record<ProtocolId, { icon: string; label: string }> = {
    googlecast: { icon: 'cast', label: 'player.controls.googleCast' },
    airplay: { icon: 'airplay', label: 'player.controls.airPlay' },
};

/** The reactive view of a protocol for a component: re-reads its state on every change, and stops listening with the owner. */
export function createProtocolRoute(protocol: CastProtocol): ProtocolRoute {
    const [tick, setTick] = createSignal(0);
    onCleanup(protocol.onChange(() => setTick((n) => n + 1)));
    return {
        id: protocol.id,
        available: () => (tick(), protocol.available()),
        connected: () => (tick(), protocol.connected()),
        name: () => (tick(), protocol.name()),
        connect: () => protocol.connect(),
        disconnect: () => protocol.disconnect(),
    };
}
