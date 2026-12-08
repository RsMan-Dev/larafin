import { createSignal } from 'solid-js';
import Icon from '../atoms/Icon';
import { message } from '../../lib/errors';
import Alert from '../atoms/Alert';
import { base64 } from '../../lib/files';
import { t } from '../../lib/i18n';

/** Shows an image the server holds, uploads a replacement (base64 text, as the server reads it) or deletes it; the page passes the calls that store and destroy it. */
export default function ImagePicker(props: {
    store: (data: string) => Promise<unknown>;
    destroy: () => Promise<unknown>;
    show: string;
    round?: boolean;
    empty?: boolean;
}) {
    const [stamp, setStamp] = createSignal(Date.now());
    const [has, setHas] = createSignal(!props.empty);
    const [file, setFile] = createSignal<File>();
    const [error, setError] = createSignal('');
    const upload = async () => {
        const picked = file();
        if (!picked) return;
        setError('');
        try {
            await props.store(await base64(picked));
            setHas(true);
            setStamp(Date.now());
            setFile(undefined);
        } catch (e) {
            setError(message(e));
        }
    };
    const shape = props.round ? 'h-24 w-24 rounded-full' : 'h-24 max-w-full rounded';

    return (
        <div class="grid gap-3">
            <Alert text={error()} />
            {has() ? (
                <img src={`${props.show}${props.show.includes('?') ? '&' : '?'}tag=${stamp()}`} alt="" class={`${shape} object-cover`} onError={() => setHas(false)} />
            ) : (
                <Icon name="image" size={48} class={`grid ${shape} w-24 place-items-center bg-raised text-muted`} />
            )}
            <label class="btn self-start" tabindex="0" data-nav>
                {file()?.name ?? t('common.chooseImage')}
                <input type="file" accept="image/*" class="hidden" onChange={(e) => setFile(e.currentTarget.files?.[0])} />
            </label>
            <div class="flex space-x-2">
                <button type="button" class="primary" data-nav disabled={!file()} onClick={upload}>
                    {t('common.send')}
                </button>
                {has() && (
                    <button
                        type="button"
                        data-nav
                        onClick={() =>
                            props.destroy().then(
                                () => setHas(false),
                                (e) => setError(message(e)),
                            )
                        }
                    >
                        {t('common.delete')}
                    </button>
                )}
            </div>
        </div>
    );
}
