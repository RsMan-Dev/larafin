import { createEffect, createSignal, Show } from 'solid-js';
import { Link, router, usePage } from '../../lib/inertia';
import type { SharedProps } from '../../types';
import Icon from '../atoms/Icon';
import { t } from '../../lib/i18n';

export const logout = () => {
    if (window.NativeShell) void import('../../platform/native').then((m) => m.forget());
    router.post('/web/logout');
};

/** Header button of the account: its menu, as Jellyfin's user menu. */
export default function UserMenu() {
    const page = usePage<SharedProps>();
    const [open, setOpen] = createSignal(false);
    const close = () => setOpen(false);
    let btn!: HTMLButtonElement;
    let menu: HTMLDivElement | undefined;

    createEffect(() => open() && queueMicrotask(() => menu?.querySelector<HTMLElement>('[data-nav]')?.focus()));

    return (
        <div class="relative ml-1 mr-4">
            <button
                type="button"
                ref={btn}
                class="focusable grid h-8 w-8 place-items-center rounded-full border border-line"
                data-nav
                aria-haspopup="menu"
                aria-expanded={open()}
                aria-label={t('app.shell.account')}
                onClick={() => setOpen(!open())}
            >
                <Icon name="person" size={20} />
            </button>
            <Show when={open()}>
                <button type="button" tabIndex={-1} aria-label={t('common.close')} class="bare fixed inset-0 z-50" onClick={close} />
                <div
                    ref={(el) => (menu = el)}
                    class="popover anim-pop absolute top-full right-0 z-50 mt-2 w-64"
                    role="menu"
                    // Escape is handled here, before nav.ts closes the layer and loses the focus.
                    onKeyDown={(e) => {
                        if (e.key !== 'Escape' && e.key !== 'Backspace') return;
                        e.stopPropagation();
                        close();
                        btn.focus();
                    }}
                    onClick={(e) => (e.target as Element).closest('a,button') && close()}
                >
                    <Link href="/web/preferences" class="menu-item" data-nav role="menuitem">
                        <Icon name="settings" class="mr-3 text-muted" />
                        {t('common.settings')}
                    </Link>
                    <Show when={page.props.is_admin}>
                        <Link href="/web/admin" class="menu-item" data-nav role="menuitem">
                            <Icon name="dashboard" class="mr-3 text-muted" />
                            {t('adminui.layout.links.dashboard')}
                        </Link>
                        <Link href="/web/admin/metadata" class="menu-item" data-nav role="menuitem">
                            <Icon name="edit_note" class="mr-3 text-muted" />
                            {t('adminui.layout.links.metadata')}
                        </Link>
                    </Show>
                    <Link href="/web/preferences/quickconnect" class="menu-item" data-nav role="menuitem">
                        <Icon name="key" class="mr-3 text-muted" />
                        {t('prefs.menu.quickConnect')}
                    </Link>
                    <div class="my-2 border-t border-line" />
                    <button type="button" class="menu-item" data-nav role="menuitem" onClick={logout}>
                        <Icon name="logout" class="mr-3 text-muted" />
                        {t('app.shell.logout')}
                    </button>
                </div>
            </Show>
        </div>
    );
}
