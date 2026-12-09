import { authToken } from '../../../lib/api';

export type TrickInfo = { Width: number; Height: number; TileWidth: number; TileHeight: number; Interval: number };

export type TrickSource = { Trickplay?: Record<string, Record<string, TrickInfo>> };

/** The trickplay resolution of an item, as jellyfin-web picks it: the largest one within 20 % of the screen width. */
export function pickTrick(item: TrickSource | null, sourceId: string): TrickInfo | null {
    const sets = item?.Trickplay;
    const widths = sets && (sets[sourceId.replace(/-/g, '')] ?? Object.values(sets)[0]);
    if (!widths) return null;
    const target = screen.width * (window.devicePixelRatio || 1) * 0.2;
    const list = Object.values(widths).sort((a, b) => a.Width - b.Width);
    return list.filter((t) => t.Width <= target).pop() ?? list[0] ?? null; // i18n-ignore
}

/** The thumbnail of the tile holding `seconds`, shown through a background image shifted to that tile. */
export function Thumb(props: { id: string; info: TrickInfo; seconds: number }) {
    const pos = () => {
        const { Width, Height, TileWidth, TileHeight, Interval } = props.info;
        const tile = Math.floor((props.seconds * 1000) / Interval);
        const within = tile % (TileWidth * TileHeight);
        return {
            index: Math.floor(tile / (TileWidth * TileHeight)),
            x: (within % TileWidth) * Width,
            y: Math.floor(within / TileWidth) * Height,
        };
    };
    return (
        <div
            class="shrink-0 overflow-hidden rounded bg-black"
            style={{
                width: `${props.info.Width}px`,
                height: `${props.info.Height}px`,
                'background-image': `url(/Videos/${props.id.replace(/-/g, '')}/Trickplay/${props.info.Width}/${pos().index}.jpg?ApiKey=${encodeURIComponent(authToken())})`,
                'background-position': `-${pos().x}px -${pos().y}px`,
            }}
        />
    );
}
