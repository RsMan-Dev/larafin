import { For, Show, createSignal, onMount } from 'solid-js';
import { usePage } from '../../lib/inertia';
import type { SharedProps } from '../../types';
import { Items_userViews } from '../../api/apis/Items';
import type { View } from '../../api/types.gen';
import { itemHref } from '../../lib/items';
import Icon from '../atoms/Icon';
import NavEntry from '../molecules/NavEntry';
import Slot from '../../extensions/Slot';
import { t } from '../../lib/i18n';
import { logout } from './UserMenu';

const VIEW_ICONS: Record<string, string> = {
    movies: 'movie',
    tvshows: 'tv',
    boxsets: 'video_library',
    music: 'library_music',
    homevideos: 'video_library',
    photos: 'photo_library',
    livetv: 'live_tv',
};

/** The media views, fetched once per session. */
let views: Promise<View[]> | undefined;
const loadViews = () =>
    (views ??= Items_userViews().then(
        (r) => r.Items,
        () => {
            views = undefined;
            return [];
        },
    ));

/** Starts the modules of the extensions that draw into the side bar, before it opens: the menu's pointer or focus. */
export function preloadNav() {
    for (const c of usePage<SharedProps>().props.extensions) {
        if (!c.module || !c.slots.includes('nav.links') || document.querySelector(`link[href="${c.module}"]`)) continue;
        document.head.append(Object.assign(document.createElement('link'), { rel: 'modulepreload', href: c.module }));
    }
}

/** The client side bar: home, media, admin dashboard for admins, user. `opened` tells when it is seen: its extensions load then. */
export default function ClientNav(props: { opened?: () => boolean }) {
    const page = usePage<SharedProps>();
    const [mediaViews, setViews] = createSignal<View[]>([]);
    onMount(() => void loadViews().then(setViews));

    return (
        <>
            <NavEntry href="/web" icon="home" label={t('app.shell.home')} exact />
            <NavEntry href="/web?tab=favorites" icon="favorite" label={t('app.shell.favorites')} exact />
            <section>
                <h2 class="label px-4 pt-4 pb-1">{t('app.shell.media')}</h2>
                <For each={mediaViews()}>
                    {(view) => (
                        <NavEntry
                            href={view.CollectionType === 'livetv' ? '/web/livetv' : itemHref(view)}
                            icon={VIEW_ICONS[view.CollectionType ?? ''] ?? 'folder'}
                            label={view.Name}
                        />
                    )}
                </For>
            </section>
            <Slot name="nav.links" when={props.opened} />
            <Show when={page.props.is_admin}>
                <section>
                    <h2 class="label px-4 pt-4 pb-1">{t('app.shell.admin')}</h2>
                    <NavEntry href="/web/admin" icon="dashboard" label={t('adminui.layout.links.dashboard')} exact />
                </section>
            </Show>
            <section>
                <h2 class="label px-4 pt-4 pb-1">{t('app.shell.user')}</h2>
                <NavEntry href="/web/preferences" icon="settings" label={t('common.settings')} />
                <button type="button" class="menu-item" data-nav onClick={logout}>
                    <Icon name="logout" class="mr-4 text-muted" />
                    {t('app.shell.logout')}
                </button>
            </section>
        </>
    );
}
