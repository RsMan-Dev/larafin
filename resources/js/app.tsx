// reset, then app.css (tokens, base, atoms, molecules), then utilities: source order replaces @layer, unknown to old WebViews
import '../css/base/reset.css';
import 'uno:preflights.css';
import '../css/app.css';
import 'uno:shortcuts.css';
import 'uno:default.css';
import { applyAppearance, isTv } from './hooks/appearance';
import { setPrefsUser } from './lib/prefs';
import type { SharedProps } from './types';
import { loadPage } from './lib/routes';
import { start } from './lib/inertia';
import { onSocket } from './player/bus';

// Only what this device needs is grafted: TV remote keys, a gamepad once one connects, the Android app's bridge.
if (isTv()) void import('./input/tvKeys');
addEventListener('gamepadconnected', () => void import('./input/gamepad').then((m) => m.startGamepad()));
// The app injects its shell after the page script, and the socket (notifications, remote control) can wait for the first page.
addEventListener('load', () => {
    if (window.NativeShell) void import('./platform/native').then((m) => m.install());
    void import('./components/organisms/Notifications/notifications').then((m) => m.initNotifications());
});

// Extensions load after the first render, and only where some exist; the server announces every change.
const extensions = (clients: SharedProps['extensions']) => void import('./extensions/host').then((m) => m.load(clients));
onSocket('ExtensionsChanged', extensions);
let extended = false;

// Set the look, read from the incoming page's user settings, before it mounts.
void start(document.getElementById('app')!, async (name, page) => {
    const Page = await loadPage(name);
    const shared = page.props as unknown as SharedProps;
    document.documentElement.dataset.theme = shared.theme;
    setPrefsUser(shared.api?.user_id);
    applyAppearance(name);
    const clients = shared.extensions ?? [];
    // Their calls need the signed-in user: the login page waits for the next one.
    if (!extended && clients.length && shared.api?.user_id) {
        extended = true;
        if (document.readyState === 'complete') extensions(clients);
        else addEventListener('load', () => extensions(clients));
    }
    return Page;
});
