import { For, Show, createResource, createSignal } from 'solid-js';
import { Edit_imageDestroyByImageIndex, Edit_imageIndex, Edit_imageMove, Edit_imageStore } from '../../../api/apis/Edit';
import { Metadata_download, Metadata_images } from '../../../api/apis/Metadata';
import type { ImageInfo } from '../../../api/types.gen';
import { base64 } from '../../../lib/files';
import { message } from '../../../lib/errors';
import Alert from '../../atoms/Alert';
import CheckField from '../../molecules/CheckField';
import Dialog from '../../molecules/Dialog';
import SelectField from '../../molecules/SelectField';
import type { EditorProps } from './Dialog';
import { t } from '../../../lib/i18n';

const KINDS: [string, string][] = [
    ['Primary', 'item.editor.images.kinds.primary'],
    ['Backdrop', 'item.editor.images.kinds.backdrop'],
    ['Logo', 'item.editor.images.kinds.logo'],
    ['Thumb', 'item.editor.images.kinds.thumb'],
    ['Banner', 'item.editor.images.kinds.banner'],
    ['Art', 'item.editor.images.kinds.art'],
    ['Disc', 'item.editor.images.kinds.disc'],
];
const PAGE = 30;

export default function Images(props: EditorProps) {
    const id = props.item.Id;
    const [images, { refetch }] = createResource(() => Edit_imageIndex({ path: { itemId: id } }));
    const [error, setError] = createSignal<string | null>(null);
    const [remoteKind, setRemoteKind] = createSignal<string | null>(null);

    const run = async (work: () => Promise<unknown>) => {
        setError(null);
        try {
            await work();
            props.onChange();
            await refetch();
        } catch (e) {
            setError(t('item.editor.images.failed', { message: message(e) }));
        }
    };
    const move = (i: ImageInfo, to: number) =>
        run(() => Edit_imageMove({ path: { itemId: id, imageType: i.ImageType, imageIndex: i.ImageIndex }, query: { newIndex: to } }));

    return (
        <Dialog title={t('item.editor.images.title', { name: props.item.Name })} onClose={props.onClose} footer={<button type="button" data-nav onClick={props.onClose}>{t('common.close')}</button>}>
            <Alert text={error() ?? (images.error ? t('item.editor.loadFailed') : null)} />
            {images.loading && <p class="text-soft">{t('common.loading')}</p>}
            <For each={KINDS}>
                {([kind, name]) => {
                    const list = () => (images() ?? []).filter((i) => i.ImageType === kind);
                    return (
                        <section>
                            <h3 class="font-semibold">{t(name)}</h3>
                            <div class="mt-2 grid grid-cols-[repeat(auto-fill,10rem)] gap-3">
                                <For each={list()}>
                                    {(i, at) => (
                                        <div class="w-40">
                                            <img
                                                class="h-24 w-full rounded bg-raised object-contain"
                                                loading="lazy"
                                                src={`/Items/${id}/Images/${kind}/${i.ImageIndex}?fillWidth=320&tag=${i.ImageTag}`}
                                                alt=""
                                            />
                                            <p class="text-xs text-soft">
                                                {i.Width && i.Height ? `${i.Width}×${i.Height} · ` : ''}
                                                {t('item.editor.images.kb', { size: Math.round(i.Size / 1024) })}
                                            </p>
                                            <div class="flex space-x-1">
                                                {kind === 'Backdrop' && at() > 0 && (
                                                    <button type="button" data-nav aria-label={t('item.editor.images.earlier')}onClick={() => void move(i, at() - 1)}>
                                                        ←
                                                    </button>
                                                )}
                                                {kind === 'Backdrop' && at() < list().length - 1 && (
                                                    <button type="button" data-nav aria-label={t('item.editor.images.later')}onClick={() => void move(i, at() + 1)}>
                                                        →
                                                    </button>
                                                )}
                                                <button
                                                    type="button"
                                                    class="danger"
                                                    data-nav
                                                    onClick={() => void run(() => Edit_imageDestroyByImageIndex({ path: { itemId: id, imageType: i.ImageType, imageIndex: i.ImageIndex } }))}
                                                >
                                                    {t('common.delete')}
                                                </button>
                                            </div>
                                        </div>
                                    )}
                                </For>
                            </div>
                            <div class="mt-2 flex space-x-2">
                                <label class="btn" tabindex="0" data-nav>
                                    {t('item.editor.images.upload')}
                                    <input
                                        type="file"
                                        accept="image/*"
                                        class="hidden"
                                        onChange={(e) => {
                                            const file = e.currentTarget.files?.[0];
                                            if (file)
                                                void run(async () =>
                                                    Edit_imageStore({ path: { itemId: id, imageType: kind }, headers: { 'Content-Type': file.type }, body: await base64(file) }),
                                                );
                                            e.currentTarget.value = '';
                                        }}
                                    />
                                </label>
                                <button type="button" data-nav onClick={() => setRemoteKind(kind)}>
                                    {t('item.editor.images.remote')}
                                </button>
                            </div>
                        </section>
                    );
                }}
            </For>
            <Show when={remoteKind()}>
                {(kind) => (
                    <RemoteBrowser
                        id={id}
                        kind={kind()}
                        onPick={(url) =>
                            run(async () => {
                                await Metadata_download({ path: { itemId: id }, query: { type: kind(), imageUrl: url } });
                                setRemoteKind(null);
                            })
                        }
                        onClose={() => setRemoteKind(null)}
                    />
                )}
            </Show>
        </Dialog>
    );
}

