/** Google Cast sender logic, free of the SDK so the session-end rules can be tested with a fake. */

/** The namespace jellyfin-web and jellyfin-chromecast exchange messages on. */
export const CAST_NAMESPACE = 'urn:x-cast:com.connectsdk';

/**
 * Receiver frames come every ~1.5 s while playing, but the receiver is silent while paused or idle by design.
 * Silence therefore only means a lost link while playback is running; then this long without a frame ends it.
 */
export const STALE_MS = 30_000;
const TICK_MS = 5_000;

/**
 * The receiver's own ceiling (getMaxBitrateSupport in jellyfin-chromecast's codecSupportHelper.ts). Sent when the user
 * sets no Chromecast cap: the server then never adapts above what the receiver accepts, and the receiver never measures
 * the link, which it does (a ladder of timed downloads, several seconds) whenever a message carries no maxBitrate.
 */
export const CAST_MAX_BITRATE = 120_000_000;

/** The `maxBitrate` every message carries: the user's Chromecast cap (bits/s) when set, else the receiver's ceiling. */
export function castBitrate(setting: string | undefined): number {
    const cap = Number(setting) || 0;
    return cap > 0 ? Math.min(cap, CAST_MAX_BITRATE) : CAST_MAX_BITRATE;
}

/** Jellyfin's play commands that the Cast receiver names differently (jellyfin-web sends these names). */
const RECEIVER_COMMANDS: Record<string, string> = { PlayShuffle: 'Shuffle', PlayInstantMix: 'InstantMix' };

/** The command the receiver handles: unmapped, it plays a `PlayShuffle` or `PlayInstantMix` as a plain PlayNow. */
export const castCommand = (command: string): string => RECEIVER_COMMANDS[command] ?? command;

/** The receiver's `subtitleAppearance` (jellyfin-web's shape), from larafin's subtitle style prefs; keys the receiver reads only. */
export function castAppearance(prefs: Record<string, string | null | undefined>): Record<string, string> {
    const out: Record<string, string> = {};
    if (prefs.subtitleFont) out.font = prefs.subtitleFont;
    const color = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(prefs.subtitleTextColor ?? '');
    if (color) out.textColor = color[1].length === 3 ? [...color[1]].map((c) => c + c).join('') : color[1];
    if (prefs.subtitleTextBackground === 'transparent') out.textBackground = 'transparent';
    const size = Number(prefs.subtitleTextSize ?? 1);
    const textSize = size >= 1.5 ? 'extralarge' : size >= 1.25 ? 'large' : size <= 0.75 ? 'smaller' : size <= 0.9 ? 'small' : '';
    if (textSize) out.textSize = textSize;
    return out;
}

/**
 * The message body for a play or remote command, as jellyfin-web's chromecastPlayer builds it: the maxBitrate on every
 * message, and the subtitle look and burn-in on the messages that carry items. The session fields are added by the caller.
 */
export function castBody(
    command: string,
    options: Record<string, unknown>,
    settings: { bitrate: string | undefined; display: Record<string, string | null | undefined>; burnIn: string },
): Record<string, unknown> {
    const body: Record<string, unknown> = { command: castCommand(command), options, maxBitrate: castBitrate(settings.bitrate) };
    if (options.items) {
        body.subtitleAppearance = castAppearance(settings.display);
        body.subtitleBurnIn = settings.burnIn;
    }
    return body;
}

/** Receiver error frames: the playback did not start (`playbackerror`, `message` is the Jellyfin error code) or the receiver could not reach the server. */
export const isCastError = (type: string) => type === 'playbackerror' || type === 'connectionerror';

/** The part of a `chrome.cast.Session` this module uses. */
export type CastSessionLike = {
    receiver?: { friendlyName?: string };
    addUpdateListener(fn: (alive: boolean) => void): void;
    addMessageListener(namespace: string, fn: (namespace: string, message: string | object) => void): void;
    sendMessage(namespace: string, message: string, ok: () => void, err: (e: unknown) => void): void;
    setReceiverVolumeLevel(level: number, ok?: () => void, err?: (e: unknown) => void): void;
    stop(ok: () => void, err: (e: unknown) => void): void;
};

