import { Show, createSignal, onCleanup, onMount } from 'solid-js';
import { makeEventListener } from '@solid-primitives/event-listener';
import { makePersisted } from '@solid-primitives/storage';
import type { Book, Rendition } from 'epubjs';
import Bar from './Bar';
import Icon from '../Icon';
import Toc from './Toc';
import type { NavItem } from './Toc';
import type { ReaderProps } from './base';
import { loadDisplay } from '../Preferences/common';
import { userId } from '../../api';

const THEMES: Record<string, { color: string; background: string }> = {
    dark: { color: '#d8dadc', background: '#000' },
    sepia: { color: '#d8a262', background: '#000' },
    light: { color: '#000', background: '#fff' },
};
const THEME_ORDER = ['dark', 'sepia', 'light'];
const FONT_SIZES = ['x-small', 'small', 'medium', 'large', 'x-large'];

export default function Epub(props: ReaderProps) {
    let el!: HTMLDivElement;
    let book: Book | undefined;
    let rendition: Rendition | undefined;
    let gone = false;
    let rtl = false;
    const [ready, setReady] = createSignal(false);
    // A saved choice wins; until one is made, the book follows the app's theme (known once the book loads).
    const [storedTheme, setStoredTheme] = makePersisted(createSignal<string>(), {
        name: `larafin-${userId()}-epubTheme`,
        serialize: String,
        deserialize: (raw) => (THEME_ORDER.includes(raw) ? raw : undefined),
    });
    const [appTheme, setAppTheme] = createSignal('dark');
    const theme = () => storedTheme() ?? appTheme();
    const [storedFont, setStoredFont] = makePersisted(createSignal<string>(), {
        name: `larafin-${userId()}-epubFont`,
        serialize: String,
        deserialize: (raw) => (FONT_SIZES.includes(raw) ? raw : undefined),
    });
    const font = () => storedFont() ?? 'medium';
    const [toc, setToc] = createSignal<NavItem[]>([]);
    const [tocOpen, setTocOpen] = createSignal(false);

    const turn = (forward: boolean) => (forward !== rtl ? rendition?.next() : rendition?.prev());
    const keys: Record<string, () => void> = {
        ArrowRight: () => turn(true),
        l: () => turn(true),
        ArrowLeft: () => turn(false),
        j: () => turn(false),
        Escape: () => props.onClose(),
    };
    const onKey = (e: KeyboardEvent) => {
        const action = keys[e.key];
        if (!action) return;
        e.preventDefault();
        action();
    };

    const cycleTheme = () => {
        const next = THEME_ORDER[(THEME_ORDER.indexOf(theme()) + 1) % THEME_ORDER.length];
        setStoredTheme(next);
        rendition?.themes.select(next);
    };
    const sizeStep = (delta: number) => {
        const i = FONT_SIZES.indexOf(font()) + delta;
        if (i < 0 || i >= FONT_SIZES.length) return;
        setStoredFont(FONT_SIZES[i]);
        rendition?.themes.fontSize(FONT_SIZES[i]);
    };

    onMount(() => {
        makeEventListener(window, 'keydown', onKey);
        void import('epubjs').then(async ({ default: ePub }) => {
            if (gone) return;
            const b = ePub(props.src, { openAs: 'epub' });
            const r = b.renderTo(el, { width: '100%', height: '100%', flow: 'paginated' });
            book = b;
            rendition = r;
            for (const name of THEME_ORDER) r.themes.register(name, { body: THEMES[name] });
            // Swipe on the page content: the iframe has its own document, so the listeners go there.
            r.on('rendered', (_section: unknown, view: { document: Document }) => {
                let x = 0;
                // the bar listens on this window: pointer moves and taps over the page would never reach it
                const wake = () => window.dispatchEvent(new Event('pointermove'));
                view.document.addEventListener('pointermove', wake);
                view.document.addEventListener('pointerdown', wake);
                view.document.addEventListener('touchstart', (e) => (x = e.touches[0].clientX), { passive: true });
                view.document.addEventListener('touchend', (e) => {
                    const dx = e.changedTouches[0].clientX - x;
                    if (Math.abs(dx) > 50) turn(dx < 0);
                });
            });
            r.on('keydown', onKey);

            await b.ready;
            if (gone) return;
            // The typings omit the OPF direction attribute, which epubjs does expose.
            rtl = ((await b.loaded.metadata) as { direction?: string }).direction === 'rtl';
            b.loaded.navigation.then((nav) => setToc(nav.toc));
            const app = await loadDisplay().then((p) => p.CustomPrefs.appTheme, () => undefined);
            if (gone) return;
            setAppTheme(app === 'light' ? 'light' : 'dark');
            r.themes.select(theme());
            r.themes.fontSize(font());

            await b.locations.generate(1024);
            if (gone) return;
            r.on('relocated', (loc: { start: { cfi: string } }) =>
                props.onProgress(Math.round(b.locations.percentageFromCfi(loc.start.cfi) * 1000)),
            );
            await r.display(props.start > 0 ? b.locations.cfiFromPercentage(props.start / 1000) : undefined);
            setReady(true);
        });
    });

    onCleanup(() => {
        gone = true;
        rendition?.destroy();
        book?.destroy();
    });

    return (
        <div class="fixed inset-0 bg-black">
            <div ref={el} class={`h-full w-full ${ready() ? '' : 'opacity-0'}`} />
            <Bar title={props.name} onClose={props.onClose}>
                <button type="button" data-nav aria-label="Table des matières" class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10" onClick={() => setTocOpen(true)}>
                    <Icon name="toc" />
                </button>
                <button type="button" data-nav aria-label="Thème" class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10" onClick={cycleTheme}>
                    <Icon name="palette" />
                </button>
                <button type="button" data-nav aria-label="Texte plus petit" class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10" onClick={() => sizeStep(-1)}>
                    <Icon name="text_decrease" />
                </button>
                <button type="button" data-nav aria-label="Texte plus grand" class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10" onClick={() => sizeStep(1)}>
                    <Icon name="text_increase" />
                </button>
                <button type="button" data-nav aria-label="Plein écran" class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10" onClick={() => void document.documentElement.requestFullscreen?.()}>
                    <Icon name="fullscreen" />
                </button>
            </Bar>
            <button type="button" data-nav aria-label="Page précédente" class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10 fixed top-1/2 z-10 -translate-y-1/2 bg-black/40 left-2" onClick={() => turn(false)}>
                <Icon name="chevron_left" />
            </button>
            <button type="button" data-nav aria-label="Page suivante" class="btn icon h-12 w-12 max-sm:h-10 max-sm:w-10 fixed top-1/2 z-10 -translate-y-1/2 bg-black/40 right-2" onClick={() => turn(true)}>
                <Icon name="chevron_right" />
            </button>
            <Show when={tocOpen()}>
                <Toc
                    items={toc()}
                    onPick={(href) => void rendition?.display(href.replace(/^\.\.\//, ''))}
                    onClose={() => setTocOpen(false)}
                />
            </Show>
        </div>
    );
}
