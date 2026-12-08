import { locale } from '../../../lib/i18n';

export type Paged<T> ={ Items: T[]; TotalRecordCount: number; StartIndex: number };

export type ActivityEntry = {
    Id: number;
    Name: string;
    ShortOverview: string;
    Date: string;
    Severity: string;
    UserId: string;
};

export const SEVERITY_ICON: Record<string, string> = { Information: 'notifications', Warning: 'warning', Error: 'error' };

const UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
    ['day', 86400],
    ['hour', 3600],
    ['minute', 60],
    ['second', 1],
];
/** « il y a 2 minutes », « hier » from a UTC date sent by the server. */
export function relative(iso: string): string {
    const s = Math.round((Date.parse(iso) - Date.now()) / 1000);
    const [unit, size] = UNITS.find(([, n]) => Math.abs(s) >= n) ?? UNITS[3];
    return new Intl.RelativeTimeFormat(locale(), { numeric: 'auto' }).format(Math.round(s / size), unit);
}