/** The SDK, reduced to what the sender needs. `player/cast.ts` adapts `chrome.cast` to it. */
export type CastApi = {
    initialize(
        receiverId: string,
        handlers: { session(s: CastSessionLike): void; receivers(available: boolean): void },
    ): Promise<void>;
    requestSession(): Promise<CastSessionLike>;
};

export type CastFrame = {
    type: string;
    /** The error code of a `playbackerror`, e.g. `RateLimitExceeded`. */
    message?: string;
    data?: { NowPlayingItem?: unknown; PlayState?: { IsPaused?: boolean } };
};

/** Why the cast ended. The sender leaves cast mode on any of them. */
export type CastEnd = 'stopped' | 'session-ended' | 'no-receiver' | 'send-failed' | 'stale';

/**
 * One live Cast session. It ends once, for the first reason seen:
 * - the SDK reports the session dead (receiver app closed, TV off, network lost detected by the SDK),
 * - the receiver list empties while connected (the TV disappeared),
 * - a message cannot be sent (the channel is gone),
 * - playback runs but no frame arrived for STALE_MS (silent link the SDK did not report),
 * - the user stops the app.
 */
export class CastLink {
    private lastFrame: number;
    private playing = false;
    private done = false;
    private timer: ReturnType<typeof setInterval>;
    private frames = new Set<(f: CastFrame) => void>();
    private ends = new Set<(reason: CastEnd) => void>();

    constructor(
        private session: CastSessionLike,
        private now: () => number = Date.now,
    ) {
        this.lastFrame = now();
        session.addUpdateListener((alive) => alive || this.end('session-ended'));
        session.addMessageListener(CAST_NAMESPACE, (_ns, raw) => this.receive(raw));
        this.timer = setInterval(() => this.watch(), TICK_MS);
    }

    get name(): string {
        return this.session.receiver?.friendlyName ?? 'Google Cast';
    }

    get active(): boolean {
        return !this.done;
    }

    onFrame(fn: (f: CastFrame) => void): () => void {
        this.frames.add(fn);
        return () => this.frames.delete(fn);
    }

    onEnd(fn: (reason: CastEnd) => void): () => void {
        this.ends.add(fn);
        return () => this.ends.delete(fn);
    }

    /** Sends a JSON body; a failed send means the channel is gone. */
    send(body: object): void {
        if (this.done) return;
        this.session.sendMessage(
            CAST_NAMESPACE,
            JSON.stringify(body),
            () => undefined,
            () => this.end('send-failed'),
        );
    }

    /** Sets the TV's own volume (0–1); the receiver's volume is not a message. */
    setVolume(level: number): void {
        if (!this.done)
            this.session.setReceiverVolumeLevel(
                level,
                () => undefined,
                () => this.end('send-failed'),
            );
    }

    /** The receiver list emptied while this session was connected. */
    lost(): void {
        this.end('no-receiver');
    }

    /** Stops the receiver app on the TV, which ends the session on this side too. */
    stop(): void {
        if (this.done) return;
        this.session.stop(
            () => this.end('stopped'),
            () => this.end('stopped'),
        );
    }

    private receive(raw: string | object): void {
        if (this.done) return;
        const frame: CastFrame = typeof raw === 'string' ? JSON.parse(raw) : raw;
        this.lastFrame = this.now();
        if (frame.type === 'playbackstart') this.playing = true;
        else if (frame.type === 'playbackstop') this.playing = false;
        else if (frame.type === 'playbackprogress') this.playing = !frame.data?.PlayState?.IsPaused;
        // The receiver is idle after an error: nothing plays, so silence is expected from now on.
        else if (isCastError(frame.type)) this.playing = false;
        this.frames.forEach((fn) => fn(frame));
    }

    private watch(): void {
        if (this.playing && this.now() - this.lastFrame > STALE_MS) this.end('stale');
    }

    private end(reason: CastEnd): void {
        if (this.done) return;
        this.done = true;
        this.playing = false;
        clearInterval(this.timer);
        this.ends.forEach((fn) => fn(reason));
    }
}
