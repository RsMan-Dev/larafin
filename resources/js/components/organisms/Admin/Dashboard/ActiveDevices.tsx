import { For, createResource } from 'solid-js';
import { createTimer } from '@solid-primitives/timer';
import { Dashboard_sessions } from '../../../../api/apis/Dashboard';
import { message } from '../../../../lib/errors';
import { Link } from '../../../../lib/inertia';
import { t } from '../../../../lib/i18n';
import Alert from '../../../atoms/Alert';

/** Devices playing something, refreshed every 10 s. */
export default function ActiveDevices() {
    const [sessions, { refetch }] = createResource(() => Dashboard_sessions());
    createTimer(() => void refetch(), 10_000, setInterval);
    const playing = () => (sessions() ?? []).filter((s) => s.NowPlayingItem);
    return (
        <section class="dashboard-card h-full">
            <h2 class="section-title">{t('admin.dashboard.activeDevices')}</h2>
            <Alert text={sessions.error && message(sessions.error)} />
            <ul class="grid gap-4">
                <For each={playing()} fallback={<li class="text-muted">{t('admin.dashboard.noActiveDevice')}</li>}>
                    {(s) => (
                        <li class="grid gap-1">
                            <p class="font-medium">
                                {s.UserName} · {s.DeviceName}
                            </p>
                            <p class="truncate text-sm">{s.NowPlayingItem?.Name}</p>
                            <div class="h-1 rounded bg-white/10">
                                <div
                                    class="h-1 rounded bg-accent"
                                    style={{ width: `${s.NowPlayingItem?.RunTimeTicks ? Math.min(100, ((s.PlayState?.PositionTicks ?? 0) / s.NowPlayingItem.RunTimeTicks) * 100) : 0}%` }}
                                />
                            </div>
                        </li>
                    )}
                </For>
            </ul>
            <Link href="/web/admin/devices" class="btn mt-4" data-nav>
                {t('admin.dashboard.manageDevices')}
            </Link>
        </section>
    );
}
