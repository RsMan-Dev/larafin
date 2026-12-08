import { createResource } from 'solid-js';
import { Dashboard_updateXbmcMetadata, Dashboard_xbmcMetadata } from '../../../api/apis/Dashboard';
import { Users_index } from '../../../api/apis/Users';
import type { User } from '../../../api/types.gen';
import { t } from '../../../lib/i18n';
import ConfigForm, { type Field, loaded } from './ConfigForm';

const fields = (users: User[]): Field[] => [
    { key: 'UserId', label: t('adminui.nfo.userId'), kind: 'select', options: [['', t('common.none')], ...users.map((u): [string, string] => [u.Id, u.Name])] },
    { key: 'ReleaseDateFormat', label: t('adminui.nfo.releaseDate'), kind: 'text' },
    { key: 'SaveImagePathsInNfo', label: t('adminui.nfo.imagePaths'), kind: 'bool' },
    { key: 'EnablePathSubstitution', label: t('adminui.nfo.pathSubstitution'), kind: 'bool' },
    { key: 'EnableExtraThumbsDuplication', label: t('adminui.nfo.extraThumbs'), kind: 'bool' },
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
