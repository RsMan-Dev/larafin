// reset, then app.css (tokens, base, atoms, molecules), then utilities: source order replaces @layer, unknown to old WebViews
import '../css/base/reset.css';
import 'uno:preflights.css';
import '../css/app.css';
import 'uno:shortcuts.css';
import 'uno:default.css';
import { applyAppearance } from './appearance';
import { setApi } from './api';
import { announce, installNavigation } from './native';
import type { SharedProps } from './types';
import { loadPage } from './routes';
import { start } from './inertia';

installNavigation();
// The socket (notifications, remote control) starts beside the first page, not before it.
void import('./components/organisms/Notifications/notifications').then((m) => m.initNotifications());
void announce().catch(() => undefined);

// Pages fetch while their body runs: hand them the token and the look before they mount.
void start(document.getElementById('app')!, async (name, page) => {
    const Page = await loadPage(name);
    const shared = page.props as unknown as SharedProps;
    setApi(shared.api);
    document.documentElement.dataset.theme = shared.theme;
    applyAppearance(name);
    return Page;
});
