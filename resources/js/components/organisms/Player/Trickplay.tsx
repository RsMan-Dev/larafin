import { authToken } from '../../../lib/api';

export type TrickInfo = { Width: number; Height: number; TileWidth: number; TileHeight: number; Interval: number; ThumbnailCount?: number };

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

const sheetUrl = (id: string, info: TrickInfo, index: number) =>
    `/Videos/${id.replace(/-/g, '')}/Trickplay/${info.Width}/${index}.jpg?ApiKey=${encodeURIComponent(authToken())}`;

const held = new Set<HTMLImageElement>();

/** Loads and decodes the sheets one after the other, so hovering the bar never waits on a fetch or a decode. Returns its stop. */
export function preloadSheets(id: string, info: TrickInfo): () => void {
    const count = Math.ceil((info.ThumbnailCount ?? 0) / (info.TileWidth * info.TileHeight));
    const mine: HTMLImageElement[] = [];
    let stopped = false;
    (async () => {
        for (let i = 0; i < count && !stopped; i++) {
            const img = new Image(); // kept alive: a dropped image frees its decoded bitmap
            img.src = sheetUrl(id, info, i);
            held.add(img);
            mine.push(img);
            await img.decode?.().catch(() => {}); // Image.decode is Chrome 64+: absent on 61, the sheet then decodes at first paint
        }
    })();
    return () => {
        stopped = true;
        mine.forEach((img) => held.delete(img));
    };
}

/** The thumbnail of the tile holding `seconds`: one box whose background is moved, never re-created. */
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
                'background-image': `url(${sheetUrl(props.id, props.info, pos().index)})`,
                'background-position': `-${pos().x}px -${pos().y}px`,
            }}
        />
    );
}
