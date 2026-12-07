import type { Entry } from '../../../lib/items';
import type { MenuContext, Outcome } from '.';

// The menu and its commands are a chunk of their own, loaded the first time a menu opens.
export const loadItemMenu = () => import('.');
export const openItemMenu = (item: Entry, ctx?: MenuContext): Promise<Outcome> =>
    loadItemMenu().then((m) => m.openItemMenu(item, ctx));
