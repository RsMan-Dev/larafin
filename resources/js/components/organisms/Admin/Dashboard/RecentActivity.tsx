import { For, createResource } from 'solid-js';
import { Dashboard_activity } from '../../../../api/apis/Dashboard';
import { message } from '../../../../lib/errors';
import { Link } from '../../../../lib/inertia';
import { t } from '../../../../lib/i18n';
import Alert from '../../../atoms/Alert';
import Icon from '../../../atoms/Icon';
import { SEVERITY_ICON, relative } from '../shared';

/** The last 7 user actions of the activity log. */
export default function RecentActivity() {
    const [activity] = createResource(() => Dashboard_activity({ query: { limit: 7, hasUserId: true } }));
    return (
        <section class="dashboard-card 2xl:row-span-2">
            <h2 class="section-title">{t('admin.dashboard.recentActivity')}</h2>
            <Alert text={activity.error && message(activity.error)} />
            <ul class="grid gap-4">
                <For each={activity()?.Items}>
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
            <Link href="/web/admin/activity" class="btn mt-4" data-nav>
                {t('admin.dashboard.viewAll')}
            </Link>
        </section>
    );
}
