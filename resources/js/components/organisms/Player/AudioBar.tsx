import { Link } from '../../../lib/inertia';
import { Show, createEffect, createMemo, createSignal, on } from 'solid-js';
import { imageUrl } from '../../../lib/items';
import Icon from '../../atoms/Icon';
import { openItemMenu } from '../ItemMenu/open';
import { clock } from '../../../lib/time';
import { t } from '../../../lib/i18n';
import LyricsView from './LyricsView';
import QueueList from './QueueList';
import { audioElement, player, videoAttached } from '../../../player/controller';
import { createAirPlayRoute } from '../../../player/airplay';
import { googleCast, preloadCast } from '../../../player/cast';
import { createProtocolRoute } from '../../../player/protocols';
import { nowPlaying } from '../../../player/nowplaying';
import { connectRemote } from '../../../player/remote';
import RouteButtons from './RouteButtons';

type Panel = 'queue' | 'lyrics' | null;


/** The now-playing bar, shown on every page while something plays; it acts on the active player (local or remote). */
export default function AudioBar() {
    const np = createMemo(() => nowPlaying());
    const [panel, setPanel] = createSignal<Panel>(null);
    connectRemote();
    // AirPlay plays the local audio queue only: not a remote session's, nor a video page's (its OSD routes that element).
    const airPlay = createAirPlayRoute(() => audioElement);
    const google = createProtocolRoute(googleCast);
    const airPlayHere = () => !np().remote && !videoAttached();
    const routes = () => (airPlayHere() ? [google, airPlay] : [google]);
    // The Cast receivers are listed only once the sender has loaded: load it while something plays.
    createEffect(on(() => !!np().item, (playing) => playing && void preloadCast()));
    const toggle = (name: Panel) => setPanel(panel() === name ? null : name);

    return (
        <Show when={np().item}>
            {(song) => (
                <>
                <div class="h-24" />
                <section class="audio-bar fixed inset-x-0 bottom-0 z-40 bg-panel/95 text-sm shadow-xl"aria-label={t('player.controls.nowPlaying')}>
                    {panel() === 'queue' && <QueueList />}
                    {panel() === 'lyrics' && <LyricsView compact itemId={song().Id} />}
                    <input
                        type="range"
                        aria-label={t('player.controls.position')}
                        class="block h-2 w-full"
                        min="0"
                        max={np().runtimeTicks / 1e7 || 1}
                        step="1"
                        value={np().positionTicks / 1e7}
                        onInput={(e) => player.seek(Number(e.currentTarget.value) * 1e7)}
                    />
                    <div class="flex items-center px-3 py-1">
                        <Show when={imageUrl(song(), 'Primary', 96)}>{(src) => <img src={src()} alt="" class="mr-3 h-12 w-12 rounded object-cover" />}</Show>
                        <div class="min-w-0 flex-1">
                            <p class="truncate">{song().Name}</p>
                            <p class="truncate text-xs text-muted">
                                {(song().Artists as string[] | undefined)?.join(', ')} · {clock(np().positionTicks / 1e7)} / {clock(np().runtimeTicks / 1e7)}
                            </p>
                        </div>
                        <button type="button" data-nav class="icon" aria-label={t('player.controls.shuffle')} title={t('player.controls.shuffle')} onClick={player.toggleShuffle}>
                            <Icon name="shuffle" class={np().shuffled ? 'text-accent' : ''} />
                        </button>
                        <button type="button" data-nav class="icon" aria-label={t('common.previous')} title={t('common.previous')} onClick={player.previous}>
                            <Icon name="skip_previous" />
                        </button>
                        <button type="button" data-nav class="icon" aria-label={np().paused ? t('common.play') : t('player.controls.pause')} title={np().paused ? t('common.play') : t('player.controls.pause')} onClick={player.togglePause}>
                            <Icon name={np().paused ? 'play_arrow' : 'pause'} />
                        </button>
                        <button type="button" data-nav class="icon" aria-label={t('common.next')} title={t('common.next')} onClick={player.next}>
                            <Icon name="skip_next" />
                        </button>
                        <button type="button" data-nav class="icon" aria-label={t('player.controls.repeat')} onClick={player.cycleRepeat}>
                            <Icon name={np().repeat === 'one' ? 'repeat_one' : 'repeat'} class={np().repeat === 'none' ? '' : 'text-accent'} />
                        </button>
                        {song().HasLyrics && (
                            <button type="button" data-nav class="icon" aria-label={t('player.controls.lyrics')} onClick={() => toggle('lyrics')}>
                                <Icon name="lyrics" />
                            </button>
                        )}
                        <Link href="/web/lyrics" class="btn icon" aria-label={t('player.controls.lyricsPage')} data-nav>
                            <Icon name="open_in_new" />
                        </Link>
                        <button type="button" data-nav class="icon" aria-label={t('player.controls.queue')} onClick={() => toggle('queue')}>
                            <Icon name="queue_music" />
                        </button>
                        <Link href="/web/queue" class="btn icon" aria-label={t('player.controls.nowPlaying')} data-nav>
                            <Icon name="playlist_play" />
                        </Link>
                        <RouteButtons routes={routes()} class="icon" />
                        <button type="button" data-nav class="icon" aria-label={t('player.controls.more')} onClick={() => void openItemMenu(song(), { inList: true, siblings: np().queue })}>
                            <Icon name="more_vert" />
                        </button>
                        <button type="button" data-nav class="icon" aria-label={t('player.controls.stop')} onClick={player.stop}>
                            <Icon name="stop" />
                        </button>
                    </div>
                </section>
                </>
            )}
        </Show>
    );
}
