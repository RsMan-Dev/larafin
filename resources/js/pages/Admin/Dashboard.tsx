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
            <div class="lg:flex">
                <div class="grid min-w-0 flex-1 items-start gap-6 md:grid-cols-2 2xl:grid-cols-3">
                    <ServerCard info={info} />
                    <ItemCounts />
                    <RunningTasks />
                    <Alerts />
                    <RecentActivity />
                    <Paths info={info} />
                </div>
                <div class="mt-6 lg:mt-0 lg:ml-6 lg:w-96 lg:shrink-0">
                    <ActiveDevices />
                </div>
            </div>
        </AdminLayout>
    );
}
