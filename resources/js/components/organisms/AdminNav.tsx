import { createResource, For, Show } from 'solid-js';
import { t } from '../../lib/i18n';
import { configurable, extensionsVersion, listExtensions, manifestText } from '../../lib/extensionsAdmin';
import NavEntry from '../molecules/NavEntry';
import Slot from '../../extensions/Slot';

const ADMIN_GROUPS: [string, [string, string, string][]][] = [
    ['app.shell.adminGroups.server', [
        ['/web/admin', 'adminui.layout.links.dashboard', 'dashboard'],
        ['/web/admin/general', 'adminui.layout.links.general', 'settings'],
        ['/web/admin/users', 'adminui.layout.links.users', 'group'],
        ['/web/admin/libraries', 'adminui.layout.links.libraries', 'video_library'],
        ['/web/admin/metadata', 'adminui.layout.links.metadata', 'edit_note'],
        ['/web/admin/playback', 'adminui.layout.links.playback', 'play_circle'],
    ]],
    ['app.shell.adminGroups.devices', [
        ['/web/admin/devices', 'adminui.layout.links.devices', 'devices'],
        ['/web/admin/activity', 'adminui.layout.links.activity', 'history'],
    ]],
    ['app.shell.adminGroups.livetv', [
        ['/web/admin/livetv', 'adminui.layout.links.livetv', 'live_tv'],
        ['/web/admin/livetv-dvr', 'adminui.layout.links.livetvDvr', 'fiber_manual_record'],
    ]],
    ['app.shell.adminGroups.advanced', [
        ['/web/admin/networking', 'adminui.layout.links.networking', 'lan'],
        ['/web/admin/keys', 'adminui.layout.links.keys', 'key'],
        ['/web/admin/backups', 'adminui.layout.links.backups', 'backup'],
        ['/web/admin/logs', 'adminui.layout.links.logs', 'article'],
        ['/web/admin/tasks', 'adminui.layout.links.tasks', 'schedule'],
    ]],
    ['app.shell.adminGroups.plugins', [
        ['/web/admin/extensions', 'adminui.layout.links.extensions', 'extension'],
    ]],
];

/** The admin side bar: every admin page, by group, then one entry per configurable extension (named as its settings: its own
 * page may carry the same name), then the `admin.links` slot
 * where an extension adds its own admin pages (a `menu-item` link to `/web/extensions/<id>/...`). */
export default function AdminNav() {
    const [exts] = createResource(extensionsVersion, () => listExtensions().catch(() => []));
    return (
        <>
            <For each={ADMIN_GROUPS}>
                {([title, links]) => (
                    <section>
                        <h2 class="label px-4 pt-4 pb-1">{t(title)}</h2>
                        <For each={links}>{([href, label, icon]) => <NavEntry href={href} icon={icon} label={t(label)} exact={href === '/web/admin' || href === '/web/admin/extensions'} />}</For>
                        <Show when={title === 'app.shell.adminGroups.plugins'}>
                            <For each={exts()?.filter(configurable)}>
                                {(e) => <NavEntry href={`/web/admin/extensions/${e.id}`} icon="tune" label={`${manifestText(e, 'manifest.name', e.name || e.id)} · ${t('common.settings')}`} />}
                            </For>
                        </Show>
                    </section>
                )}
            </For>
            <Slot name="admin.links" />
        </>
    );
}
