type Handler = (data: any) => void;

// A leaf module: target.ts subscribes while remote.ts is still loading (remote → controller → target → remote).
const handlers = new Map<string, Handler[]>();

/** Subscribes to one message type of the session socket (SyncPlay, remote commands…); returns the unsubscribe. */
export function onSocket(type: string, fn: Handler) {
    handlers.set(type, [...(handlers.get(type) ?? []), fn]);
    return () => handlers.set(type, (handlers.get(type) ?? []).filter((h) => h !== fn));
}

/** Hands a received frame to its subscribers. */
export const dispatch = (type: string, data: unknown) => handlers.get(type)?.forEach((fn) => fn(data));
