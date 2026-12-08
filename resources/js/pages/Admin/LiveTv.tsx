import { For, Show, createResource, createSignal } from 'solid-js';
import { t } from '../../lib/i18n';
import { Dashboard_liveTv } from '../../api/apis/Dashboard';
import { LiveTv_destroyListingProvider, LiveTv_destroyTunerHost, LiveTv_resetTuner } from '../../api/apis/LiveTv';
import type { TunerHostInfo } from '../../api/types.gen';
import AdminLayout from '../../components/templates/AdminLayout';
import Confirm from '../../components/molecules/Confirm';
import { message } from '../../lib/errors';
import Alert from '../../components/atoms/Alert';
import Toast, { flash } from '../../components/atoms/Toast';
import MappingDialog from '../../components/organisms/Admin/LiveTv/MappingDialog';
import ProviderDialog from '../../components/organisms/Admin/LiveTv/ProviderDialog';
import TunerDialog from '../../components/organisms/Admin/LiveTv/TunerDialog';

const KIND: Record<string, string> = { hdhomerun: 'HD Homerun', m3u: 'M3U', xmltv: 'XMLTV' };

/** Live TV administration: tuners, guide providers and their channel mapping. */
export default function LiveTv() {
    const [config, { refetch }] = createResource(() => Dashboard_liveTv());
    const [tuner, setTuner] = createSignal<TunerHostInfo | null | undefined>(undefined);
    const [adding, setAdding] = createSignal(false);
    const [mapping, setMapping] = createSignal<string | null>(null);
    const [doomed, setDoomed] = createSignal<{ request: () => Promise<unknown> } | null>(null);
    const [error, setError] = createSignal<string | null>(null);
    const [toast, setToast] = createSignal<string | null>(null);

    const saved = () => {
        setTuner(undefined);
        setAdding(false);
        refetch();
    };
    const call = async (request: () => Promise<unknown>, done?: string) => {
        try {
            await request();
            if (done) flash(setToast, done);
            refetch();
        } catch (e) {
            setError(message(e));
        }
    };
    const remove = async () => {
        const target = doomed();
        setDoomed(null);
        if (target) await call(target.request);
    };

    return (
        <AdminLayout section="livetv" title={t('admin.liveTv.title')}>
            <div class="grid gap-6">
                <Alert text={error() ?? (config.error ? message(config.error) : null)} />
                <section class="grid gap-3">
                    <div class="flex items-center justify-between">
                        <h2 class="text-lg font-semibold">{t('admin.liveTv.tuners')}</h2>
                        <button type="button" data-nav onClick={() => setTuner(null)}>
                            {t('admin.liveTv.addTuner')}
                        </button>
                    </div>
                    <For each={config()?.TunerHosts} fallback={<p class="text-muted">{t('admin.liveTv.noTuner')}</p>}>
                        {(host) => (
                            <div class="flex flex-wrap items-center justify-between space-x-2 surface p-3">
                                <div class="min-w-0">
                                    <p class="truncate font-medium">{host.FriendlyName || host.Url}</p>
                                    <p class="truncate text-sm text-muted">{KIND[host.Type ?? ''] ?? host.Type} · {host.Url}</p>
                                </div>
                                <div class="flex space-x-2">
                                    <button type="button" data-nav onClick={() => setTuner(host)}>{t('common.edit')}</button>
                                    <button type="button" data-nav onClick={() => call(() => LiveTv_resetTuner({ path: { tunerId: host.Id ?? '' } }), t('admin.liveTv.tunerReset'))}>{t('admin.liveTv.reset')}</button>
                                    <button type="button" data-nav onClick={() => setDoomed({ request: () => LiveTv_destroyTunerHost({ query: { id: host.Id ?? '' } }) })}>{t('common.delete')}</button>
                                </div>
                            </div>
                        )}
                    </For>
                </section>
                <section class="grid gap-3">
                    <div class="flex items-center justify-between">
                        <h2 class="text-lg font-semibold">{t('admin.liveTv.guides')}</h2>
                        <button type="button" data-nav onClick={() => setAdding(true)}>
                            {t('admin.liveTv.addProvider')}
                        </button>
                    </div>
                    <For each={config()?.ListingProviders} fallback={<p class="text-muted">{t('admin.liveTv.noProvider')}</p>}>
                        {(p) => (
                            <div class="flex flex-wrap items-center justify-between space-x-2 surface p-3">
                                <div class="min-w-0">
                                    <p class="font-medium">{KIND[p.Type ?? ''] ?? p.Type}</p>
                                    <p class="truncate text-sm text-muted">{p.Path}</p>
                                </div>
                                <div class="flex space-x-2">
                                    <button type="button" data-nav onClick={() => setMapping(p.Id ?? null)}>{t('admin.liveTv.mapChannels')}</button>
                                    <button type="button" data-nav onClick={() => setDoomed({ request: () => LiveTv_destroyListingProvider({ query: { id: p.Id ?? '' } }) })}>{t('common.delete')}</button>
                                </div>
                            </div>
                        )}
                    </For>
                </section>
            </div>
            {tuner() !== undefined && <TunerDialog tuner={tuner() ?? null} onClose={() => setTuner(undefined)} onSaved={saved} />}
            {adding() && <ProviderDialog onClose={() => setAdding(false)} onSaved={saved} />}
            <Show when={mapping()}>{(id) => <MappingDialog providerId={id()} onClose={() => setMapping(null)} />}</Show>
            <Show when={doomed()}>
                <Confirm title={t('admin.liveTv.confirmTitle')} text={t('admin.liveTv.deleteText')} action={t('common.delete')} onConfirm={remove} onClose={() => setDoomed(null)} />
            </Show>
            <Toast text={toast()} />
        </AdminLayout>
    );
}
