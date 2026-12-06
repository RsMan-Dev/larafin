import { createResource } from 'solid-js';
import { api } from '../../../lib/api';
import ConfigForm, { type Field, type Obj, loaded } from './ConfigForm';

const PATH = '/System/Configuration/xbmcmetadata';
type User = { Id: string; Name: string };

const fields = (users: User[]): Field[] => [
    { key: 'UserId', label: 'Enregistrer les données de lecture dans les NFO pour', kind: 'select', options: [['', 'Aucun'], ...users.map((u): [string, string] => [u.Id, u.Name])] },
    { key: 'ReleaseDateFormat', label: 'Format de la date de sortie dans les NFO', kind: 'text' },
    { key: 'SaveImagePathsInNfo', label: 'Enregistrer les chemins des images dans les NFO', kind: 'bool' },
    { key: 'EnablePathSubstitution', label: 'Activer la substitution de chemins', kind: 'bool' },
    { key: 'EnableExtraThumbsDuplication', label: 'Copier les extrafanart dans extrathumbs', kind: 'bool' },
];

/** The Kodi/NFO settings of the server. */
export default function NfoSettings() {
    const [config, { mutate }] = createResource(() => api<Obj>(PATH));
    const [users] = createResource(() => api<User[]>('/Users'));
    const value = () => {
        const c = loaded(config);
        return c && { ...c, UserId: c.UserId ?? '' };
    };
    return (
        <ConfigForm
            path={PATH}
            value={value()}
            error={config.error ?? users.error}
            fields={fields(users.error ? [] : (users() ?? []))}
            save={(d) => api(PATH, { method: 'POST', body: { ...d, UserId: d.UserId || null } })}
            onSaved={(n) => mutate(n)}
        />
    );
}
