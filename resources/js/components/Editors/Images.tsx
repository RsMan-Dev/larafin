import { For, Show, createResource, createSignal } from 'solid-js';
import { api } from '../../api';
import { Choice, Dialog, Notice, type EditorProps } from './Dialog';

type Info = { ImageType: string; ImageIndex: number; ImageTag: string; Width?: number; Height?: number; Size: number };
type Remote = {
    ProviderName: string;
    Url?: string;
    ThumbnailUrl?: string;
    Width?: number;
    Height?: number;
    Language?: string;
    CommunityRating?: number;
};
type RemotePage = { Images: Remote[]; TotalRecordCount: number };

const KINDS: [string, string][] = [
    ['Primary', 'Principale'],
    ['Backdrop', 'Arrière-plan'],
    ['Logo', 'Logo'],
    ['Thumb', 'Vignette'],
    ['Banner', 'Bannière'],
    ['Art', 'Art'],
    ['Disc', 'Disque'],
];
const PAGE = 30;

const toBase64 = (file: File) =>
    new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result).split(',')[1] ?? '');
        reader.onerror = () => reject(reader.error);
        reader.readAsDataURL(file);
    });

export default function Images(props: EditorProps) {
    const id = props.item.Id;
    const [images, { refetch }] = createResource(() => api<Info[]>(`/Items/${id}/Images`));
    const [error, setError] = createSignal<string | null>(null);
    const [remoteKind, setRemoteKind] = createSignal<string | null>(null);

    const run = async (work: () => Promise<unknown>) => {
        setError(null);
        try {
            await work();
            props.onChange();
            await refetch();
        } catch (e) {
            setError(`Échec (${(e as Error).message}).`);
        }
    };
    const upload = (kind: string, file: File) =>
        run(async () =>
            api(`/Items/${id}/Images/${kind}`, { method: 'POST', raw: { data: await toBase64(file), type: file.type } }),
        );
    const remove = (i: Info) => run(() => api(`/Items/${id}/Images/${i.ImageType}/${i.ImageIndex}`, { method: 'DELETE' }));
    const move = (i: Info, to: number) =>
        run(() => api(`/Items/${id}/Images/${i.ImageType}/${i.ImageIndex}/Index`, { method: 'POST', query: { newIndex: to } }));

    return (
        <Dialog title={`Images : ${props.item.Name}`} onClose={props.onClose}>
            <Notice error={error() ?? (images.error ? 'Chargement impossible.' : null)} empty={images.loading && 'Chargement…'} />
            <For each={KINDS}>
                {([kind, name]) => {
                    const list = () => (images() ?? []).filter((i) => i.ImageType === kind);
                    return (
                        <section>
                            <h3 class="font-semibold">{name}</h3>
                            <div class="mt-2 flex flex-wrap gap-3">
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
                                                {Math.round(i.Size / 1024)} Ko
                                            </p>
                                            <div class="flex space-x-1">
                                                <Show when={kind === 'Backdrop' && at() > 0}>
                                                    <button type="button" class="btn" data-nav aria-label="Avancer" onClick={() => void move(i, at() - 1)}>
                                                        ←
                                                    </button>
                                                </Show>
                                                <Show when={kind === 'Backdrop' && at() < list().length - 1}>
                                                    <button type="button" class="btn" data-nav aria-label="Reculer" onClick={() => void move(i, at() + 1)}>
                                                        →
                                                    </button>
                                                </Show>
                                                <button type="button" class="btn danger" data-nav onClick={() => void remove(i)}>
                                                    Supprimer
                                                </button>
                                            </div>
                                        </div>
                                    )}
                                </For>
                            </div>
                            <div class="mt-2 flex space-x-2">
                                <label class="btn focusable" tabindex="0" data-nav>
                                    Envoyer un fichier
                                    <input
                                        type="file"
                                        accept="image/*"
                                        class="hidden"
                                        onChange={(e) => {
                                            const file = e.currentTarget.files?.[0];
                                            if (file) void upload(kind, file);
                                            e.currentTarget.value = '';
                                        }}
                                    />
                                </label>
                                <button type="button" class="btn" data-nav onClick={() => setRemoteKind(kind)}>
                                    Depuis Internet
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
                        onPick={(url, provider) =>
                            run(async () => {
                                await api(`/Items/${id}/RemoteImages/Download`, {
                                    method: 'POST',
                                    query: { type: kind(), imageUrl: url, providerName: provider },
                                });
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
            api<RemotePage & { Providers: string[] }>(`/Items/${props.id}/RemoteImages`, {
                query: { type: props.kind, providerName: q.provider || undefined, includeAllLanguages: q.all, startIndex: q.page * PAGE, limit: PAGE },
            }),
    );
    return (
        <div class="anim-fade fixed inset-0 z-[80] grid place-items-center bg-black/80 p-3" onClick={props.onClose}>
            <div class="anim-pop flex max-h-full w-full max-w-4xl flex-col rounded-lg bg-panel p-4" onClick={(e) => e.stopPropagation()}>
                <div class="flex items-end space-x-3">
                    <Choice
                        label="Source"
                        value={provider()}
                        options={[{ value: '', name: 'Toutes' }, ...(result()?.Providers ?? []).map((p) => ({ value: p, name: p }))]}
                        onInput={(v) => (setPage(0), setProvider(v))}
                    />
                    <label class="flex items-center space-x-1 pb-3">
                        <input type="checkbox" data-nav onChange={(e) => (setPage(0), setAllLanguages(e.currentTarget.checked))} />
                        <span>Toutes les langues</span>
                    </label>
                </div>
                <Notice error={result.error ? 'Recherche impossible.' : null} empty={result.loading && 'Chargement…'} />
                <Show when={result() && !result.loading && result()!.Images.length === 0}>
                    <p class="py-6 text-soft">Aucune image trouvée.</p>
                </Show>
                <div class="mt-3 grid min-h-0 flex-1 grid-cols-2 gap-3 overflow-y-auto sm:grid-cols-4">
                    <For each={result()?.Images ?? []}>
                        {(img) => (
                            <button
                                type="button"
                                class="focusable text-left"
                                data-nav
                                onClick={() => img.Url && props.onPick(img.Url, img.ProviderName)}
                            >
                                <img class="h-32 w-full rounded bg-raised object-contain" loading="lazy" src={img.ThumbnailUrl ?? img.Url} alt="" />
                                <p class="text-xs text-soft">
                                    {img.ProviderName} · {img.Width}×{img.Height} · {img.Language ?? '—'}
                                </p>
                            </button>
                        )}
                    </For>
                </div>
                <div class="mt-3 flex justify-between">
                    <div class="space-x-2">
                        <button type="button" class="btn" data-nav disabled={page() === 0} onClick={() => setPage(page() - 1)}>
                            Précédent
                        </button>
                        <button
                            type="button"
                            class="btn"
                            data-nav
                            disabled={(page() + 1) * PAGE >= (result()?.TotalRecordCount ?? 0)}
                            onClick={() => setPage(page() + 1)}
                        >
                            Suivant
                        </button>
                    </div>
                    <button type="button" class="btn" data-nav onClick={props.onClose}>
                        Annuler
                    </button>
                </div>
            </div>
        </div>
    );
}
