// The client the generated functions in resources/js/api call: a URL from the operation's path and
// query, sent by `api()` (auth header, preloaded GETs). It resolves to the success body and throws otherwise.
import { api } from './api';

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

const method =
    (verb: string): Method =>
    (request) => {
        const url = request.url.replace(/\{(\w+)\}/g, (_, key) => encodeURIComponent(String(request.path?.[key])));
        const query = Object.fromEntries(
            Object.entries(request.query ?? {}).map(([k, v]) => [k, Array.isArray(v) ? v.join(',') : (v as string)]),
        );
        const type = request.headers?.['Content-Type'];
        const raw = request.bodySerializer === null && request.body !== undefined;
        return api(url, {
            method: verb === 'GET' ? undefined : verb,
            query,
            body: raw ? undefined : request.body,
            raw: raw ? { data: request.body as BodyInit, type: type ?? 'application/octet-stream' } : undefined,
        });
    };

const client: Client = { get: method('GET'), post: method('POST'), put: method('PUT'), patch: method('PATCH'), delete: method('DELETE') };

export const createConfig = <T extends ClientOptions>(config: Config<T> = {}): Config<T> => config;
export const createClient = (_config?: Config): Client => client;
