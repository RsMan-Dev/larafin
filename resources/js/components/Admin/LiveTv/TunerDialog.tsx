import { createSignal } from 'solid-js';
import { api } from '../../../api';
import { Input, Save } from '../B/Field';
import { Banner, message } from '../B/Notice';
import Dialog from '../../Dialog';
import { pickFolder } from '../FolderBrowser';
import type { Tuner } from './types';

const KINDS: [string, string][] = [
    ['hdhomerun', 'HD Homerun'],
    ['m3u', 'Tuner M3U (IPTV)'],
];

/** Adds a tuner, or edits the one given; the server replaces a tuner that has the same id. */
export default function TunerDialog(props: { tuner: Tuner | null; onClose: () => void; onSaved: () => void }) {
    const [kind, setKind] = createSignal(props.tuner?.Type ?? 'hdhomerun');
    const [url, setUrl] = createSignal(props.tuner?.Url ?? '');
    const [name, setName] = createSignal(props.tuner?.FriendlyName ?? '');
    const [count, setCount] = createSignal(props.tuner?.TunerCount ?? 0);
    const [error, setError] = createSignal<string | null>(null);

    const browse = async () => {
        const path = await pickFolder({ title: 'Fichier de la liste M3U', includeFiles: true });
        if (path) setUrl(path);
    };
    const save = async () => {
        try {
            const body: Tuner = { Id: props.tuner?.Id, Type: kind(), Url: url().trim(), FriendlyName: name().trim() || null, TunerCount: count() };
            await api('/LiveTv/TunerHosts', { method: 'POST', body });
            props.onSaved();
        } catch (e) {
            setError(message(e));
        }
    };

    return (
        <Dialog title={props.tuner ? 'Modifier le tuner' : 'Ajouter un tuner'} onClose={props.onClose} footer={<button type="button" class="btn" data-nav onClick={props.onClose}>Fermer</button>}>
            <Banner error={error()} />
            <label class="flex flex-col space-y-2 text-sm text-muted">
                Type de tuner
                <select class="focusable w-full rounded-md bg-raised px-3 py-2" data-nav value={kind()} disabled={!!props.tuner} onChange={(e) => setKind(e.currentTarget.value)}>
                    {KINDS.map(([value, label]) => (
                        <option value={value} selected={kind() === value}>
                            {label}
                        </option>
                    ))}
                </select>
            </label>
            <Input label={kind() === 'hdhomerun' ? 'Adresse de l’appareil' : 'Adresse ou chemin de la liste M3U'} value={url()} onInput={setUrl} />
            {kind() === 'm3u' && (
                <button type="button" class="focusable self-start rounded-full bg-white/5 px-4 py-1.5 text-sm" data-nav onClick={browse}>
                    Parcourir le serveur
                </button>
            )}
            <Input label="Nom affiché (facultatif)" value={name()} onInput={setName} />
            {kind() === 'm3u' && <Input label="Nombre de tuners simultanés (0 : illimité)" type="number" min={0} value={count()} onInput={(v) => setCount(Number(v) || 0)} />}
            <Save onClick={save} />
        </Dialog>
    );
}
