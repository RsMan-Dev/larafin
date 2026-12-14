// The part of the Inertia protocol this app speaks: JSON page visits, history, scroll, the XSRF cookie and version reloads.
import { ErrorBoundary, batch, lazy, createComponent, createSignal, splitProps, type Component, type JSX } from 'solid-js';
import { render } from 'solid-js/web';
import { keepToken, keptToken, lastPage, tokenHeader, tokenMode } from './framed';
import { message } from './errors';
import { scroller } from './scroller';

export type Page<P = Record<string, unknown>> = {
    component: string;
    props: P & { errors?: Record<string, string> };
    url: string;
    version: string | null;
};
export type VisitOptions = { preserveState?: boolean; preserveScroll?: boolean; replace?: boolean };
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Resolve = (name: string, page: Page) => Promise<Component<any>>;

const [current, setCurrent] = createSignal({} as Page);
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const [mounted, setMounted] = createSignal<{ component: Component<any>; props: object }>();
let update: (props: Record<string, unknown>) => void = () => undefined;

/** One signal per prop: a kept page (search, filters) re-reads only the props that changed. */
function live(props: Record<string, unknown>): object {
    const out = {};
    const sets = Object.keys(props).map((key) => {
        const [get, set] = createSignal(props[key]);
        Object.defineProperty(out, key, { get, enumerable: true });
        return (next: Record<string, unknown>) => set(() => next[key]);
    });
    // shortcut: a prop that appears only on a later visit of a kept page is not seen; remount if one ever does.
    update = (next) => batch(() => sets.forEach((set) => set(next)));
    return out;
}
const starts = new Set<() => void>();
let resolve: Resolve;
let controller: AbortController | undefined;

export const usePage = <P,>(): Page<P> => ({
    get component() {
        return current().component;
    },
    get props() {
        return current().props as Page<P>['props'];
    },
    get url() {
        return current().url;
    },
    get version() {
        return current().version;
    },
});

/** The page URL's query, tracked like @solidjs/router's hook of the same name (Solid 1 has no other one). */
export const useSearchParams = () => () => new URLSearchParams(current().url.split('?')[1] ?? '');

async function show(page: Page, opts: VisitOptions, push: boolean): Promise<void> {
    if (tokenMode && push) {
        const api = (page.props as { api?: { token: string } | null }).api;
        // A page without a token (the login page after a visit) means the kept one was refused or signed out.
        keepToken(api?.token ?? null);
        if (api) lastPage(page.url);
    }
    const component = await resolve(page.component, page);
    // what the server sent with a page is fresh once: a page from history would hand it back stale
    if (!push) delete page.props.sent;
    const keep = opts.preserveState && component === mounted()?.component;
    batch(() => {
        setCurrent(page);
        // A kept page sees its props change in place; a new page gets fresh ones and remounts.
        if (keep) update(page.props);
        else setMounted({ component, props: live(page.props) });
    });
    if (push) {
        const same = page.url === location.pathname + location.search;
        // How many of our pages lie behind this one: Back knows without trying history.back().
        const depth = ((history.state as { depth?: number } | null)?.depth ?? 0) + (opts.replace || same ? 0 : 1);
        history[opts.replace || same ? 'replaceState' : 'pushState']({ page, depth }, '', page.url);
    }
    if (!opts.preserveScroll) scroller().scrollTo(0, 0);
}

