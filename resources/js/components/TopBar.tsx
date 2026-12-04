import { Link } from 'inertia-adapter-solid';
import type { JSX } from 'solid-js';

/** The wordmark: a play triangle in the accent colour beside the name. */
export function Brand() {
    return (
        <span class="flex items-center gap-2 text-lg font-bold tracking-tight text-white">
            <svg viewBox="0 0 24 24" width="26" height="26" aria-hidden="true">
                <rect width="24" height="24" rx="7" fill="var(--color-accent)" />
                <path d="M9.5 7.5v9l7-4.5z" fill="var(--color-ink)" />
            </svg>
            larafin
        </span>
    );
}

/** The bar every page opens with: the brand back to home, then the page's own links. */
export default function TopBar(props: { children?: JSX.Element; end?: JSX.Element }) {
    return (
        <header class="mb-8 flex flex-wrap items-center gap-2 sm:mb-10 sm:gap-3">
            <Link href="/web" class="focusable mr-2 rounded-lg sm:mr-6" data-nav aria-label="Accueil">
                <Brand />
            </Link>
            <nav class="scroller flex items-center gap-1 overflow-x-auto">{props.children}</nav>
            <div class="ml-auto flex items-center gap-2">{props.end}</div>
        </header>
    );
}
