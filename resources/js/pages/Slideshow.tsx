import { router } from '../lib/inertia';
import { makeEventListener } from '@solid-primitives/event-listener';
import { debounce } from '@solid-primitives/scheduled';
import { makeTimer } from '@solid-primitives/timer';
import { createEffect, createResource, createSignal, on, onMount, Show } from 'solid-js';
import { authToken } from '../lib/api';
import { t } from '../lib/i18n';
import Icon from '../components/atoms/Icon';
import Pager from '../components/organisms/Reader/Pager';
import { canDownload, loadSlides, photoUrl } from '../components/organisms/Reader/slides';

const SLIDE_MS = 3000;
const HIDE_AFTER_MS = 3000;


export default function Slideshow(props: { id: string }) {
    const [slides] = createResource(() => props.id, loadSlides);
    const [download] = createResource(canDownload);
    const [index, setIndex] = createSignal(0);
    const [playing, setPlaying] = createSignal(false);
    const [idle, setIdle] = createSignal(false);
    const [fullscreen, setFullscreen] = createSignal(false);
    const count = () => slides()?.ids.length ?? 0;
    const width = Math.round(screen.width * devicePixelRatio);
    const canFullscreen = 'requestFullscreen' in document.documentElement;

    createEffect(on(slides, (s) => s && (setIndex(s.start), setPlaying(s.auto))));
    // Each page waits its own delay; reaching the last page stops the show, as Swiper does.
    createEffect(() => {
        if (!playing()) return;
        if (index() >= count() - 1) return setPlaying(false);
        makeTimer(() => setIndex(index() + 1), SLIDE_MS, setTimeout);
    });

    const togglePlay = () => setPlaying(!playing());

    const hideLater = debounce(() => setIdle(true), HIDE_AFTER_MS);
    const wake = () => {
        setIdle(false);
        hideLater();
    };
    const onKey = (e: KeyboardEvent) => {
        wake();
        if (e.key === 'Escape') router.back();
        else if (e.key === ' ') {
            e.preventDefault();
            togglePlay();
        }
    };

    onMount(() => {
        wake();
        makeEventListener(document, 'keydown', onKey);
        makeEventListener(document, 'fullscreenchange', () => setFullscreen(Boolean(document.fullscreenElement)));
    });

    const hidden = () => (idle() ? 'invisible opacity-0' : '');

    return (
        <div class={`relative h-screen w-screen overflow-hidden bg-black ${idle() ? 'cursor-none' : ''}`} onPointerMove={wake}>
            {/* A manual page change stops the show, as Swiper's disableOnInteraction does. */}
            <Pager
                items={slides()?.ids ?? []}
                index={index()}
                onIndex={(i) => {
                    setPlaying(false);
                    setIndex(i);
                }}
                render={(id) => <img src={photoUrl(id, width)} alt="" class="max-h-full max-w-full object-contain" />}
                controls={!idle()}
            />
            <div class={`absolute inset-x-0 top-0 flex items-center justify-end space-x-2 bg-gradient-to-b from-black/80 to-transparent px-3 pt-3 pb-10 transition-opacity ${hidden()}`}>
                <button type="button" data-nav aria-label={playing() ? t('player.controls.pause') : t('player.controls.play')} class="icon h-12 w-12" onClick={togglePlay}>
                    <Icon name={playing() ? 'pause' : 'play_arrow'} />
                </button>
                <Show when={download()}>
                    <a href={`/Items/${props.id}/Download?ApiKey=${encodeURIComponent(authToken())}`} download="" aria-label={t('player.slideshow.download')} data-nav class="btn icon h-12 w-12">
                        <Icon name="download" />
                    </a>
                </Show>
                {canFullscreen && (
                    <button
                        type="button"
                        data-nav
                        aria-label={fullscreen() ? t('player.controls.exitFullscreen') : t('player.controls.fullscreen')}
                        class="icon h-12 w-12"
                        onClick={() => (document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen()).catch(() => undefined)}
                    >
                        <Icon name={fullscreen() ? 'fullscreen_exit' : 'fullscreen'} />
                    </button>
                )}
                <button type="button" data-nav aria-label={t('common.close')} class="icon h-12 w-12" onClick={() => router.back()}>
                    <Icon name="close" />
                </button>
            </div>
            {count() > 0 && (
                <p class={`pointer-events-none absolute inset-x-0 bottom-3 text-center text-sm text-soft transition-opacity ${hidden()}`}>
                    {index() + 1} / {count()}
                </p>
            )}
        </div>
    );
}
