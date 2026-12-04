import { Show } from 'solid-js';

export type Paged<T> = { Items: T[]; TotalRecordCount: number; StartIndex: number };

export type ActivityEntry = {
    Id: number;
    Name: string;
    ShortOverview: string;
    Date: string;
    Severity: string;
    UserId: string;
};

export const SEVERITY_ICON: Record<string, string> = { Information: 'notifications', Warning: 'warning', Error: 'error' };

export const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

const UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
    ['day', 86400],
    ['hour', 3600],
    ['minute', 60],
    ['second', 1],
];
const rtf = new Intl.RelativeTimeFormat('fr', { numeric: 'auto' });

/** « il y a 2 minutes », « hier » from a UTC date sent by the server. */
export function relative(iso: string): string {
    const s = Math.round((Date.parse(iso) - Date.now()) / 1000);
    const [unit, size] = UNITS.find(([, n]) => Math.abs(s) >= n) ?? UNITS[3];
    return rtf.format(Math.round(s / size), unit);
}

/** The error band: small and red, never silent. */
export function Notice(props: { text?: string | null }) {
    return (
        <Show when={props.text}>
            <p role="alert" class="mb-4 rounded-lg bg-red-500/15 px-4 py-2 text-sm text-red-200">
                {props.text}
            </p>
        </Show>
    );
}
