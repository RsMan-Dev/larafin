import type { JSX } from 'solid-js';

/** Larafin's mark: a yellow triangle beside the name, drawn in the page's colours. */
export default function Logo(props: JSX.SvgSVGAttributes<SVGSVGElement>) {
    return (
        <svg viewBox="0 0 112 28" role="img" aria-label="Larafin" class="h-7 w-auto" {...props}>
            <path
                d="M14 3c1.4 0 2.4.8 3.2 2.1l9.4 16.4c1.2 2.2-.2 4.5-2.7 4.5H4.1c-2.5 0-3.9-2.3-2.7-4.5l9.4-16.4C11.6 3.8 12.6 3 14 3z"
                style="fill: rgb(var(--c-accent))"
            />
            <text x="34" y="21" font-size="20" font-weight="600" fill="currentColor">
                Larafin
            </text>
        </svg>
    );
}
