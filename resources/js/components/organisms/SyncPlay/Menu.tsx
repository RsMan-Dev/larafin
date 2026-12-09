import { usePage } from '../../../lib/inertia';
import { For, Show, createEffect, createResource, createSignal } from 'solid-js';
import { makeEventListener } from '@solid-primitives/event-listener';
import { loadUser } from '../Preferences/common';
import type { SharedProps } from '../../../types';
import Icon from '../../atoms/Icon';
import Settings from './Settings';
import { connect, disconnect, group, groups, join, notice, post } from './sync';
import { Syncplay_create, Syncplay_leave } from '../../../api/apis/Syncplay';
import { t } from '../../../lib/i18n';

/** The header's SyncPlay button and its menu; absent when the user's policy gives no access. */
export default function SyncPlayButton(props: { class: string }) {
    const page = usePage<SharedProps>();
    const [open, setOpen] = createSignal(false);
    const [settings, setSettings] = createSignal(false);
    const [access] = createResource(() => loadUser().then((u) => String(u.Policy.SyncPlayAccess ?? 'None'), () => 'None'));
    const [list, { refetch }] = createResource(open, (o) => (o ? groups() : []));

    let menu: HTMLDivElement | undefined;
    // Escape listens only while the menu is open; the first entry takes the focus.
    createEffect(() => {
        if (!open()) return;
        makeEventListener(window, 'keydown', (e) => e.key === 'Escape' && setOpen(false));
        queueMicrotask(() => menu?.querySelector<HTMLElement>('[data-nav]')?.focus());
    });
    const enabled = () => access() && access() !== 'None';
    createEffect(() => (enabled() && page.props.api ? connect(page.props.api.token) : disconnect()));
    const act = (fn: () => Promise<unknown>) => void fn().then(() => (setOpen(false), refetch()));

    return (
        <Show when={enabled()}>
            <button type="button" class={props.class} data-nav aria-label={t('app.syncplay.title')} onClick={() => setOpen(!open())}>
                <Icon name="groups" class={group() ? 'text-accent' : ''} />
            </button>
            {open() && (
                <>
                    <div class="fixed inset-0 z-50" onClick={() => setOpen(false)} />
                    <div ref={(el) => (menu = el)} class="popover anim-pop fixed top-[4.5rem] right-4 z-50 w-72" role="menu">
                        <Show
                            when={group()}
                            fallback={
                                <>
                                    <p class="px-3 py-1 text-xs text-muted">{t('app.syncplay.title')}</p>
                                    <For each={list()} fallback={<p class="px-3 py-2 text-sm text-muted">{t('app.syncplay.noGroup')}</p>}>
                                        {(g) => (
                                            <button type="button" class="menu-item" role="menuitem" data-nav onClick={() => act(() => join(g.GroupId))}>
                                                <Icon name="group" class="mr-3 text-muted" />
                                                <span class="truncate">{g.GroupName}</span>
                                                <span class="ml-auto pl-2 text-xs text-muted">{g.Participants.length}</span>
                                            </button>
                                        )}
                                    </For>
                                    {access() === 'CreateAndJoinGroups' && (
                                        <button type="button" class="menu-item" role="menuitem" data-nav onClick={() => act(() => post(Syncplay_create({ body: {} })))}>
                                            <Icon name="add" class="mr-3 text-muted" />
                                            {t('app.syncplay.create')}
                                        </button>
                                    )}
                                </>
                            }
                        >
                            {(g) => (
                                <>
                                    <p class="truncate px-3 pt-1 text-sm">{g().GroupName}</p>
                                    <p class="truncate px-3 pb-1 text-xs text-muted">{g().Participants.join(', ')}</p>
                                    <button type="button" class="menu-item" role="menuitem" data-nav onClick={() => (setOpen(false), setSettings(true))}>
                                        <Icon name="settings" class="mr-3 text-muted" />
                                        {t('common.settings')}
                                    </button>
                                    <button type="button" class="menu-item" role="menuitem" data-nav onClick={() => act(() => post(Syncplay_leave()))}>
                                        <Icon name="exit_to_app" class="mr-3 text-muted" />
                                        {t('app.syncplay.leave')}
                                    </button>
                                </>
                            )}
                        </Show>
                    </div>
                </>
            )}
            {settings() && <Settings onClose={() => setSettings(false)} />}
            <Show when={notice()}>
                <p class="anim-fade fixed bottom-6 left-1/2 z-50 -translate-x-1/2 rounded-lg bg-header px-4 py-2 text-sm shadow-xl" role="status">
                    {notice()}
                </p>
            </Show>
        </Show>
    );
}
