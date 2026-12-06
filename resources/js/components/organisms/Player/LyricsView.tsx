import { For, Show, createEffect, createMemo, createResource, on } from 'solid-js';
import { api } from '../../../lib/api';
import { player } from '../../../player/controller';
import { nowPlaying } from '../../../player/nowplaying';
import { sendState } from '../../../player/target';

type Line = { Text: string; Start?: number };
type Lyrics = { Lyrics: Line[] };

// Auto-scroll: 'instant' once on the first line shown, then 'smooth', 'off' after a manual scroll.
type Scroll = 'instant' | 'smooth' | 'off';

export default function LyricsView(props: { itemId: string; compact?: boolean }) {
    const [lyrics] = createResource(
        () => props.itemId,
        (id) => api<Lyrics>(`/Audio/${id}/Lyrics`).catch(() => ({ Lyrics: [] }) as Lyrics),
    );
    const lines = () => lyrics()?.Lyrics ?? [];
    const synced = () => lines()[0]?.Start != null;
    const rows: HTMLElement[] = [];
    let scroll: Scroll = 'instant';

    // The line sung now: the last one whose Start has passed (ticks, like the position).
    const active = createMemo(() => {
        if (!synced()) return -1;
        const pos = nowPlaying().positionTicks;
        let at = -1;
        lines().forEach((l, n) => l.Start != null && l.Start <= pos && (at = n));
        return at;
    });

    createEffect(
        on(active, (i) => {
            const el = rows[i];
            if (scroll === 'off' || !el) return;
            const behavior = scroll;
            scroll = 'smooth';
            try {
                el.scrollIntoView({ block: 'center', behavior } as ScrollIntoViewOptions);
            } catch {
                el.scrollIntoView();
            }
        }),
    );

    const pick = (line: Line) => {
        scroll = 'smooth';
        if (line.Start == null) return;
        const np = nowPlaying();
        if (np.remote) void sendState('Seek', line.Start);
        else player.seek(line.Start);
        if (!np.paused) return;
        if (np.remote) void sendState('Unpause');
        else player.unpause();
    };

    const manual = () => (scroll = 'off');
    const keys = (e: KeyboardEvent) => e.key === 'ArrowUp' || e.key === 'ArrowDown' ? manual() : undefined;

    return (
        <Show when={lyrics()}>
            <div
                class={props.compact ? 'max-h-80 overflow-y-auto p-2 text-base' : 'overflow-y-auto p-8 text-center text-xl'}
                onWheel={manual}
                onTouchMove={manual}
                onKeyDown={keys}
            >
                <Show when={lines().length} fallback={<p class="text-muted">Aucune parole</p>}>
                    <For each={lines()}>
                        {(line, i) => (
                            <button
                                type="button"
                                data-nav
                                ref={(el) => (rows[i()] = el)}
                                class={`bare focusable block w-full rounded px-2 py-1 text-left ${i() === active() ? 'font-semibold text-white' : 'text-soft'} ${props.compact ? '' : 'text-center'}`}
                                onClick={() => pick(line)}
                            >
                                {line.Text || ' '}
                            </button>
                        )}
                    </For>
                </Show>
            </div>
        </Show>
    );
}
