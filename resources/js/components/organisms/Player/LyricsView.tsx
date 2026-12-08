import { For, Show, createEffect, createMemo, createResource, on } from 'solid-js';
import { Music_lyrics } from '../../../api/apis/Music';
import type { LyricLine } from '../../../api/types.gen';
import { player } from '../../../player/controller';
import { nowPlaying } from '../../../player/nowplaying';
import { sendState } from '../../../player/target';
import { t } from '../../../lib/i18n';

// Auto-scroll: 'instant' once on the first line shown, then 'smooth', 'off' after a manual scroll.
type Scroll = 'instant' | 'smooth' | 'off';

export default function LyricsView(props: { itemId: string; compact?: boolean }) {
    const [lyrics] = createResource(
        () => props.itemId,
        (id) => Music_lyrics({ path: { itemId: id } }).catch(() => undefined),
    );
    const lines = () => lyrics()?.Lyrics ?? [];
    const rows: HTMLElement[] = [];
    let scroll: Scroll = 'instant';

    // The line sung now: the last one whose Start has passed (ticks, like the position).
    const active = createMemo(() => {
        if (lines()[0]?.Start == null) return -1;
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

    const pick = (line: LyricLine) => {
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

    return (
        <Show when={lyrics()}>
            <div
                class={props.compact ? 'max-h-80 overflow-y-auto p-2 text-base' : 'overflow-y-auto p-8 text-center text-xl'}
                onWheel={manual}
                onTouchMove={manual}
                onKeyDown={(e) => (e.key === 'ArrowUp' || e.key === 'ArrowDown' ? manual() : undefined)}
            >
                {lines().length > 0 ? (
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
                ) : (
                    <p class="text-muted">{t('player.lyrics.none')}</p>
                )}
            </div>
        </Show>
    );
}
