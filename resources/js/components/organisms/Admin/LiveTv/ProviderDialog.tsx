import { createSignal } from 'solid-js';
import { LiveTv_storeListingProvider } from '../../../../api/apis/LiveTv';
import TextField from '../../../molecules/TextField';
import Alert from '../../../atoms/Alert';
import { message } from '../../../../lib/errors';
import { t } from '../../../../lib/i18n';
import Dialog from '../../../molecules/Dialog';
import { pickFolder } from '../FolderBrowser';

/** Adds an XMLTV guide, by address or by path on the server; the server offers no other kind. */
export default function ProviderDialog(props: { onClose: () => void; onSaved: () => void }) {
    const [path, setPath] = createSignal('');
    const [error, setError] = createSignal<string | null>(null);

    const save = async () => {
        try {
            await LiveTv_storeListingProvider({ body: { Type: 'xmltv', Path: path().trim() } });
            props.onSaved();
        } catch (e) {
            setError(message(e));
        }
    };

    return (
        <Dialog title={t('adminui.provider.title')} onClose={props.onClose} footer={<button type="button" data-nav onClick={props.onClose}>{t('common.close')}</button>}>
            <Alert text={error()} />
            <TextField label={t('adminui.provider.address')} value={path()} onInput={setPath} />
            <button type="button" class="self-start" data-nav onClick={async () => {
                const picked = await pickFolder({ title: t('adminui.provider.pickTitle'), includeFiles: true });
                if (picked) setPath(picked);
            }}>
                {t('adminui.folder.browseServer')}
            </button>
            <button type="button" class="primary self-start" data-nav onClick={save}>{t('common.save')}</button>
        </Dialog>
    );
}
