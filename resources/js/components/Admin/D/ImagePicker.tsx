import { Show, createSignal } from 'solid-js';
import { api, authToken } from '../../../api';
import Icon from '../../Icon';
import { Notice, message } from '../A/shared';

const base64 = (file: File) =>
    new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result).split(',')[1]);
        reader.onerror = () => reject(reader.error);
        reader.readAsDataURL(file);
    });

/** Shows an image the server holds, uploads a replacement (base64 body, as Jellyfin takes it) or deletes it. `path` may carry a query. */
export default function ImagePicker(props: { path: string; show: string; round?: boolean; empty?: boolean }) {
    const [stamp, setStamp] = createSignal(Date.now());
    const [has, setHas] = createSignal(!props.empty);
    const [file, setFile] = createSignal<File>();
    const [error, setError] = createSignal('');
    const url = () => `${props.show}${props.show.includes('?') ? '&' : '?'}tag=${stamp()}`;
    const upload = async () => {
        const picked = file();
        if (!picked) return;
        setError('');
        try {
            const res = await fetch(props.path, {
                method: 'POST',
                headers: { Authorization: `MediaBrowser Client="larafin web", Device="Navigateur", DeviceId="larafin-web", Version="1", Token="${authToken()}"`, 'Content-Type': picked.type },
                body: await base64(picked),
            });
            if (!res.ok) throw new Error(`${res.status} ${props.path}`);
            setHas(true);
            setStamp(Date.now());
            setFile(undefined);
        } catch (e) {
            setError(message(e));
        }
    };
    const remove = () =>
        api(props.path, { method: 'DELETE' }).then(
            () => setHas(false),
            (e) => setError(message(e)),
        );
    const shape = props.round ? 'h-24 w-24 rounded-full' : 'h-24 max-w-full rounded';

    return (
        <div class="grid gap-3">
            <Notice text={error()} />
            <Show when={has()} fallback={<Icon name="image" size={48} class={`grid ${shape} w-24 place-items-center bg-raised text-muted`} />}>
                <img src={url()} alt="" class={`${shape} object-cover`} onError={() => setHas(false)} />
            </Show>
            <input type="file" accept="image/*" class="focusable text-sm text-soft" data-nav onChange={(e) => setFile(e.currentTarget.files?.[0])} />
            <div class="flex space-x-2">
                <button type="button" class="focusable rounded-full bg-accent px-4 py-2 text-sm font-medium text-accent-on disabled:opacity-50" data-nav disabled={!file()} onClick={upload}>
                    Envoyer
                </button>
                <Show when={has()}>
                    <button type="button" class="focusable rounded-full bg-raised px-4 py-2 text-sm" data-nav onClick={remove}>
                        Supprimer
                    </button>
                </Show>
            </div>
        </div>
    );
}
