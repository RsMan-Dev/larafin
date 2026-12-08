import { Items_indexUsersByUserId } from '../../../api/apis/Items';
import { FIELDS, userId } from '../../../lib/api';
import { imageUrl } from '../../../lib/items';
import { connectRemote, onSocket } from '../../../player/remote';
import { t } from '../../../lib/i18n';

const NEW: Record<string, string> = { Movie: 'app.notifications.newMovie', Episode: 'app.notifications.newEpisode', Audio: 'app.notifications.newTrack', Video: 'app.notifications.newVideo' };
let started = false;

/** A video is playing on this page (the audio queue has no element in the DOM). */
const watching = () => {
    const video = document.querySelector('video');
    return !!video && !video.paused && !video.ended;
};

/** Asks for the permission once, on the first click or key press; nothing when already answered or unsupported. */
function askPermission() {
    if (typeof Notification === 'undefined' || Notification.permission !== 'default') return;
    const ask = () => {
        document.removeEventListener('click', ask);
        document.removeEventListener('keydown', ask);
        void Notification.requestPermission();
    };
    document.addEventListener('click', ask);
    document.addEventListener('keydown', ask);
}

/** Shows through the service worker when one is registered, else a plain Notification; closed after `close` ms (0: stays). */
async function show(title: string, body: string, tag: string, icon?: string | null, close = 0) {
    if (typeof Notification === 'undefined' || Notification.permission !== 'granted') return;
    const options = { body, icon: icon ?? undefined, tag };
    const reg = await navigator.serviceWorker?.getRegistration().catch(() => undefined);
    if (reg) {
        void reg.showNotification(title, options);
        if (close) setTimeout(() => void reg.getNotifications({ tag }).then((list) => list.forEach((n) => n.close())), close);
        return;
    }
    const note = new Notification(title, options);
    if (close) setTimeout(() => note.close(), close);
}

/** Server notices stay silent only while this page is focused and playing a video. */
function notice(title: string) {
    if (!(document.hasFocus() && watching())) void show(title, '', 'restart');
}

/** Browser notifications for new library items and server restarts; calling it again does nothing. */
export function initNotifications() {
    if (started) return;
    started = true;
    askPermission();
    connectRemote();
    onSocket('LibraryChanged', (d: { ItemsAdded?: string[] }) => {
        const ids = (d.ItemsAdded ?? []).slice(0, 12);
        if (!ids.length || !userId() || watching()) return;
        void Items_indexUsersByUserId({
            path: { userId: userId() },
            query: {
                recursive: true,
                limit: 3,
                filters: 'IsNotFolder',
                sortBy: 'DateCreated',
                sortOrder: 'Descending',
                ids: ids.join(','),
                mediaTypes: 'Audio,Video',
                fields: FIELDS,
            },
        })
            .then((r) =>
                r.Items.forEach((item) => {
                    const body = item.Type === 'Episode' && item.SeriesName ? `${item.SeriesName} - ${item.Name}` : item.Name;
                    void show(t(NEW[item.Type] ?? 'app.notifications.newItem'), body, `newItem${item.Id}`, imageUrl(item, 'Primary', 80), 15000);
                }),
            )
            .catch(() => undefined);
    });
    onSocket('ServerRestarting', () => notice(t('app.notifications.restarting')));
    onSocket('ServerShuttingDown', () => notice(t('app.notifications.stopping')));
}
