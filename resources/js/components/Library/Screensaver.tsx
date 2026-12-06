import { createSignal, onCleanup, onMount, Show } from 'solid-js';
import banner from '../../../images/banner.png';
import { api, userId } from '../../api';
import type { ItemsResult } from '../../types';
import { localPref } from '../Preferences/fields';

type Mode = 'none' | 'backdrop' | 'logo';
type Slide = { url: string; name: string };

const EVENTS = ['keydown', 'pointerdown', 'click', 'wheel', 'touchstart'];
const POLL_MS = 5000;

/** A browser-local delay in ms, or the default when the value is not a number of at least `min`. */
const seconds = (key: string, def: number, min: number) => {
    const n = Number(localPref(key, String(def)));
    return (n >= min ? n : def) * 1000;
};

/** Accepts both the reference spelling (backdropscreensaver) and the larafin one (backdrop). */
const mode = (): Mode => {
    const v = localPref('screensaver', 'none');
    return v.startsWith('backdrop') ? 'backdrop' : v.startsWith('logo') ? 'logo' : 'none';
};

async function loadSlides(): Promise<Slide[]> {
    const res = await api<ItemsResult>(`/Users/${userId()}/Items`, {
        query: {
            ImageTypes: 'Backdrop',
            EnableImageTypes: 'Backdrop',
            IncludeItemTypes: 'Movie,Series,MusicArtist',
            SortBy: 'Random',
            Recursive: true,
            Fields: 'Taglines',
            ImageTypeLimit: 10,
            Limit: 200,
        },
    });
    return res.Items.flatMap((i) => {
        const tags = i.BackdropImageTags ?? [];
        if (!tags.length) return [];
        const n = Math.floor(Math.random() * tags.length);
        return [{ url: `/Items/${i.Id}/Images/Backdrop/${n}?maxWidth=1920&tag=${tags[n]}`, name: i.Name }];
    });
}

/** The screensaver: after the idle delay, a full-screen backdrop slideshow or the drifting logo, until any input. */
export default function Screensaver() {
    const [active, setActive] = createSignal(false);
    const [kind, setKind] = createSignal<'logo' | 'backdrop'>('logo');
    const [pos, setPos] = createSignal<[number, number]>([40, 40]);
    const [layers, setLayers] = createSignal<(Slide | undefined)[]>([undefined, undefined]);
    const [front, setFront] = createSignal(0);
    let lastInput = Date.now();
    let lastStop = 0;
    let px = -1;
    let py = -1;
    let run = 0;
    let timer = 0;
    let poll = 0;
    let queue: Slide[] = [];
    let at = 0;

    const playing = () => [...document.querySelectorAll('video')].some((v) => !v.paused);
    const stamp = () => {
        lastStop = Date.now();
    };
    const stop = () => {
        if (!active()) return;
        run++;
        setActive(false);
        clearInterval(timer);
        document.body.style.overflow = '';
    };
    const wake = () => {
        lastInput = Date.now();
        stop();
    };
    // A pointermove without any displacement is not user activity.
    const onMove = (e: PointerEvent) => {
        if (e.clientX === px && e.clientY === py) return;
        px = e.clientX;
        py = e.clientY;
        wake();
    };

    const logo = () => {
        setKind('logo');
        const move = () => setPos([5 + Math.random() * 70, 5 + Math.random() * 80]);
        move();
        timer = window.setInterval(move, 8000);
    };
    const next = () => {
        const back = front() ^ 1;
        const slide = queue[at++ % queue.length];
        setLayers((l) => l.map((s, i) => (i === back ? slide : s)));
        setFront(back);
        new Image().src = queue[at % queue.length].url;
    };
    const slideshow = (list: Slide[]) => {
        setKind('backdrop');
        queue = list;
        at = 0;
        setLayers([undefined, undefined]);
        setFront(1);
        next();
        timer = window.setInterval(next, seconds('backdropScreensaverInterval', 5, 1));
    };
    const start = () => {
        const id = ++run;
        setActive(true);
        document.body.style.overflow = 'hidden';
        if (mode() !== 'backdrop') return logo();
        loadSlides().then(
            (list) => {
                if (id !== run) return;
                if (list.length) slideshow(list);
                else logo();
            },
            () => {
                if (id === run) logo();
            },
        );
    };
    const check = () => {
        if (active() || mode() === 'none' || playing()) return;
        const delay = seconds('screensaverTime', 180, 5);
        const now = Date.now();
        if (now - lastInput >= delay && now - lastStop >= delay) start();
    };

    onMount(() => {
        EVENTS.forEach((e) => window.addEventListener(e, wake, { passive: true }));
        window.addEventListener('pointermove', onMove, { passive: true });
        document.addEventListener('pause', stamp, true);
        document.addEventListener('ended', stamp, true);
        poll = window.setInterval(check, POLL_MS);
        onCleanup(() => {
            EVENTS.forEach((e) => window.removeEventListener(e, wake));
            window.removeEventListener('pointermove', onMove);
            document.removeEventListener('pause', stamp, true);
            document.removeEventListener('ended', stamp, true);
            clearInterval(poll);
            stop();
        });
    });

    return (
        <Show when={active()}>
            <div class="fixed inset-0 z-[100] overflow-hidden bg-black">
                <Show
                    when={kind() === 'logo'}
                    fallback={
                        <>
                            {[0, 1].map((i) => (
                                <img
                                    src={layers()[i]?.url}
                                    alt=""
                                    class="absolute inset-0 h-full w-full object-cover transition-opacity duration-[240ms]"
                                    style={{ opacity: front() === i ? 1 : 0 }}
                                />
                            ))}
                            <span class="absolute bottom-4 left-4 rounded bg-black/60 px-3 py-1 text-lg text-white">
                                {layers()[front()]?.name}
                            </span>
                        </>
                    }
                >
                    <img
                        src={banner}
                        alt=""
                        class="absolute left-0 top-0 h-16 w-auto transition-transform duration-[8000ms] ease-linear"
                        style={{ transform: `translate(${pos()[0] * 0.01 * innerWidth}px, ${pos()[1] * 0.01 * innerHeight}px)` }}
                    />
                </Show>
            </div>
        </Show>
    );
}
