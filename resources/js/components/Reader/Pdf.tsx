import { createEffect, createSignal, on, onCleanup, onMount, Show } from 'solid-js';
import type { PDFDocumentProxy } from 'pdfjs-dist/legacy/build/pdf';
import Bar from './Bar';
import Icon from '../Icon';
import type { ReaderProps } from './base';
import { keyHandler } from '../Player/keys';
import type { KeyActions } from '../Player/keys';

const chevron = 'focusable pointer-events-auto grid h-[2.35rem] w-[2.35rem] place-items-center rounded-full bg-black/50 text-white disabled:opacity-40';
// Paging keys: arrows, PageUp/PageDown and the j/l pair of the video player.
const STEPS: Record<string, number> = { ArrowRight: 1, l: 1, PageDown: 1, ArrowLeft: -1, j: -1, PageUp: -1 };
const SWIPE_PX = 50;

// pdf.js is loaded on demand so the reader does not weigh on the main bundle.
export default function Pdf(props: ReaderProps) {
    const [total, setTotal] = createSignal(0);
    const [index, setIndex] = createSignal(0);
    const [failed, setFailed] = createSignal(false);
    const [fullscreen, setFullscreen] = createSignal(false);
    const cache = new Map<number, Promise<HTMLCanvasElement>>();
    let doc: PDFDocumentProxy | undefined;
    let alive = true;
    let host: HTMLDivElement | undefined;
    let downX = 0;

    const load = async () => {
        const [pdfjs, worker] = await Promise.all([
            import('pdfjs-dist/legacy/build/pdf'),
            import('pdfjs-dist/legacy/build/pdf.worker.min.js?url'),
        ]);
        pdfjs.GlobalWorkerOptions.workerSrc = worker.default;
        // isEvalSupported: false keeps PDF.js from evaluating code embedded in untrusted PDFs.
        const d = await pdfjs.getDocument({ url: props.src, isEvalSupported: false }).promise;
        if (!alive) {
            void d.destroy();
            return;
        }
        doc = d;
        setIndex(Math.max(0, Math.min(props.start, d.numPages - 1)));
        setTotal(d.numPages);
    };

    // Fit the page in the window, at device pixel density so text stays sharp on high-dpi screens.
    const render = async (i: number) => {
        const page = await doc!.getPage(i + 1);
        const dpr = window.devicePixelRatio || 1;
        const base = page.getViewport({ scale: 1 });
        const scale = Math.min(window.innerHeight / base.height, window.innerWidth / base.width) * dpr;
        const view = page.getViewport({ scale });
        const canvas = document.createElement('canvas');
        canvas.width = view.width;
        canvas.height = view.height;
        canvas.style.width = `${view.width / dpr}px`;
        canvas.style.height = `${view.height / dpr}px`;
        await page.render({ canvasContext: canvas.getContext('2d')!, viewport: view }).promise;
        return canvas;
    };

    // A failed render leaves the cache, so the next visit retries it.
    const pageCanvas = (i: number) => {
        if (!cache.has(i)) {
            const p = render(i);
            p.catch(() => cache.delete(i));
            cache.set(i, p);
        }
        return cache.get(i)!;
    };

    const show = async (i: number) => {
        const canvas = await pageCanvas(i);
        if (i !== index() || !host) return;
        host.textContent = '';
        host.appendChild(canvas);
        cache.forEach((_, k) => {
            if (Math.abs(k - i) > 1) cache.delete(k);
        });
        for (const k of [i - 1, i + 1]) if (k >= 0 && k < total()) pageCanvas(k);
    };

    // Index and total are set in that order by load(): the effect runs once, with the final page.
    createEffect(on([index, total], ([i, n]) => {
        if (n) void show(i);
    }));

    const go = (i: number) => {
        if (!total()) return;
        const next = Math.min(total() - 1, Math.max(0, i));
        if (next === index()) return;
        setIndex(next);
        props.onProgress(next);
    };

    const onResize = () => {
        cache.clear();
        if (total()) void show(index());
    };

    const onFullscreenChange = () => setFullscreen(Boolean(document.fullscreenElement));
    const toggleFullscreen = () => {
        if (document.fullscreenElement) void document.exitFullscreen();
        else void document.documentElement.requestFullscreen();
    };

    const actions: KeyActions = { Escape: () => props.onClose() };
    for (const key in STEPS) actions[key] = () => go(index() + STEPS[key]);
    const onKey = keyHandler(() => actions, () => undefined);

    onMount(() => {
        load().catch(() => setFailed(true));
        window.addEventListener('keydown', onKey);
        window.addEventListener('resize', onResize);
        document.addEventListener('fullscreenchange', onFullscreenChange);
    });
    onCleanup(() => {
        alive = false;
        void doc?.destroy();
        window.removeEventListener('keydown', onKey);
        window.removeEventListener('resize', onResize);
        document.removeEventListener('fullscreenchange', onFullscreenChange);
    });

    return (
        <div
            class="fixed inset-0 flex items-center justify-center overflow-hidden bg-black text-white"
            onPointerDown={(e) => (downX = e.clientX)}
            onPointerUp={(e) => {
                const dx = e.clientX - downX;
                if (Math.abs(dx) > SWIPE_PX) go(index() + (dx < 0 ? 1 : -1));
            }}
        >
            <Bar title={props.name} onClose={props.onClose}>
                <Show when={total()}>
                    <span class="shrink-0 text-sm tabular-nums">
                        {index() + 1} / {total()}
                    </span>
                </Show>
                <button
                    type="button"
                    data-nav
                    aria-label={fullscreen() ? 'Quitter le plein écran' : 'Plein écran'}
                    class="focusable flex h-12 w-12 max-sm:h-10 max-sm:w-10 shrink-0 items-center justify-center rounded-full hover:bg-white/10"
                    onClick={toggleFullscreen}
                >
                    <Icon name={fullscreen() ? 'fullscreen_exit' : 'fullscreen'} />
                </button>
            </Bar>
            <Show when={!total()}>
                <p class="text-lg">{failed() ? 'Impossible d’ouvrir ce document.' : 'Chargement…'}</p>
            </Show>
            <div ref={host} class="flex h-full w-full items-center justify-center" />
            <Show when={total()}>
                <button
                    type="button"
                    data-nav
                    aria-label="Précédent"
                    class={`${chevron} fixed left-2 top-1/2 -translate-y-1/2`}
                    disabled={index() === 0}
                    onClick={() => go(index() - 1)}
                >
                    <Icon name="chevron_left" />
                </button>
                <button
                    type="button"
                    data-nav
                    aria-label="Suivant"
                    class={`${chevron} fixed right-2 top-1/2 -translate-y-1/2`}
                    disabled={index() === total() - 1}
                    onClick={() => go(index() + 1)}
                >
                    <Icon name="chevron_right" />
                </button>
            </Show>
        </div>
    );
}
