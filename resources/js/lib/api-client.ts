// The client the generated functions in resources/js/api call: a URL from the operation's path and
// query, sent with the user's auth header (preloaded GETs taken once). It resolves to the success body and throws otherwise.
import { authToken, authorization } from './api';

export type TDataShape = {
    body?: unknown;
    path?: Record<string, unknown>;
    query?: Record<string, unknown>;
    headers?: Record<string, string>;
    url: string;
};

export type ClientOptions = { baseUrl?: string };
export type Config<T extends ClientOptions = ClientOptions> = Partial<T>;
export interface ClientMeta {}

type Request = Omit<TDataShape, 'url'> & { url: string; bodySerializer?: null; headers?: Record<string, string> };

/** The success body: the one response the spec gives each operation. */
export type RequestResult<TResponses = unknown, _TError = unknown, _ThrowOnError extends boolean = boolean> = Promise<
    TResponses extends Record<number, unknown> ? TResponses[keyof TResponses] : TResponses
>;

export type Options<TData extends TDataShape = TDataShape, _ThrowOnError extends boolean = boolean, _TResponse = unknown> = Omit<
    TData,
    'url'
> & { headers?: Record<string, string> };

type Method = <TResponses, TError = unknown, ThrowOnError extends boolean = false>(
    request: Request,
) => RequestResult<TResponses, TError, ThrowOnError>;

export type Client = Record<'get' | 'post' | 'put' | 'patch' | 'delete', Method>;

// GETs started before their page asks for them, taken once by the first identical call.
const early = new Map<string, Promise<unknown>>();
let stash: Map<string, Promise<unknown>> | null = null;

/** Runs `start` with its GETs kept for the first identical call within 5 s: a page's preload. */
export function prefetching(start: () => void): void {
    if (!authToken()) return;
    stash = early;
    try {
        start();
    } finally {
        stash = null;
    }
    setTimeout(() => early.clear(), 5000);
}

/** The API's answers the server sent with a page, taken like a preload by the page's first identical calls. */
export function preloaded(answers: Record<string, unknown>): void {
    for (const [url, body] of Object.entries(answers)) early.set(url, Promise.resolve(body));
    setTimeout(() => early.clear(), 5000);
}

async function send(verb: string, url: string, request: Request): Promise<unknown> {
    const raw = request.bodySerializer === null && request.body !== undefined;
    const headers: Record<string, string> = { Authorization: authorization(), ...request.headers };
    if (request.body !== undefined && !raw) headers['Content-Type'] = 'application/json';
    const res = await fetch(url, {
        method: verb,
        headers,
        body: request.body === undefined ? undefined : raw ? (request.body as BodyInit) : JSON.stringify(request.body),
    });
    if (!res.ok) throw new Error(`${res.status} ${url.split('?')[0]}`);
    if (res.status === 204) return undefined;
    const text = await res.text();
    // a plain-text body (a log file) is returned as it came
    return text && res.headers.get('content-type')?.includes('json') ? JSON.parse(text) : text || undefined;
}

const method =
    (verb: string): Method =>
    (request) => {
        const path = request.url.replace(/\{(\w+)\}/g, (_, key) => encodeURIComponent(String(request.path?.[key])));
        const params = Object.entries(request.query ?? {}).filter(([, v]) => v != null);
        const qs = new URLSearchParams(params.map(([k, v]) => [k, Array.isArray(v) ? v.join(',') : String(v)])).toString();
        const url = qs ? `${path}?${qs}` : path;
        const get = verb === 'GET';
        const hit = get && !stash ? early.get(url) : undefined;
        if (hit) {
            early.delete(url);
            return hit as never;
        }
        const sent = send(verb, url, request);
        if (get && stash) {
            sent.catch(() => undefined);
            stash.set(url, sent);
        }
        return sent as never;
    };

const client: Client = { get: method('GET'), post: method('POST'), put: method('PUT'), patch: method('PATCH'), delete: method('DELETE') };

export const createConfig = <T extends ClientOptions>(config: Config<T> = {}): Config<T> => config;
export const createClient = (_config?: Config): Client => client;
