import { Show, createSignal, type Resource } from 'solid-js';
import { Maintenance_restart, Maintenance_shutdown } from '../../../../api/apis/Maintenance';
import { System_refreshLibraries } from '../../../../api/apis/System';
import type { Info } from '../../../../api/types.gen';
import { message } from '../../../../lib/errors';
import { t } from '../../../../lib/i18n';
import Alert from '../../../atoms/Alert';
import Icon from '../../../atoms/Icon';
import Confirm from '../../../molecules/Confirm';

type Pending = { call: () => Promise<unknown>; title: string; text: string; action: string; done: string };

/** Server name and version, then the server actions; restart and shutdown ask first. */
export default function ServerCard(props: { info: Resource<Info> }) {
    const [pending, setPending] = createSignal<Pending | null>(null);
    const [notice, setNotice] = createSignal<string | null>(null);
    const [error, setError] = createSignal<string | null>(null);

    const run = (call: Promise<unknown>, done: string) => {
        setError(null);
        setNotice(null);
        return call.then(
            () => setNotice(done),
            (e) => setError(message(e)),
        );
    };

    return (
        <section class="dashboard-card">
            <h2 class="section-title">{t('admin.dashboard.server')}</h2>
            <Alert text={props.info.error && message(props.info.error)} />
            <Show when={props.info()}>
                {(i) => (
                    <>
                        <p class="font-medium">{i().ServerName}</p>
                        <p class="text-sm text-muted">{t('admin.dashboard.version', { version: i().Version })}</p>
                    </>
                )}
            </Show>
            <div class="wrap mt-4">
                <button type="button" class="primary mb-2" data-nav onClick={() => void run(System_refreshLibraries(), t('admin.dashboard.scanDone'))}>
                    <Icon name="refresh" size={18} class="mr-2" />
                    {t('admin.dashboard.scanLibraries')}
                </button>
                <button
                    type="button"
                    class="danger mb-2"
                    data-nav
                    onClick={() =>
                        setPending({
                            call: Maintenance_restart,
                            title: t('admin.dashboard.restartTitle'),
                            text: t('admin.dashboard.restartText'),
                            action: t('admin.dashboard.restart'),
                            done: t('admin.dashboard.restartDone'),
                        })
                    }
                >
                    <Icon name="restart_alt" size={18} class="mr-2" />
                    {t('admin.dashboard.restart')}
                </button>
                <button
                    type="button"
                    class="danger mb-2"
                    data-nav
                    onClick={() =>
                        setPending({
                            call: Maintenance_shutdown,
                            title: t('admin.dashboard.shutdownTitle'),
                            text: t('admin.dashboard.shutdownText'),
                            action: t('admin.dashboard.shutdown'),
                            done: t('admin.dashboard.shutdownDone'),
                        })
                    }
                >
                    <Icon name="power_settings_new" size={18} class="mr-2" />
                    {t('admin.dashboard.shutdown')}
                </button>
            </div>
            <Show when={notice()}>
                <p class="mt-4 text-sm text-soft">{notice()}</p>
            </Show>
            <Alert text={error()} />
            <Show when={pending()}>
                {(p) => (
                    <Confirm
                        title={p().title}
                        text={p().text}
                        action={p().action}
                        onClose={() => setPending(null)}
                        onConfirm={() => {
                            setPending(null);
                            void run(p().call(), p().done);
                        }}
                    />
                )}
            </Show>
        </section>
    );
}
