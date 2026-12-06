import { For, Show, createResource, createSignal } from 'solid-js';
import { api } from '../../api';
import AdminLayout from '../../components/Admin/AdminLayout';
import Confirm from '../../components/Confirm';
import { Banner, Toast, flash, message } from '../../components/Admin/B/Notice';
import MappingDialog from '../../components/Admin/LiveTv/MappingDialog';
import ProviderDialog from '../../components/Admin/LiveTv/ProviderDialog';
import TunerDialog from '../../components/Admin/LiveTv/TunerDialog';
import type { LiveTvConfig, Provider, Tuner } from '../../components/Admin/LiveTv/types';

const btn = 'focusable rounded-full bg-white/5 px-4 py-1.5 text-sm';
const KIND: Record<string, string> = { hdhomerun: 'HD Homerun', m3u: 'M3U', xmltv: 'XMLTV' };

/** Live TV administration: tuners, guide providers and their channel mapping. */
export default function LiveTv() {
    const [config, { refetch }] = createResource(() => api<LiveTvConfig>('/System/Configuration/livetv'));
    const [tuner, setTuner] = createSignal<Tuner | null | undefined>(undefined);
    const [adding, setAdding] = createSignal(false);
    const [mapping, setMapping] = createSignal<string | null>(null);
    const [doomed, setDoomed] = createSignal<{ url: string; label: string } | null>(null);
    const [error, setError] = createSignal<string | null>(null);
    const [toast, setToast] = createSignal<string | null>(null);

    const saved = () => {
        setTuner(undefined);
        setAdding(false);
        refetch();
    };
    const call = async (path: string, options: { method: string; query?: Record<string, string> }, done?: string) => {
        try {
            await api(path, options);
            if (done) flash(setToast, done);
            refetch();
        } catch (e) {
            setError(message(e));
        }
    };
    const remove = async () => {
        const target = doomed();
        setDoomed(null);
        if (target) await call(target.url, { method: 'DELETE', query: { id: target.label } });
    };

    return (
        <AdminLayout section="livetv" title="Live TV">
            <div class="grid gap-6">
                <Banner error={error() ?? (config.error ? message(config.error) : null)} />
                <section class="grid gap-3">
                    <div class="flex items-center justify-between">
                        <h2 class="text-lg font-semibold">Tuners</h2>
                        <button type="button" class={btn} data-nav onClick={() => setTuner(null)}>
                            Ajouter un tuner
                        </button>
                    </div>
                    <For each={config()?.TunerHosts} fallback={<p class="text-muted">Aucun tuner.</p>}>
                        {(t) => (
                            <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-panel p-3">
                                <div class="min-w-0">
                                    <p class="truncate font-medium">{t.FriendlyName || t.Url}</p>
                                    <p class="truncate text-sm text-muted">{KIND[t.Type] ?? t.Type} · {t.Url}</p>
                                </div>
                                <div class="flex space-x-2">
                                    <button type="button" class={btn} data-nav onClick={() => setTuner(t)}>Modifier</button>
                                    <button type="button" class={btn} data-nav onClick={() => call(`/LiveTv/Tuners/${t.Id}/Reset`, { method: 'POST' }, 'Tuner réinitialisé')}>Réinitialiser</button>
                                    <button type="button" class={btn} data-nav onClick={() => setDoomed({ url: '/LiveTv/TunerHosts', label: t.Id ?? '' })}>Supprimer</button>
                                </div>
                            </div>
                        )}
                    </For>
                </section>
                <section class="grid gap-3">
                    <div class="flex items-center justify-between">
                        <h2 class="text-lg font-semibold">Fournisseurs de guide</h2>
                        <button type="button" class={btn} data-nav onClick={() => setAdding(true)}>
                            Ajouter un fournisseur
                        </button>
                    </div>
                    <For each={config()?.ListingProviders} fallback={<p class="text-muted">Aucun fournisseur de guide.</p>}>
                        {(p: Provider) => (
                            <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-panel p-3">
                                <div class="min-w-0">
                                    <p class="font-medium">{KIND[p.Type] ?? p.Type}</p>
                                    <p class="truncate text-sm text-muted">{p.Path}</p>
                                </div>
                                <div class="flex space-x-2">
                                    <button type="button" class={btn} data-nav onClick={() => setMapping(p.Id)}>Mapper les chaînes</button>
                                    <button type="button" class={btn} data-nav onClick={() => setDoomed({ url: '/LiveTv/ListingProviders', label: p.Id })}>Supprimer</button>
                                </div>
                            </div>
                        )}
                    </For>
                </section>
            </div>
            <Show when={tuner() !== undefined}>
                <TunerDialog tuner={tuner() ?? null} onClose={() => setTuner(undefined)} onSaved={saved} />
            </Show>
            <Show when={adding()}>
                <ProviderDialog onClose={() => setAdding(false)} onSaved={saved} />
            </Show>
            <Show when={mapping()}>{(id) => <MappingDialog providerId={id()} onClose={() => setMapping(null)} />}</Show>
            <Show when={doomed()}>
                <Confirm title="Confirmation" text="Supprimer cet élément ?" action="Supprimer" onConfirm={remove} onClose={() => setDoomed(null)} />
            </Show>
            <Toast text={toast()} />
        </AdminLayout>
    );
}
