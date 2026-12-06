import { createEffect, createResource, createSignal, on, onCleanup, onMount, Show } from 'solid-js';
import { authToken } from '../api';
import Icon from '../components/Icon';
import Pager from '../components/Reader/Pager';
import { canDownload, loadSlides, photoUrl } from '../components/Reader/slides';

const SLIDE_MS = 3000;
const HIDE_AFTER_MS = 3000;

const button = 'focusable grid h-12 w-12 shrink-0 place-items-center rounded-full hover:bg-white/10';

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
        const timer = window.setTimeout(() => setIndex(index() + 1), SLIDE_MS);
        onCleanup(() => clearTimeout(timer));
    });

    // A manual page change stops the show, as Swiper's disableOnInteraction does.
    const go = (i: number) => {
        setPlaying(false);
        setIndex(i);
    };
    const togglePlay = () => setPlaying(!playing());
    const toggleFullscreen = () =>
        (document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen()).catch(
            () => undefined,
        );

    let hideTimer = 0;
    const wake = () => {
        setIdle(false);
        clearTimeout(hideTimer);
        hideTimer = window.setTimeout(() => setIdle(true), HIDE_AFTER_MS);
    };
    const onKey = (e: KeyboardEvent) => {
        wake();
        if (e.key === 'Escape') history.back();
        else if (e.key === ' ') {
            e.preventDefault();
            togglePlay();
        }
    };
    const onFullscreenChange = () => setFullscreen(Boolean(document.fullscreenElement));

    onMount(() => {
        wake();
        document.addEventListener('keydown', onKey);
        document.addEventListener('fullscreenchange', onFullscreenChange);
    });
    onCleanup(() => {
        clearTimeout(hideTimer);
        document.removeEventListener('keydown', onKey);
        document.removeEventListener('fullscreenchange', onFullscreenChange);
    });

    const hidden = () => (idle() ? 'invisible opacity-0' : '');

    return (
        <div class={`relative h-screen w-screen overflow-hidden bg-black ${idle() ? 'cursor-none' : ''}`} onPointerMove={wake}>
            <Pager
                items={slides()?.ids ?? []}
                index={index()}
                onIndex={go}
                render={(id) => <img src={photoUrl(id, width)} alt="" class="max-h-full max-w-full object-contain" />}
                controls={!idle()}
            />
            <div class={`absolute inset-x-0 top-0 flex items-center justify-end space-x-2 bg-gradient-to-b from-black/80 to-transparent px-3 pt-3 pb-10 transition-opacity ${hidden()}`}>
                <button type="button" data-nav aria-label={playing() ? 'Pause' : 'Lecture'} class={button} onClick={togglePlay}>
                    <Icon name={playing() ? 'pause' : 'play_arrow'} />
                </button>
                <Show when={download()}>
                    <a href={`/Items/${props.id}/Download?api_key=${encodeURIComponent(authToken())}`} download="" aria-label="Télécharger" data-nav class={button}>
                        <Icon name="download" />
                    </a>
                </Show>
                <Show when={canFullscreen}>
                    <button type="button" data-nav aria-label={fullscreen() ? 'Quitter le plein écran' : 'Plein écran'} class={button} onClick={toggleFullscreen}>
                        <Icon name={fullscreen() ? 'fullscreen_exit' : 'fullscreen'} />
                    </button>
                </Show>
                <button type="button" data-nav aria-label="Fermer" class={button} onClick={() => history.back()}>
                    <Icon name="close" />
                </button>
            </div>
            <Show when={count()}>
                <p class={`pointer-events-none absolute inset-x-0 bottom-3 text-center text-sm text-soft transition-opacity ${hidden()}`}>
                    {index() + 1} / {count()}
                </p>
            </Show>
        </div>
    );
}
