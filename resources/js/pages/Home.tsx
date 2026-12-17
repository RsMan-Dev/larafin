import { lazy } from 'solid-js';
import { useSearchParams } from '../lib/inertia';
import AppShell from '../components/templates/AppShell';
import Feed, { type FeedSent } from '../components/organisms/Home/Feed';
import { t } from '../lib/i18n';
import { userId } from '../lib/api';

const Favorites = lazy(() => import('../components/organisms/Home/Favorites'));

export default function Home(props: { sent?: FeedSent }) {
    const params = useSearchParams();
    const tab = () => params().get('tab');

    return (
        <AppShell
            tabs={[
                { label: t('app.shell.home'), href: '/web', icon: 'home', current: !tab() },
                { label: t('app.shell.favorites'), href: '/web?tab=favorites', icon: 'favorite', current: tab() === 'favorites' },
                { label: t('app.shell.lists'), href: `/web/libraries/${userId()}`, icon: 'playlist_play', current: false },
            ]}
        >
            {tab() === 'favorites' ? <Favorites /> : <Feed sent={props.sent} />}
        </AppShell>
    );
}

// Intent on a link to /web (the Favoris tab included) loads the other tab's chunk.
Home.preload = () => void Favorites.preload();
