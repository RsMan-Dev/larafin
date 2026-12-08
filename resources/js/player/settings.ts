import { t } from '../lib/i18n';

export const BITRATES = [
    { value: 120, unit: 'mbps', bitrate: 120000000 },
    { value: 80, unit: 'mbps', bitrate: 80000000 },
    { value: 60, unit: 'mbps', bitrate: 60000000 },
    { value: 40, unit: 'mbps', bitrate: 40000000 },
    { value: 20, unit: 'mbps', bitrate: 20000000 },
    { value: 15, unit: 'mbps', bitrate: 15000000 },
    { value: 10, unit: 'mbps', bitrate: 10000000 },
    { value: 8, unit: 'mbps', bitrate: 8000000 },
    { value: 6, unit: 'mbps', bitrate: 6000000 },
    { value: 4, unit: 'mbps', bitrate: 4000000 },
    { value: 3, unit: 'mbps', bitrate: 3000000 },
    { value: 1.5, unit: 'mbps', bitrate: 1500000 },
    { value: 720, unit: 'kbps', bitrate: 720000 },
    { value: 420, unit: 'kbps', bitrate: 420000 },
];

/** Auto (0) first, then the bitrates not above the video's own; the active one is the highest not above `current`. */
export function qualityOptions(videoBitRate: number, current: number): { label: string; bitrate: number; active: boolean }[] {
    const list = BITRATES.filter((b) => !videoBitRate || b.bitrate <= videoBitRate);
    // BITRATES is descending, so the first match is the highest.
    const top = current ? list.find((b) => b.bitrate <= current)?.bitrate : undefined; // i18n-ignore
    return [
        { label: t('player.settings.auto'), bitrate: 0, active: current === 0 },
        ...list.map((b) => ({ label: t(`player.units.${b.unit}`, { value: b.value }), bitrate: b.bitrate, active: b.bitrate === top })),
    ];
}

export const ASPECTS = [
    { id: 'auto', key: 'player.settings.aspects.auto' },
    { id: 'cover', key: 'player.settings.aspects.cover' },
    { id: 'fill', key: 'player.settings.aspects.fill' },
];

/** The CSS object-fit of the video; `auto` leaves the browser's default. */
export function applyAspect(video: HTMLVideoElement, id: string) {
    video.style.objectFit = id === 'auto' ? '' : id;
}

export const REPEATS: { id: 'none' | 'all' | 'one'; key: string }[] = [
    { id: 'none', key: 'common.none' },
    { id: 'all', key: 'player.settings.repeats.all' },
    { id: 'one', key: 'player.settings.repeats.one' },
];
