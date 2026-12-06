import { localPref } from './components/organisms/Preferences/fields';

// Key sent for each input, as jellyfin-web's gamepadtokey does; nav.ts then moves the focus.
const KEYS: Record<string, [string, number]> = {
    a: ['Enter', 13],
    b: ['Escape', 27],
    left: ['ArrowLeft', 37],
    up: ['ArrowUp', 38],
    right: ['ArrowRight', 39],
    down: ['ArrowDown', 40],
};
const REPEAT = new Set(['left', 'up', 'right', 'down']);
const STICK = 0.75;
const REPEAT_MS = 200;

/** Inputs held down, keyed by `${pad index}:${input}`, with the time of their last keydown. */
const down = new Map<string, number>();
let running = false;

const enabled = (): boolean => localPref('enableGamepad', 'true') === 'true';

const inputs = (gp: Gamepad): Record<string, boolean> => {
    const [x = 0, y = 0] = gp.axes;
    const pressed = (i: number) => gp.buttons[i]?.pressed ?? false;
    return {
        a: pressed(0),
        b: pressed(1),
        up: pressed(12) || y < -STICK,
        down: pressed(13) || y > STICK,
        left: pressed(14) || x < -STICK,
        right: pressed(15) || x > STICK,
    };
};

const send = (type: 'keydown' | 'keyup', name: string) => {
    const [key, code] = KEYS[name];
    const e = new KeyboardEvent(type, { key, bubbles: true });
    // The constructor ignores keyCode, so it is forced on the instance.
    Object.defineProperty(e, 'keyCode', { value: code });
    (document.activeElement ?? document.body).dispatchEvent(e);
    if (type === 'keyup' && name === 'a' && !e.defaultPrevented) (document.activeElement as HTMLElement | null)?.click();
};

const poll = (gp: Gamepad) => {
    const now = performance.now();
    for (const [name, on] of Object.entries(inputs(gp))) {
        const id = `${gp.index}:${name}`;
        const last = down.get(id);
        if (!on) {
            if (last !== undefined) {
                down.delete(id);
                send('keyup', name);
            }
        } else if (last === undefined) {
            down.set(id, now);
            send('keydown', name);
        } else if (REPEAT.has(name) && now - last >= REPEAT_MS) {
            down.set(id, now);
            send('keydown', name);
        }
    }
};

const stop = () => {
    running = false;
    for (const id of down.keys()) send('keyup', id.split(':')[1]);
    down.clear();
};

const frame = () => {
    const pads = [...navigator.getGamepads()].filter((gp): gp is Gamepad => gp !== null);
    if (!pads.length || !enabled()) return stop();
    if (!document.hidden) pads.forEach(poll);
    requestAnimationFrame(frame);
};

/** Gamepad buttons and the left stick as keys, once a pad is connected and the preference is on. */
export function installGamepad(): void {
    if (!navigator.getGamepads) return;
    window.addEventListener('gamepadconnected', () => {
        if (running || !enabled()) return;
        running = true;
        requestAnimationFrame(frame);
    });
}
