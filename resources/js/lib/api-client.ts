// The client the generated functions in resources/js/api call: a URL from the operation's path and
// query, sent with the user's auth header. It resolves to the success body and throws otherwise.
import { authorization } from './api';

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

type Request = Omit<TDataShape, 'url'> & { url: string; bodySerializer?: null; headers?: Record<string, string>; signal?: AbortSignal };

/** The success body: the one response the spec gives each operation. */
export type RequestResult<TResponses = unknown, _TError = unknown, _ThrowOnError extends boolean = boolean> = Promise<
    TResponses extends Record<number, unknown> ? TResponses[keyof TResponses] : TResponses
>;

export type Options<TData extends TDataShape = TDataShape, _ThrowOnError extends boolean = boolean, _TResponse = unknown> = Omit<
    TData,
    'url'
> & { headers?: Record<string, string>; signal?: AbortSignal };

type Method = <TResponses, TError = unknown, ThrowOnError extends boolean = false>(
    request: Request,
) => RequestResult<TResponses, TError, ThrowOnError>; // i18n-ignore

export type Client = Record<'get' | 'post' | 'put' | 'patch' | 'delete', Method>;

async function send(verb: string, url: string, request: Request): Promise<unknown> {
    const raw = request.bodySerializer === null && request.body !== undefined;
    const headers: Record<string, string> = { Authorization: authorization(), ...request.headers };
    if (request.body !== undefined && !raw) headers['Content-Type'] = 'application/json';
    const res = await fetch(url, {
        method: verb,
        headers,
        body: request.body === undefined ? undefined : raw ? (request.body as BodyInit) : JSON.stringify(request.body),
        signal: request.signal,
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
        return send(verb, qs ? `${path}?${qs}` : path, request) as never;
    };

const client: Client = { get: method('GET'), post: method('POST'), put: method('PUT'), patch: method('PATCH'), delete: method('DELETE') };

export const createConfig = <T extends ClientOptions>(config: Config<T> = {}): Config<T> => config;
export const createClient = (_config?: Config): Client => client;
