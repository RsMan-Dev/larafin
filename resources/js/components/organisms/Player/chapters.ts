import type { BaseItem } from '../../../types';

export type Chapter = { Name?: string; StartPositionTicks: number; ImageTag?: string };

// Jellyfin's "previous" goes back to the chapter before the current one unless we are within 10 s of its start.
const PREVIOUS_MARGIN_TICKS = 100_000_000;

export function chaptersOf(item: BaseItem | null): Chapter[] {
    return ((item?.Chapters ?? []) as Chapter[]);
}

export function nextChapterStart(list: Chapter[], ticks: number): number | null {
    return list.find((c) => c.StartPositionTicks > ticks)?.StartPositionTicks ?? null;
}

export function previousChapterStart(list: Chapter[], ticks: number): number | null {
    const limit = Math.max(0, ticks - PREVIOUS_MARGIN_TICKS);
    const before = list.filter((c) => c.StartPositionTicks <= limit);
    return before.length ? before[before.length - 1].StartPositionTicks : null;
}
