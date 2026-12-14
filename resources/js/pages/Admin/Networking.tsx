import { createResource } from 'solid-js';
import { t } from '../../lib/i18n';
import { Dashboard_network, Dashboard_updateNetwork } from '../../api/apis/Dashboard';
import AdminLayout from '../../components/templates/AdminLayout';
import ConfigForm, { type Field, loaded } from '../../components/organisms/Admin/ConfigForm';

const PORTS = (): Field[] => [
    { key: '', label: t('admin.networking.sections.address'), kind: 'section' },
    { key: 'BaseUrl', label: t('admin.networking.baseUrl'), kind: 'text', wide: true },
    { key: '', label: t('admin.networking.sections.ports'), kind: 'section' },
    { key: 'InternalHttpPort', label: t('admin.networking.localHttpPort'), kind: 'number' },
    { key: 'InternalHttpsPort', label: t('admin.networking.localHttpsPort'), kind: 'number' },
    { key: 'PublicHttpPort', label: t('admin.networking.publicHttpPort'), kind: 'number' },
    { key: 'PublicHttpsPort', label: t('admin.networking.publicHttpsPort'), kind: 'number' },
    { key: '', label: t('admin.networking.sections.protocols'), kind: 'section' },
    { key: 'EnableHttps', label: t('admin.networking.enableHttps'), kind: 'bool' },
    { key: 'RequireHttps', label: t('admin.networking.requireHttps'), kind: 'bool' },
    { key: 'EnableIPv4', label: t('admin.networking.enableIpv4'), kind: 'bool' },
    { key: 'EnableIPv6', label: t('admin.networking.enableIpv6'), kind: 'bool' },
    { key: 'EnableUPnP', label: t('admin.networking.enableUpnp'), kind: 'bool' },
    { key: 'AutoDiscovery', label: t('admin.networking.autoDiscovery'), kind: 'bool' },
];
const ACCESS = (): Field[] => [
    { key: '', label: t('admin.networking.sections.remote'), kind: 'section' },
    { key: 'EnableRemoteAccess', label: t('admin.networking.remoteAccess'), kind: 'bool' },
    { key: 'EnablePublishedServerUriByRequest', label: t('admin.networking.publishedByRequest'), kind: 'bool' },
    { key: 'IgnoreVirtualInterfaces', label: t('admin.networking.ignoreVirtual'), kind: 'bool' },
    { key: 'LocalNetworkSubnets', label: t('admin.networking.localSubnets'), kind: 'list' },
    { key: 'LocalNetworkAddresses', label: t('admin.networking.localAddresses'), kind: 'list' },
    { key: 'KnownProxies', label: t('admin.networking.knownProxies'), kind: 'list' },
    { key: 'PublishedServerUriBySubnet', label: t('admin.networking.publishedBySubnet'), kind: 'list' },
    { key: 'VirtualInterfaceNames', label: t('admin.networking.virtualNames'), kind: 'list' },
];
const FILTER = (): Field[] => [
    { key: '', label: t('admin.networking.sections.filter'), kind: 'section' },
    { key: 'IsRemoteIPFilterBlacklist', label: t('admin.networking.ipFilterBlock'), kind: 'bool' },
    { key: 'RemoteIPFilter', label: t('admin.networking.ipFilter'), kind: 'list' },
];

/** Networking: one form for the whole network document, so every block is saved with the others' latest values. */
export default function Networking() {
    const [network, { mutate }] = createResource(() => Dashboard_network());
    return (
        <AdminLayout section="networking" title={t('admin.networking.title')}>
            <ConfigForm value={loaded(network)} error={network.error} fields={[...PORTS(), ...ACCESS(), ...FILTER()]} save={(d) => Dashboard_updateNetwork({ body: d })} onSaved={mutate} />
        </AdminLayout>
    );
}
