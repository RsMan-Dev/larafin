import { For, createResource, createSignal } from 'solid-js';
import { LiveTv_channelMappingOptions, LiveTv_mapChannel } from '../../../../api/apis/LiveTv';
import Alert from '../../../atoms/Alert';
import { message } from '../../../../lib/errors';
import { t } from '../../../../lib/i18n';
import Dialog from '../../../molecules/Dialog';

/** Pairs each tuner channel with a channel of the guide; a pick is saved at once. */
export default function MappingDialog(props: { providerId: string; onClose: () => void }) {
    const [options] = createResource(() => LiveTv_channelMappingOptions({ query: { providerId: props.providerId } }));
    const [error, setError] = createSignal<string | null>(null);

    const map = async (tuner: string, guide: string) => {
        if (!guide) return;
        try {
            await LiveTv_mapChannel({ body: { ProviderId: props.providerId, TunerChannelId: tuner, ProviderChannelId: guide } });
        } catch (e) {
            setError(message(e));
        }
    };

    return (
        <Dialog title={t('adminui.mapping.title')} onClose={props.onClose} footer={<button type="button" data-nav onClick={props.onClose}>{t('common.close')}</button>}>
            <Alert text={error() ?? (options.error ? message(options.error) : null)} />
            <div class="grid max-h-96 gap-3 overflow-y-auto">
                <For each={options()?.TunerChannels}>
                    {(channel) => (
                        <label class="flex flex-col space-y-1 text-sm text-muted">
                            {channel.Name}
                            <select class="w-full" data-nav onChange={(e) => map(channel.Value, e.currentTarget.value)}>
                                <option value="">{t('adminui.mapping.none')}</option>
                                <For each={options()?.ProviderChannels}>
                                    {(guide) => (
                                        <option value={guide.Value} selected={(options()?.Mappings.find((m) => m.Id === channel.Value)?.ProviderChannelId ?? '') === guide.Value}>
                                            {guide.Name}
                                        </option>
                                    )}
                                </For>
                            </select>
                        </label>
                    )}
                </For>
            </div>
        </Dialog>
    );
}
