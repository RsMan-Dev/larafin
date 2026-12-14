import { For, Show, createResource, createSignal } from 'solid-js';
import { t } from '../../lib/i18n';
import { Backup_create, Backup_index, Backup_restore } from '../../api/apis/Backup';
import type { Manifest, Options } from '../../api/types.gen';
import AdminLayout from '../../components/templates/AdminLayout';
import Confirm from '../../components/molecules/Confirm';
import { message } from '../../lib/errors';
import Alert from '../../components/atoms/Alert';
import CheckField from '../../components/molecules/CheckField';
import { relative } from '../../components/organisms/Admin/shared';
import Dialog from '../../components/molecules/Dialog';
import { loaded } from '../../components/organisms/Admin/ConfigForm';

const PARTS: [keyof Options, string][] = [
    ['Database', 'admin.backups.parts.database'],
    ['Metadata', 'admin.backups.parts.metadata'],
    ['Subtitles', 'admin.backups.parts.subtitles'],
    ['Trickplay', 'admin.backups.parts.trickplay'],
];
const fileName = (path: string) => path.split('/').pop() ?? path;
// The server stamps archives with Unix seconds; Jellyfin sends an ISO date.
const when = (d: string) => relative(/^\d+$/.test(d) ? new Date(Number(d) * 1000).toISOString() : d);

/** Server backups: create one with the chosen parts, restore one (the server restarts). */
export default function Backups() {
    const [backups, { refetch }] = createResource(() => Backup_index());
    const [creating, setCreating] = createSignal<Options>();
    const [restoring, setRestoring] = createSignal<Manifest>();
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
        <AdminLayout section="backups" title={t('admin.backups.title')}>
            <div class="grid max-w-6xl mx-auto gap-4">
                <Alert text={error() || (backups.error && message(backups.error))} />
                <Show when={notice()}>
                    <p role="status" class="text-sm text-soft">{notice()}</p>
                </Show>
                <button
                    type="button"
                    class="primary justify-self-start"
                    data-nav
                    onClick={() => setCreating({ Database: true, Metadata: false, Subtitles: false, Trickplay: false })}
                >
                    {t('admin.backups.createTitle')}
                </button>
                <ul class="surface grid divide-y divide-line">
                    <For each={loaded(backups)} fallback={<li class="px-4 py-3 text-muted">{t('admin.backups.none')}</li>}>
                        {(b) => (
                            <li class="flex items-center space-x-4 px-4 py-3">
                                <div class="min-w-0 flex-1">
                                    <p class="truncate">{fileName(b.Path ?? '')}</p>
                                    <p class="truncate text-sm text-muted">
                                        {when(b.DateCreated ?? '')} · {t('admin.backups.version', { version: b.ServerVersion ?? '' })} · {PARTS.filter(([k]) => b.Options?.[k]).map(([, label]) => t(label)).join(', ')}
                                    </p>
                                </div>
                                <button type="button" data-nav onClick={() => setRestoring(b)}>
                                    {t('admin.backups.restore')}
                                </button>
                            </li>
                        )}
                    </For>
                </ul>
            </div>
            <Show when={creating()}>
                {(o) => (
                    <Dialog title={t('admin.backups.createTitle')} onClose={() => setCreating()} footer={<button type="button" data-nav onClick={() => setCreating()}>{t('common.close')}</button>}>
                        <div class="form-checks">
                            <For each={PARTS}>
                                {([key, label]) => <CheckField label={t(label)} checked={o()[key] ?? false} onChange={(on) => setCreating({ ...o(), [key]: on })} />}
                            </For>
                        </div>
                        <div class="form-actions">
                            <button
                                type="button"
                                class="primary"
                                data-nav
                                onClick={() => {
                                    const body = o();
                                    setCreating();
                                    void act(Backup_create({ body }), t('admin.backups.created'));
                                }}
                            >
                                {t('admin.backups.create')}
                            </button>
                        </div>
                    </Dialog>
                )}
            </Show>
            <Show when={restoring()}>
                {(b) => (
                    <Confirm
                        title={t('admin.backups.restoreTitle')}
                        text={t('admin.backups.restoreText')}
                        action={t('admin.backups.restore')}
                        onClose={() => setRestoring()}
                        onConfirm={() => {
                            const name = fileName(b().Path ?? '');
                            setRestoring();
                            void act(Backup_restore({ body: { ArchiveFileName: name } }), t('admin.backups.restoring'));
                        }}
                    />
                )}
            </Show>
        </AdminLayout>
    );
}