async function visit(href: string, opts: VisitOptions & { method?: string; data?: object } = {}): Promise<void> {
    controller?.abort();
    const mine = (controller = new AbortController());
    starts.forEach((start) => start());
    const frame = scroller();
    history.replaceState({ ...history.state, scroll: frame instanceof Element ? [frame.scrollLeft, frame.scrollTop] : [scrollX, scrollY] }, '');
    const xsrf = document.cookie.match(/(?:^|; )XSRF-TOKEN=([^;]*)/)?.[1];
    const headers: Record<string, string> = {
        Accept: 'text/html, application/xhtml+xml',
        'X-Requested-With': 'XMLHttpRequest',
        'X-Inertia': 'true',
    };
    if (current().version) headers['X-Inertia-Version'] = current().version!;
    if (xsrf) headers['X-XSRF-TOKEN'] = decodeURIComponent(xsrf);
    if (opts.data) headers['Content-Type'] = 'application/json';
    Object.assign(headers, tokenHeader());
    let res: Response;
    try {
        res = await fetch(href, {
            method: (opts.method ?? 'get').toUpperCase(),
            headers,
            body: opts.data && JSON.stringify(opts.data),
            signal: mine.signal,
        });
    } catch {
        return; // cancelled by a newer visit, or offline
    }
    const away = res.headers.get('X-Inertia-Location');
    if (res.status === 409 && away) return location.assign(away);
    // shortcut: a non-Inertia answer (a crash page) is shown by loading it, Inertia's error modal is left out.
    if (!res.headers.has('X-Inertia')) return location.assign(res.url);
    const page = (await res.json()) as Page;
    // Like Inertia, a form post keeps the page (and its form state) when the server answers with the same one.
    if (!mine.signal.aborted) await show(page, { preserveState: opts.method !== undefined, ...opts }, true);
}

export const router = {
    on: (_event: 'start', callback: () => void) => (starts.add(callback), () => starts.delete(callback)),
    visit: (href: string, opts?: VisitOptions) => visit(href, opts),
    get: (href: string, data: Record<string, string>, opts?: VisitOptions) =>
        visit(`${href}?${new URLSearchParams(data)}`, opts),
    post: (href: string, data: object = {}, opts?: VisitOptions) => visit(href, { ...opts, method: 'post', data }),
    /**
     * history.back(), or home when nothing of ours lies behind: the webOS app can open the client straight on any page.
     * Never history.back() into nothing: webOS then holds the page's timers until the next key.
     */
    back: () => {
        if ((history.state as { depth?: number } | null)?.depth) history.back();
        else if (location.pathname !== '/web') void visit('/web', { replace: true });
    },
};

export function Link(props: JSX.AnchorHTMLAttributes<HTMLAnchorElement> & { href: string }): JSX.Element {
    const [own, rest] = splitProps(props, ['onClick']);
    return (
        <a
            {...rest}
            onClick={(e) => {
                if (typeof own.onClick === 'function') own.onClick(e);
                const plain = !(e.button || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || rest.target || rest.download);
                if (e.defaultPrevented || !plain) return;
                e.preventDefault();
                void visit(props.href);
            }}
        >
            {props.children}
        </a>
    );
}

/** Mounts the server's first page in `el`, then answers visits and back/forward. */
export async function start(el: HTMLElement, resolver: Resolve): Promise<void> {
    resolve = resolver;
    history.scrollRestoration = 'manual';
    const first = JSON.parse(document.querySelector('script[data-page]')!.textContent!) as Page;
    // A full load in a cross-site HTTP frame comes without its cookie: the kept token reopens the page.
    if (tokenMode && keptToken() && !(first.props as { api?: unknown }).api) {
        setCurrent(first); // the visit sends this page's asset version, else the server answers 409
        await visit(lastPage(), { replace: true });
    }
    if (!mounted()) await show(first, { replace: true, preserveScroll: true }, true);
    render(() => <View />, el);
    addEventListener('popstate', (e: PopStateEvent) => {
        const saved = e.state as { page?: Page; scroll?: [number, number] } | null;
        if (!saved?.page) return;
        controller?.abort();
        starts.forEach((s) => s());
        void show(saved.page, { preserveScroll: true }, false).then(() => saved.scroll && scroller().scrollTo(saved.scroll[0], saved.scroll[1]));
    });
}

// Loaded only when a page fails.
const ErrorPage = lazy(() => import('../pages/Error'));
// A page that throws (a failed resource read, an effect) shows the error page; the next visit mounts a fresh boundary.
function View(): JSX.Element {
    return (
        <>
            {(() => {
                const m = mounted();
                return m && (
                    <ErrorBoundary fallback={(e) => <ErrorPage error={{ status: Number(/^\d{3}/.exec(message(e))?.[0]) || 500, message: message(e) }} />}>
                        {createComponent(m.component, m.props)}
                    </ErrorBoundary>
                );
            })()}
        </>
    );
}
