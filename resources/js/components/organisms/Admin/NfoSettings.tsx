import { createResource } from 'solid-js';
import { Dashboard_updateXbmcMetadata, Dashboard_xbmcMetadata } from '../../../api/apis/Dashboard';
import { Users_index } from '../../../api/apis/Users';
import type { User } from '../../../api/types.gen';
import ConfigForm, { type Field, loaded } from './ConfigForm';

const fields = (users: User[]): Field[] => [
    { key: 'UserId', label: 'Enregistrer les données de lecture dans les NFO pour', kind: 'select', options: [['', 'Aucun'], ...users.map((u): [string, string] => [u.Id, u.Name])] },
    { key: 'ReleaseDateFormat', label: 'Format de la date de sortie dans les NFO', kind: 'text' },
    { key: 'SaveImagePathsInNfo', label: 'Enregistrer les chemins des images dans les NFO', kind: 'bool' },
    { key: 'EnablePathSubstitution', label: 'Activer la substitution de chemins', kind: 'bool' },
    { key: 'EnableExtraThumbsDuplication', label: 'Copier les extrafanart dans extrathumbs', kind: 'bool' },
];

/** The Kodi/NFO settings of the server. */
export default function NfoSettings() {
    const [config, { mutate }] = createResource(() => Dashboard_xbmcMetadata());
    const [users] = createResource(() => Users_index());
    const value = () => {
        const c = loaded(config);
        return c && { ...c, UserId: c.UserId ?? '' };
    };
    return (
        <ConfigForm
            value={value()}
            error={config.error ?? users.error}
            fields={fields(users.error ? [] : (users() ?? []))}
            save={(d) => Dashboard_updateXbmcMetadata({ body: { ...d, UserId: d.UserId || null } })}
            onSaved={(n) => mutate(n)}
        />
    );
}
