import { createResource } from 'solid-js';
import { t } from '../../lib/i18n';
import { Dashboard_network, Dashboard_updateNetwork } from '../../api/apis/Dashboard';
import AdminLayout from '../../components/templates/AdminLayout';
import ConfigForm, { type Field, loaded } from '../../components/organisms/Admin/ConfigForm';

const PORTS = (): Field[] => [
    { key: '', label: t('admin.networking.sections.address'), kind: 'section' },
    { key: 'BaseUrl', label: t('admin.networking.baseUrl'), hint: t('admin.networking.baseUrlHelp'), kind: 'text', wide: true },
    { key: '', label: t('admin.networking.sections.ports'), kind: 'section' },
    { key: 'InternalHttpPort', label: t('admin.networking.localHttpPort'), hint: t('admin.networking.localHttpPortHelp'), kind: 'number' },
    { key: 'InternalHttpsPort', label: t('admin.networking.localHttpsPort'), hint: t('admin.networking.localHttpsPortHelp'), kind: 'number' },
    { key: 'PublicHttpPort', label: t('admin.networking.publicHttpPort'), hint: t('admin.networking.publicHttpPortHelp'), kind: 'number' },
    { key: 'PublicHttpsPort', label: t('admin.networking.publicHttpsPort'), hint: t('admin.networking.publicHttpsPortHelp'), kind: 'number' },
    { key: '', label: t('admin.networking.sections.protocols'), kind: 'section' },
    { key: 'EnableHttps', label: t('admin.networking.enableHttps'), hint: t('admin.networking.enableHttpsHelp'), kind: 'bool' },
    { key: 'RequireHttps', label: t('admin.networking.requireHttps'), hint: t('admin.networking.requireHttpsHelp'), kind: 'bool' },
    { key: 'EnableIPv4', label: t('admin.networking.enableIpv4'), kind: 'bool' },
    { key: 'EnableIPv6', label: t('admin.networking.enableIpv6'), kind: 'bool' },
    { key: 'EnableUPnP', label: t('admin.networking.enableUpnp'), hint: t('admin.networking.enableUpnpHelp'), kind: 'bool' },
    { key: 'AutoDiscovery', label: t('admin.networking.autoDiscovery'), hint: t('admin.networking.autoDiscoveryHelp'), kind: 'bool' },
];
const ACCESS = (): Field[] => [
    { key: '', label: t('admin.networking.sections.remote'), kind: 'section' },
    { key: 'EnableRemoteAccess', label: t('admin.networking.remoteAccess'), hint: t('admin.networking.remoteAccessHelp'), kind: 'bool' },
    { key: 'EnablePublishedServerUriByRequest', label: t('admin.networking.publishedByRequest'), hint: t('admin.networking.publishedByRequestHelp'), kind: 'bool' },
    { key: 'IgnoreVirtualInterfaces', label: t('admin.networking.ignoreVirtual'), hint: t('admin.networking.ignoreVirtualHelp'), kind: 'bool' },
    { key: 'LocalNetworkSubnets', label: t('admin.networking.localSubnets'), hint: t('admin.networking.localSubnetsHelp'), kind: 'list' },
    { key: 'LocalNetworkAddresses', label: t('admin.networking.localAddresses'), hint: t('admin.networking.localAddressesHelp'), kind: 'list' },
    { key: 'KnownProxies', label: t('admin.networking.knownProxies'), hint: t('admin.networking.knownProxiesHelp'), kind: 'list' },
    { key: 'PublishedServerUriBySubnet', label: t('admin.networking.publishedBySubnet'), hint: t('admin.networking.publishedBySubnetHelp'), kind: 'list' },
    { key: 'VirtualInterfaceNames', label: t('admin.networking.virtualNames'), hint: t('admin.networking.virtualNamesHelp'), kind: 'list' },
];
const FILTER = (): Field[] => [
    { key: '', label: t('admin.networking.sections.filter'), kind: 'section' },
    { key: 'IsRemoteIPFilterBlacklist', label: t('admin.networking.ipFilterBlock'), kind: 'bool' },
    { key: 'RemoteIPFilter', label: t('admin.networking.ipFilter'), hint: t('admin.networking.ipFilterHelp'), kind: 'list' },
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
