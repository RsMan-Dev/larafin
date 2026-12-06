import { For, Show, createResource, createSignal } from 'solid-js';
import { api } from '../../api';
import AdminLayout from '../../components/Admin/AdminLayout';
import Confirm from '../../components/Confirm';
import { Notice, message, relative } from '../../components/Admin/A/shared';
import Dialog from '../../components/Dialog';
import { Check } from '../../components/Admin/B/Field';
import { loaded } from '../../components/Admin/C/ConfigForm';

type Options = { Metadata: boolean; Trickplay: boolean; Subtitles: boolean; Database: boolean };
type Backup = { ServerVersion: string; DateCreated: string; Path: string; Options: Options };
const PARTS: [keyof Options, string][] = [
    ['Database', 'Base de données'],
    ['Metadata', 'Métadonnées'],
    ['Subtitles', 'Sous-titres'],
    ['Trickplay', 'Images trickplay'],
];
const fileName = (path: string) => path.split('/').pop() ?? path;
// The server stamps archives with Unix seconds; Jellyfin sends an ISO date.
const when = (d: string) => relative(/^\d+$/.test(d) ? new Date(Number(d) * 1000).toISOString() : d);
const contents = (o: Options) => PARTS.filter(([k]) => o?.[k]).map(([, label]) => label).join(', ');

/** Server backups: create one with the chosen parts, restore one (the server restarts). */
export default function Backups() {
    const [backups, { refetch }] = createResource(() => api<Backup[]>('/Backup'));
    const [creating, setCreating] = createSignal<Options>();
    const [restoring, setRestoring] = createSignal<Backup>();
    const [error, setError] = createSignal('');
    const [notice, setNotice] = createSignal('');
    const act = (call: Promise<unknown>, done: string) => {
        setError('');
        setNotice('');
        return call.then(
            () => {
                setNotice(done);
                void refetch();
            },
            (e) => setError(message(e)),
        );
    };

    return (
        <AdminLayout section="backups" title="Sauvegardes">
            <div class="grid max-w-3xl gap-4">
                <Notice text={error() || (backups.error && message(backups.error))} />
                <Show when={notice()}>
                    <p role="status" class="text-sm text-soft">{notice()}</p>
                </Show>
                <button
                    type="button"
                    class="focusable justify-self-start rounded-full bg-accent px-5 py-2 font-medium text-accent-on"
                    data-nav
                    onClick={() => setCreating({ Database: true, Metadata: false, Subtitles: false, Trickplay: false })}
                >
                    Créer une sauvegarde
                </button>
                <ul class="grid divide-y divide-line rounded-lg bg-raised">
                    <For each={loaded(backups)} fallback={<li class="px-4 py-3 text-muted">Aucune sauvegarde</li>}>
                        {(b) => (
                            <li class="flex items-center space-x-4 px-4 py-3">
                                <div class="min-w-0 flex-1">
                                    <p class="truncate">{fileName(b.Path)}</p>
                                    <p class="truncate text-sm text-muted">
                                        {when(b.DateCreated)} · version {b.ServerVersion} · {contents(b.Options)}
                                    </p>
                                </div>
                                <button type="button" class="focusable rounded-full bg-white/5 px-4 py-2 text-sm" data-nav onClick={() => setRestoring(b)}>
                                    Restaurer
                                </button>
                            </li>
                        )}
                    </For>
                </ul>
            </div>
            <Show when={creating()}>
                {(o) => (
                    <Dialog title="Créer une sauvegarde" onClose={() => setCreating()} footer={<button type="button" class="btn" data-nav onClick={() => setCreating()}>Fermer</button>}>
                        <For each={PARTS}>
                            {([key, label]) => <Check label={label} checked={o()[key]} onChange={(on) => setCreating({ ...o(), [key]: on })} />}
                        </For>
                        <button
                            type="button"
                            class="focusable justify-self-start rounded bg-accent px-4 py-2 font-medium text-accent-on"
                            data-nav
                            onClick={() => {
                                const body = o();
                                setCreating();
                                void act(api('/Backup/Create', { method: 'POST', body }), 'Sauvegarde créée');
                            }}
                        >
                            Créer
                        </button>
                    </Dialog>
                )}
            </Show>
            <Show when={restoring()}>
                {(b) => (
                    <Confirm
                        title="Restaurer la sauvegarde ?"
                        text="Le serveur redémarre et remplace ses données par celles de la sauvegarde."
                        action="Restaurer"
                        onClose={() => setRestoring()}
                        onConfirm={() => {
                            const name = fileName(b().Path);
                            setRestoring();
                            void act(api('/Backup/Restore', { method: 'POST', body: { ArchiveFileName: name } }), 'Restauration demandée : le serveur redémarre');
                        }}
                    />
                )}
            </Show>
        </AdminLayout>
    );
}
