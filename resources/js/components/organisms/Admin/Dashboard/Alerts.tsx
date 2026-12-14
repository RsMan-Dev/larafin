import { For, Show, createResource } from 'solid-js';
import { Dashboard_activity } from '../../../../api/apis/Dashboard';
import { t } from '../../../../lib/i18n';
import Icon from '../../../atoms/Icon';
import { SEVERITY_ICON, relative } from '../shared';

/** The last 5 server errors of the activity log; hidden when there is none. */
export default function Alerts() {
    const [alerts] = createResource(() => Dashboard_activity({ query: { limit: 5, hasUserId: false, severity: 'Error' } }));
    return (
        <Show when={alerts()?.Items.length}>
            <section class="dashboard-card">
                <h2 class="section-title">{t('admin.dashboard.alerts')}</h2>
                <ul class="grid gap-4">
                    <For each={alerts()?.Items}>
                        {(e) => (
                            <li class="flex items-start space-x-3">
                                <Icon name={SEVERITY_ICON[e.Severity] ?? 'notifications'} class="text-accent" />
                                <div class="min-w-0">
                                    <p>{e.Name}</p>
                                    <time class="text-sm text-muted" datetime={e.Date}>
                                        {relative(e.Date)}
                                    </time>
                                </div>
                            </li>
                        )}
                    </For>
                </ul>
            </section>
        </Show>
    );
}