function RemoteBrowser(props: { id: string; kind: string; onPick: (url: string, provider: string) => void; onClose: () => void }) {
    const [provider, setProvider] = createSignal('');
    const [allLanguages, setAllLanguages] = createSignal(false);
    const [page, setPage] = createSignal(0);
    const [result] = createResource(
        () => ({ provider: provider(), all: allLanguages(), page: page() }),
        (q) =>
            Metadata_images({
                path: { itemId: props.id },
                query: { type: props.kind, providerName: q.provider || undefined, includeAllLanguages: q.all, startIndex: q.page * PAGE, limit: PAGE },
            }),
    );
    return (
        <Dialog title={t('item.editor.images.pick')} wide onClose={props.onClose}>
            <div class="flex items-end space-x-3">
                <SelectField
                    label={t('item.editor.images.source')}
                    value={provider()}
                    options={[['', t('item.editor.images.all')], ...(result()?.Providers ?? []).map((p): [string, string] => [p, p])]}
                    onChange={(v) => (setPage(0), setProvider(v))}
                />
                <CheckField label={t('item.editor.images.allLanguages')} checked={allLanguages()} onChange={(v) => (setPage(0), setAllLanguages(v))} />
            </div>
            <Alert text={result.error ? t('item.editor.images.searchFailed') : null} />
            {result.loading && <p class="text-soft">{t('common.loading')}</p>}
            {result() && !result.loading && result()?.Images.length === 0 && <p class="py-6 text-soft">{t('item.editor.images.none')}</p>}
            <div class="mt-3 grid min-h-0 flex-1 grid-cols-2 gap-3 overflow-y-auto sm:grid-cols-4">
                <For each={result()?.Images ?? []}>
                    {(img) => (
                        <button
                            type="button"
                            class="bare focusable text-left"
                            data-nav
                            onClick={() => img.Url && props.onPick(img.Url, img.ProviderName)}
                        >
                            <img class="h-32 w-full rounded bg-raised object-contain" loading="lazy" src={img.ThumbnailUrl ?? img.Url ?? ''} alt="" />
                            <p class="text-xs text-soft">
                                {img.ProviderName} · {img.Width}×{img.Height} · {img.Language ?? '—'}
                            </p>
                        </button>
                    )}
                </For>
            </div>
            <div class="mt-3 flex justify-between">
                <div class="space-x-2">
                    <button type="button" data-nav disabled={page() === 0} onClick={() => setPage(page() - 1)}>
                        {t('common.previous')}
                    </button>
                    <button
                        type="button"
                        data-nav
                        disabled={(page() + 1) * PAGE >= (result()?.TotalRecordCount ?? 0)}
                        onClick={() => setPage(page() + 1)}
                    >
                        {t('common.next')}
                    </button>
                </div>
                <button type="button" data-nav onClick={props.onClose}>
                    {t('common.cancel')}
                </button>
            </div>
        </Dialog>
    );
}
