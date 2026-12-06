import type { BaseItem } from '../../../types';
import type { MenuContext, Outcome } from '.';

// The menu and its commands are a chunk of their own, loaded the first time a menu opens.
export const loadItemMenu = () => import('.');
export const openItemMenu = (item: BaseItem, ctx?: MenuContext): Promise<Outcome> =>
    loadItemMenu().then((m) => m.openItemMenu(item, ctx));
