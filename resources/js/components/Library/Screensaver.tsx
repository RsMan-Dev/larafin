import { createSignal, onCleanup, onMount, Show } from 'solid-js';
import banner from '../../../images/banner.png';
import { loadDisplay } from '../Preferences/common';

const IDLE_MS = 180_000;
const EVENTS = ['keydown', 'pointerdown', 'pointermove', 'wheel', 'touchstart'];

/** The "logo" screensaver: after three idle minutes the logo drifts across a black screen until any input. */
export default function Screensaver() {
    const [active, setActive] = createSignal(false);
    const [pos, setPos] = createSignal<[number, number]>([40, 40]);
    let idle = 0;
    let drift = 0;
    let enabled = false;

    const playing = () => [...document.querySelectorAll('video')].some((v) => !v.paused);
    const arm = () => {
        clearTimeout(idle);
        if (active()) {
            setActive(false);
            clearInterval(drift);
        }
        if (enabled) idle = window.setTimeout(start, IDLE_MS);
    };
    const start = () => {
        if (playing()) return arm();
        setActive(true);
        const move = () => setPos([5 + Math.random() * 70, 5 + Math.random() * 80]);
        move();
        drift = window.setInterval(move, 8000);
    };

    onMount(() => {
        void loadDisplay().then((prefs) => {
            enabled = prefs.CustomPrefs.screensaver === 'logo';
            arm();
        }, () => undefined);
        EVENTS.forEach((e) => window.addEventListener(e, arm, { passive: true }));
        onCleanup(() => {
            EVENTS.forEach((e) => window.removeEventListener(e, arm));
            clearTimeout(idle);
            clearInterval(drift);
        });
    });

    return (
        <Show when={active()}>
            <div class="fixed inset-0 z-[100] bg-black">
                <img
                    src={banner}
                    alt=""
                    class="absolute left-0 top-0 h-16 w-auto transition-transform duration-[8000ms] ease-linear"
                    style={{ transform: `translate(${pos()[0] * 0.01 * innerWidth}px, ${pos()[1] * 0.01 * innerHeight}px)` }}
                />
            </div>
        </Show>
    );
}
