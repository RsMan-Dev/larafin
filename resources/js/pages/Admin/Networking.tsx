import { createResource } from 'solid-js';
import { Dashboard_network, Dashboard_updateNetwork } from '../../api/apis/Dashboard';
import AdminLayout from '../../components/templates/AdminLayout';
import ConfigForm, { type Field, loaded } from '../../components/organisms/Admin/ConfigForm';

const PORTS: Field[] = [
    { key: 'BaseUrl', label: 'Adresse de base du serveur', kind: 'text' },
    { key: 'InternalHttpPort', label: 'Port HTTP local', kind: 'number' },
    { key: 'InternalHttpsPort', label: 'Port HTTPS local', kind: 'number' },
    { key: 'PublicHttpPort', label: 'Port HTTP public', kind: 'number' },
    { key: 'PublicHttpsPort', label: 'Port HTTPS public', kind: 'number' },
    { key: 'EnableHttps', label: 'Activer HTTPS', kind: 'bool' },
    { key: 'RequireHttps', label: 'Exiger HTTPS', kind: 'bool' },
    { key: 'EnableIPv4', label: 'Activer IPv4', kind: 'bool' },
    { key: 'EnableIPv6', label: 'Activer IPv6', kind: 'bool' },
    { key: 'EnableUPnP', label: 'Activer la redirection de port UPnP', kind: 'bool' },
    { key: 'AutoDiscovery', label: 'Activer la détection automatique sur le réseau local', kind: 'bool' },
];
const ACCESS: Field[] = [
    { key: 'EnableRemoteAccess', label: 'Autoriser les connexions à distance', kind: 'bool' },
    { key: 'LocalNetworkSubnets', label: 'Sous-réseaux du réseau local', kind: 'list' },
    { key: 'LocalNetworkAddresses', label: 'Adresses du réseau local', kind: 'list' },
    { key: 'KnownProxies', label: 'Proxys connus', kind: 'list' },
    { key: 'EnablePublishedServerUriByRequest', label: 'Publier l’adresse du serveur selon la requête', kind: 'bool' },
    { key: 'PublishedServerUriBySubnet', label: 'Adresses publiées par sous-réseau', kind: 'list' },
    { key: 'IgnoreVirtualInterfaces', label: 'Ignorer les interfaces virtuelles', kind: 'bool' },
    { key: 'VirtualInterfaceNames', label: 'Noms des interfaces virtuelles', kind: 'list' },
];
const FILTER: Field[] = [
    { key: 'RemoteIPFilter', label: 'Adresses IP filtrées (séparées par des virgules)', kind: 'list' },
    { key: 'IsRemoteIPFilterBlacklist', label: 'Bloquer les adresses listées (au lieu de les autoriser)', kind: 'bool' },
];

/** Networking: one form for the whole network document, so every block is saved with the others' latest values. */
export default function Networking() {
    const [network, { mutate }] = createResource(() => Dashboard_network());
    return (
        <AdminLayout section="networking" title="Réseau">
            <ConfigForm value={loaded(network)} error={network.error} fields={[...PORTS, ...ACCESS, ...FILTER]} save={(d) => Dashboard_updateNetwork({ body: d })} onSaved={(n) => mutate(n)} />
        </AdminLayout>
    );
}
