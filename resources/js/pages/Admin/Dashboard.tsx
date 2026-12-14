import { createResource } from 'solid-js';
import { t } from '../../lib/i18n';
import { System_info } from '../../api/apis/System';
import AdminLayout from '../../components/templates/AdminLayout';
import ServerCard from '../../components/organisms/Admin/Dashboard/ServerCard';
import ItemCounts from '../../components/organisms/Admin/Dashboard/ItemCounts';
import ActiveDevices from '../../components/organisms/Admin/Dashboard/ActiveDevices';
import RunningTasks from '../../components/organisms/Admin/Dashboard/RunningTasks';
import Alerts from '../../components/organisms/Admin/Dashboard/Alerts';
import RecentActivity from '../../components/organisms/Admin/Dashboard/RecentActivity';
import Paths from '../../components/organisms/Admin/Dashboard/Paths';

export default function Dashboard() {
    const [info] = createResource(() => System_info());

    return (
        <AdminLayout wide section="dashboard" title={t('admin.dashboard.title')}>
            {/* Active devices last and full width: the one list that grows, as in Jellyfin. */}
            <div class="grid items-start gap-6 md:grid-cols-2 2xl:grid-cols-3">
                <ServerCard info={info} />
                <ItemCounts />
                <RunningTasks />
                <Alerts />
                <RecentActivity />
                <Paths info={info} />
                <div class="col-span-full">
                    <ActiveDevices />
                </div>
            </div>
        </AdminLayout>
    );
}
