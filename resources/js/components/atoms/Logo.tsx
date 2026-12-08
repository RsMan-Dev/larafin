import type { JSX } from 'solid-js';

/** Jellyfin's mark (jellyfin-ux, CC BY-SA 4.0) tinted with the accent gradient, beside the name. */
export default function Logo(props: JSX.SvgSVGAttributes<SVGSVGElement>) {
    return (
        <svg viewBox="0 0 112 28" role="img" aria-label="Larafin" class="h-7 w-auto" {...props}> {/* i18n-ignore */}
            <defs>
                <linearGradient id="logo-tint" x1="110.25" y1="213.3" x2="496.14" y2="436.09" gradientUnits="userSpaceOnUse">
                    <stop offset="0" style="stop-color: rgb(var(--c-accent-strong))" />
                    <stop offset="1" style="stop-color: rgb(var(--c-accent-deep))" />
                </linearGradient>
            </defs>
            <g transform="scale(0.0547)" fill="url(#logo-tint)">
                <path d="M256 201.6c-20.4 0-86.2 119.3-76.2 139.4s142.5 19.9 152.4 0-55.7-139.4-76.2-139.4z" />
                <path d="M256 23.3c-61.6 0-259.8 359.4-229.6 420.1s429.3 60 459.2 0S317.6 23.3 256 23.3zm150.5 367.5c-19.6 39.3-281.1 39.8-300.9 0S215.7 99.9 256.1 99.9s169.9 251.6 150.4 290.9z" />
            </g>
            <text x="34" y="21" font-size="20" font-weight="600" fill="currentColor">
                Larafin
            </text>
        </svg>
    );
}
