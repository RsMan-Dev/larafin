export const BITRATES = [
    { name: '120 Mbps', bitrate: 120000000 },
    { name: '80 Mbps', bitrate: 80000000 },
    { name: '60 Mbps', bitrate: 60000000 },
    { name: '40 Mbps', bitrate: 40000000 },
    { name: '20 Mbps', bitrate: 20000000 },
    { name: '15 Mbps', bitrate: 15000000 },
    { name: '10 Mbps', bitrate: 10000000 },
    { name: '8 Mbps', bitrate: 8000000 },
    { name: '6 Mbps', bitrate: 6000000 },
    { name: '4 Mbps', bitrate: 4000000 },
    { name: '3 Mbps', bitrate: 3000000 },
    { name: '1.5 Mbps', bitrate: 1500000 },
    { name: '720 kbps', bitrate: 720000 },
    { name: '420 kbps', bitrate: 420000 },
];

/** Auto (0) first, then the bitrates not above the video's own; the active one is the highest not above `current`. */
export function qualityOptions(videoBitRate: number, current: number): { label: string; bitrate: number; active: boolean }[] {
    const list = BITRATES.filter((b) => !videoBitRate || b.bitrate <= videoBitRate);
    // BITRATES is descending, so the first match is the highest.
    const top = current ? list.find((b) => b.bitrate <= current)?.bitrate : undefined;
    return [
        { label: 'Auto', bitrate: 0, active: current === 0 },
        ...list.map((b) => ({ label: b.name, bitrate: b.bitrate, active: b.bitrate === top })),
    ];
}

export const ASPECTS = [
    { id: 'auto', label: 'Auto' },
    { id: 'cover', label: 'Remplir (rogner)' },
    { id: 'fill', label: 'Étirer' },
];

/** The CSS object-fit of the video; `auto` leaves the browser's default. */
export function applyAspect(video: HTMLVideoElement, id: string) {
    video.style.objectFit = id === 'auto' ? '' : id;
}

export const REPEATS: { id: 'none' | 'all' | 'one'; label: string }[] = [
    { id: 'none', label: 'Aucun' },
    { id: 'all', label: 'Répéter tous les médias en boucle' },
    { id: 'one', label: 'Répéter ce média en boucle' },
];
